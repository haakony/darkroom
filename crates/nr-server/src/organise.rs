//! Keyword, album and stack routes (M2 org). Refused requests answer 400 or 404 with a
//! plain message; everything else that fails answers 500 like `api.rs`.

use crate::AppState;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post},
};
use nr_catalog::{Catalog, KeywordRef, Refused, albums::AlbumKind, stacks::AutoBy};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::sync::Arc;

type St = State<Arc<AppState>>;
type Reply = Result<Json<Value>, OrgError>;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/keywords", get(keywords).post(create_keyword))
        .route(
            "/api/keywords/{id}",
            patch(edit_keyword).delete(delete_keyword),
        )
        .route("/api/photos/keywords", post(tag_photos))
        .route("/api/albums", get(albums).post(create_album))
        .route("/api/albums/{id}", patch(edit_album).delete(delete_album))
        .route("/api/albums/{id}/photos", post(album_photos))
        .route("/api/stacks", post(create_stack))
        .route("/api/stacks/auto", post(auto_stack))
        .route("/api/stacks/{id}", delete(unstack))
        .route("/api/stacks/{id}/top", post(stack_top))
}

pub struct OrgError(anyhow::Error);

impl IntoResponse for OrgError {
    fn into_response(self) -> Response {
        let status = match self.0.downcast_ref::<Refused>() {
            Some(Refused::Invalid(_)) => StatusCode::BAD_REQUEST,
            Some(Refused::NotFound(_)) => StatusCode::NOT_FOUND,
            None => {
                tracing::error!("{:#}", self.0);
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        (status, format!("{:#}", self.0)).into_response()
    }
}

/// Runs `f` with the catalog on a blocking thread and wraps its result as JSON.
async fn org<T: serde::Serialize + Send + 'static>(
    st: &Arc<AppState>,
    f: impl FnOnce(&mut Catalog) -> anyhow::Result<T> + Send + 'static,
) -> Reply {
    let st = st.clone();
    let out = tokio::task::spawn_blocking(move || {
        f(&mut st.cat.lock().unwrap_or_else(|e| e.into_inner()))
    })
    .await
    .map_err(|e| OrgError(e.into()))?
    .map_err(OrgError)?;
    Ok(Json(
        serde_json::to_value(out).map_err(|e| OrgError(e.into()))?,
    ))
}

/// Tells a field sent as `null` (`Some(None)`) from one left out (`None`).
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

fn ok() -> Value {
    json!({ "ok": true })
}

async fn keywords(State(st): St) -> Reply {
    org(&st, |cat| Ok(cat.keywords())).await
}

#[derive(Deserialize)]
struct PathIn {
    path: String,
}

async fn create_keyword(State(st): St, Json(b): Json<PathIn>) -> Reply {
    org(&st, move |cat| {
        Ok(json!({ "id": cat.create_keyword(&b.path)? }))
    })
    .await
}

#[derive(Deserialize)]
struct EditIn {
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    parent: Option<Option<u32>>,
    #[serde(default, deserialize_with = "present")]
    spec: Option<Option<Value>>,
}

async fn edit_keyword(State(st): St, Path(id): Path<u32>, Json(b): Json<EditIn>) -> Reply {
    org(&st, move |cat| {
        cat.edit_keyword(id, b.name.as_deref(), b.parent)?;
        Ok(ok())
    })
    .await
}

async fn delete_keyword(State(st): St, Path(id): Path<u32>) -> Reply {
    org(&st, move |cat| {
        Ok(json!({ "photos": cat.delete_keyword(id)? }))
    })
    .await
}

#[derive(Deserialize)]
struct TagIn {
    ids: Vec<u32>,
    #[serde(default)]
    add: Vec<KeywordRef>,
    #[serde(default)]
    remove: Vec<u32>,
}

async fn tag_photos(State(st): St, Json(b): Json<TagIn>) -> Reply {
    org(&st, move |cat| {
        Ok(json!({ "changed": cat.tag_photos(&b.ids, &b.add, &b.remove)? }))
    })
    .await
}

async fn albums(State(st): St) -> Reply {
    org(&st, |cat| Ok(cat.albums())).await
}

#[derive(Deserialize)]
struct AlbumIn {
    name: String,
    kind: AlbumKind,
    parent: Option<u32>,
    spec: Option<Value>,
}

async fn create_album(State(st): St, Json(b): Json<AlbumIn>) -> Reply {
    org(&st, move |cat| {
        Ok(json!({ "id": cat.create_album(&b.name, b.kind, b.parent, b.spec)? }))
    })
    .await
}

async fn edit_album(State(st): St, Path(id): Path<u32>, Json(b): Json<EditIn>) -> Reply {
    org(&st, move |cat| {
        let spec = match b.spec {
            Some(None) => Some(json!({})),
            s => s.flatten(),
        };
        cat.edit_album(id, b.name.as_deref(), b.parent, spec)?;
        Ok(ok())
    })
    .await
}

async fn delete_album(State(st): St, Path(id): Path<u32>) -> Reply {
    org(&st, move |cat| cat.delete_album(id).map(|_| ok())).await
}

#[derive(Deserialize)]
struct AlbumPhotosIn {
    #[serde(default)]
    add: Vec<u32>,
    #[serde(default)]
    remove: Vec<u32>,
    before: Option<u32>,
}

async fn album_photos(State(st): St, Path(id): Path<u32>, Json(b): Json<AlbumPhotosIn>) -> Reply {
    org(&st, move |cat| {
        let changed = cat.album_photos(id, &b.add, &b.remove, b.before)?;
        Ok(json!({ "album": id, "changed": changed }))
    })
    .await
}

#[derive(Deserialize)]
struct StackIn {
    ids: Vec<u32>,
    top: Option<u32>,
}

async fn create_stack(State(st): St, Json(b): Json<StackIn>) -> Reply {
    org(&st, move |cat| {
        Ok(json!({ "id": cat.create_stack(&b.ids, b.top)? }))
    })
    .await
}

async fn unstack(State(st): St, Path(id): Path<u32>) -> Reply {
    org(&st, move |cat| cat.unstack(id).map(|_| ok())).await
}

#[derive(Deserialize)]
struct TopIn {
    photo: u32,
}

async fn stack_top(State(st): St, Path(id): Path<u32>, Json(b): Json<TopIn>) -> Reply {
    org(&st, move |cat| cat.set_stack_top(id, b.photo).map(|_| ok())).await
}

#[derive(Deserialize)]
struct AutoIn {
    ids: Vec<u32>,
    by: AutoBy,
}

async fn auto_stack(State(st): St, Json(b): Json<AutoIn>) -> Reply {
    org(&st, move |cat| {
        Ok(json!({ "ids": cat.auto_stack(&b.ids, b.by)? }))
    })
    .await
}
