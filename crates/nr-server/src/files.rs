//! Files routes: relinking roots and photos, forgetting missing photos.

use crate::AppState;
use crate::api::{ApiError, with_cat};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use nr_index::Event;
use nr_index::relink;
use nr_index::roots::BadPath;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

type St = State<Arc<AppState>>;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/roots/{id}/relink", post(relink_root))
        .route("/api/photos/relink", post(relink_photo))
        .route("/api/photos/forget-missing", post(forget_missing))
}

fn bad(e: BadPath) -> Response {
    (StatusCode::BAD_REQUEST, e.0).into_response()
}

fn changed(st: &AppState, n: u64) {
    let _ = st.events.send(
        Event::Photos {
            added: 0,
            changed: n,
        }
        .to_json(),
    );
}

#[derive(Deserialize)]
struct PathIn {
    path: String,
}

/// Points a root at a new location and rescans it; 400 with a plain message when
/// the path is not a folder or is already another root.
async fn relink_root(
    State(st): St,
    Path(id): Path<u32>,
    Json(b): Json<PathIn>,
) -> Result<Response, ApiError> {
    match with_cat(&st, move |cat| relink::relink_root(cat, id, &b.path)).await? {
        Err(e) => Ok(bad(e)),
        Ok(_) => {
            st.indexer.unwatch(id);
            st.indexer.queue(id);
            changed(&st, 0);
            Ok(Json(serde_json::json!({ "id": id })).into_response())
        }
    }
}

#[derive(Deserialize)]
struct PhotoPath {
    id: u32,
    path: String,
}

async fn relink_photo(State(st): St, Json(b): Json<PhotoPath>) -> Result<Response, ApiError> {
    let id = b.id;
    match with_cat(&st, move |cat| relink::relink_photo(cat, b.id, &b.path)).await? {
        Err(e) => Ok(bad(e)),
        Ok((root, rel)) => {
            st.indexer.queue_dirs(root, BTreeMap::from([(rel, false)]));
            changed(&st, 1);
            Ok(Json(serde_json::json!({ "id": id })).into_response())
        }
    }
}

#[derive(Deserialize)]
struct Ids {
    ids: Vec<u32>,
}

/// Removes missing photos from the catalog; replies with the ids removed.
async fn forget_missing(State(st): St, Json(b): Json<Ids>) -> Result<Response, ApiError> {
    let images = st.images.clone();
    let gone = with_cat(&st, move |cat| relink::forget_missing(cat, &images, &b.ids)).await?;
    if !gone.is_empty() {
        changed(&st, gone.len() as u64);
    }
    Ok(Json(serde_json::json!({ "removed": gone })).into_response())
}
