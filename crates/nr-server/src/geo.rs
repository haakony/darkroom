//! Map routes: clusters for a view filter, manual placement, place lookup, and the
//! background fill of place names at startup.

use crate::AppState;
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use nr_catalog::{Catalog, Refused, clusters, geo_edit, places, view::Filter};
use nr_index::Event;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

type St = State<Arc<AppState>>;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/geo/clusters", post(clusters))
        .route("/api/geo/place", post(place))
        .route("/api/geo/lookup", get(lookup))
}

/// Tells open views to refetch after locations changed.
pub fn changed(st: &AppState, n: usize) {
    let e = Event::Photos {
        added: 0,
        changed: n as u64,
    };
    let _ = st.events.send(e.to_json());
}

/// Fills place names for located photos that have none, on a background thread.
pub fn start_backfill(st: &Arc<AppState>) {
    let st = st.clone();
    let run = move || {
        let t = std::time::Instant::now();
        match geo_edit::fill_places(&st.cat) {
            Ok(0) => {}
            Ok(n) => {
                tracing::info!(n, secs = t.elapsed().as_secs_f64(), "place names filled");
                changed(&st, n);
            }
            Err(e) => tracing::error!("filling place names failed: {e:#}"),
        }
    };
    if let Err(e) = std::thread::Builder::new()
        .name("nr-places".into())
        .spawn(run)
    {
        tracing::error!("cannot start the place-name fill: {e}");
    }
}

/// Runs `f` with the catalog on a blocking thread; refusals answer 400 or 404.
async fn with_geo<T: serde::Serialize + Send + 'static>(
    st: &Arc<AppState>,
    f: impl FnOnce(&mut Catalog) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Response> {
    let st = st.clone();
    let out = tokio::task::spawn_blocking(move || {
        f(&mut st.cat.lock().unwrap_or_else(|e| e.into_inner()))
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?;
    out.map_err(|e| {
        let status = match e.downcast_ref::<Refused>() {
            Some(Refused::Invalid(_)) => StatusCode::BAD_REQUEST,
            Some(Refused::NotFound(_)) => StatusCode::NOT_FOUND,
            None => {
                tracing::error!("{e:#}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        (status, format!("{e:#}")).into_response()
    })
}

#[derive(Deserialize)]
struct ClustersIn {
    #[serde(default)]
    filter: Filter,
    z: f64,
    /// West, south, east, north; the whole world when left out.
    bbox: Option<[f64; 4]>,
}

async fn clusters(State(st): St, Json(b): Json<ClustersIn>) -> Response {
    if !b.z.is_finite() {
        return (StatusCode::BAD_REQUEST, "z must be a number").into_response();
    }
    let bbox = b.bbox.unwrap_or([-180.0, -90.0, 180.0, 90.0]);
    let out = with_geo(&st, move |cat| {
        let c = clusters::clusters(&cat.index, &b.filter, b.z, bbox);
        Ok(json!({ "z": b.z, "total": c.total, "unplaced": c.unplaced, "clusters": c.clusters }))
    })
    .await;
    out.map_or_else(|r| r, |v| Json(v).into_response())
}

#[derive(Deserialize)]
struct PlaceIn {
    ids: Vec<u32>,
    lat: Option<f64>,
    lon: Option<f64>,
}

/// Moves photos to a location (both `lat` and `lon`), or removes it (both null).
async fn place(State(st): St, Json(b): Json<PlaceIn>) -> Response {
    let at = match (b.lat, b.lon) {
        (Some(lat), Some(lon)) => Some((lat, lon)),
        (None, None) => None,
        _ => return (StatusCode::BAD_REQUEST, "give both lat and lon, or neither").into_response(),
    };
    match with_geo(&st, move |cat| cat.place_photos(&b.ids, at)).await {
        Err(r) => r,
        Ok(changed_) => {
            if !changed_.is_empty() {
                changed(&st, changed_.len());
            }
            Json(json!({ "changed": changed_ })).into_response()
        }
    }
}

#[derive(Deserialize)]
struct LookupIn {
    lat: f64,
    lon: f64,
}

/// The place name a photo dropped at `lat`, `lon` would get, or null.
async fn lookup(Query(q): Query<LookupIn>) -> Response {
    match geo_edit::check(q.lat, q.lon) {
        Err(e) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
        Ok((lat, lon)) => {
            let p = tokio::task::spawn_blocking(move || places::global().nearest(lat, lon)).await;
            Json(p.ok().flatten().map_or(Value::Null, |p| json!(p))).into_response()
        }
    }
}
