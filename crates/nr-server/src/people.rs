//! People routes (M6): groups and named people, their faces and crops, naming, merging,
//! moving and rejecting faces, and a photo's face boxes for overlays.

mod crop;
mod pass;

#[cfg(test)]
pub use pass::{Analyse, run_pass};
pub use pass::{Faces, start};

use crate::AppState;
use crate::thumbs::jpeg_response;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use nr_catalog::people::{FaceOut, RejectReason};
use nr_catalog::{Catalog, Refused};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;

type St = State<Arc<AppState>>;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/people", get(list).post(create))
        .route("/api/people/{id}", axum::routing::patch(rename))
        .route("/api/people/{id}/faces", get(person_faces))
        .route("/api/people/{id}/merge", post(merge))
        .route("/api/faces/move", post(move_faces))
        .route("/api/faces/reject", post(reject))
        .route("/api/faces/{id}/crop", get(face_crop))
        .route("/api/photos/{id}/faces", get(photo_faces))
}

/// Runs `f` with the catalog on a blocking thread; refusals answer 400 or 404.
async fn with_people<T: Serialize + Send + 'static>(
    st: &Arc<AppState>,
    f: impl FnOnce(&mut Catalog) -> anyhow::Result<T> + Send + 'static,
) -> Response {
    let st = st.clone();
    let out = tokio::task::spawn_blocking(move || {
        f(&mut st.cat.lock().unwrap_or_else(|e| e.into_inner()))
    })
    .await;
    let out = match out {
        Ok(o) => o,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    match out {
        Ok(v) => Json(v).into_response(),
        Err(e) => {
            let status = match e.downcast_ref::<Refused>() {
                Some(Refused::Invalid(_)) => StatusCode::BAD_REQUEST,
                Some(Refused::NotFound(_)) => StatusCode::NOT_FOUND,
                None => {
                    tracing::error!("{e:#}");
                    StatusCode::INTERNAL_SERVER_ERROR
                }
            };
            (status, format!("{e:#}")).into_response()
        }
    }
}

#[derive(Deserialize)]
struct ListIn {
    /// Unnamed groups smaller than this are left out (default 2); named people always show.
    min: Option<u32>,
}

async fn list(State(st): St, Query(q): Query<ListIn>) -> Response {
    let models = st.faces.models().is_some();
    let pass = st.faces.state.lock().unwrap().clone();
    let min = q.min.unwrap_or(2);
    with_people(&st, move |cat| {
        let (scanned, faces) = cat.faces_counts()?;
        let mut out = json!({
            "models": models, "pass": pass, "scanned": scanned, "faces": faces,
            "people": cat.people(min)?,
        });
        if !models {
            out["fetch"] = json!(nr_faces::models::FETCH);
        }
        Ok(out)
    })
    .await
}

async fn person_faces(State(st): St, Path(id): Path<u32>) -> Response {
    with_people(&st, move |cat| {
        cat.person_faces(id)?
            .ok_or_else(|| nr_catalog::org::not_found("person", id))
    })
    .await
}

#[derive(Deserialize)]
struct CreateIn {
    name: String,
    faces: Vec<u32>,
}

async fn create(State(st): St, Json(b): Json<CreateIn>) -> Response {
    with_people(&st, move |cat| cat.name_faces(&b.name, &b.faces)).await
}

#[derive(Deserialize)]
struct RenameIn {
    name: Option<String>,
}

async fn rename(State(st): St, Path(id): Path<u32>, Json(b): Json<RenameIn>) -> Response {
    let Some(name) = b.name else {
        return (StatusCode::BAD_REQUEST, "a name is required").into_response();
    };
    with_people(&st, move |cat| cat.rename_person(id, &name)).await
}

#[derive(Deserialize)]
struct MergeIn {
    into: u32,
}

async fn merge(State(st): St, Path(id): Path<u32>, Json(b): Json<MergeIn>) -> Response {
    with_people(&st, move |cat| cat.merge_people(id, b.into)).await
}

#[derive(Deserialize)]
struct MoveIn {
    faces: Vec<u32>,
    person: u32,
}

async fn move_faces(State(st): St, Json(b): Json<MoveIn>) -> Response {
    with_people(&st, move |cat| cat.move_faces(&b.faces, b.person)).await
}

#[derive(Deserialize)]
struct RejectIn {
    faces: Vec<u32>,
    reason: RejectReason,
}

/// Faces sent back to grouping ("not_person") are regrouped by the pass right away.
async fn reject(State(st): St, Json(b): Json<RejectIn>) -> Response {
    let regroup = b.reason == RejectReason::NotPerson;
    let out = with_people(&st, move |cat| cat.reject_faces(&b.faces, b.reason)).await;
    if regroup && out.status().is_success() {
        st.faces.wake();
    }
    out
}

#[derive(Serialize)]
struct PhotoFace {
    #[serde(flatten)]
    face: FaceOut,
    name: Option<String>,
}

async fn photo_faces(State(st): St, Path(id): Path<u32>) -> Response {
    with_people(&st, move |cat| {
        let names = cat.photo_people(id)?;
        let faces = cat.photo_faces(id)?;
        let out: Vec<PhotoFace> = faces
            .into_iter()
            .map(|face| {
                let name = names.iter().find(|p| Some(p.id) == face.person);
                PhotoFace {
                    name: name.map(|p| p.name.clone()),
                    face,
                }
            })
            .collect();
        Ok(out)
    })
    .await
}

#[derive(Deserialize)]
struct CropIn {
    size: Option<u32>,
}

/// A square JPEG of the face with some margin, `size` pixels (32 to 512, default 160).
async fn face_crop(State(st): St, Path(id): Path<u32>, Query(q): Query<CropIn>) -> Response {
    let size = q.size.unwrap_or(160).clamp(32, 512);
    let Ok(_permit) = st.renders.acquire().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let st2 = st.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Option<Vec<u8>>> {
        let Some(face) = st2.cat.lock().unwrap_or_else(|e| e.into_inner()).face(id)? else {
            return Ok(None);
        };
        let Some(src) = st2.images.source(face.photo)? else {
            return Ok(None);
        };
        crop::crop(&st2.images, &src, &face, size)
    })
    .await;
    match out {
        Ok(Ok(Some(jpeg))) => {
            let mut r = jpeg_response(jpeg);
            let cache = header::HeaderValue::from_static("private, max-age=3600");
            r.headers_mut().insert(header::CACHE_CONTROL, cache);
            r
        }
        Ok(Ok(None)) => (StatusCode::NOT_FOUND, "no such face or image").into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}
