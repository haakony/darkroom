use crate::{AppState, auth, live, thumbs};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use nr_catalog::{Catalog, MarkChange, view::ViewSpec};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

type St = State<Arc<AppState>>;

pub fn router(state: Arc<AppState>, ui: Option<PathBuf>) -> Router {
    let mut app = Router::new()
        .route("/auth", get(auth::login))
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/folders", get(folders))
        .route("/api/roots", get(live::list_roots).post(live::add_root))
        .route("/api/events", get(live::events))
        .route("/api/view", post(view))
        .route("/api/photos/{id}", get(photo))
        .route("/api/marks", post(marks))
        .route("/api/undo", post(undo))
        .route("/api/redo", post(redo))
        .route("/api/thumbs/{id}", get(thumbs::thumb))
        .route("/api/previews/{id}", get(thumbs::preview))
        .route("/api/full/{id}", get(thumbs::full))
        .merge(crate::organise::routes())
        .merge(crate::settings::routes(&state));
    app = app.merge(crate::files::routes());
    app = app.merge(crate::geo::routes());
    app = app.merge(crate::lrcat::routes());
    app = app.merge(crate::lrcat_saved::routes());
    app = app.merge(crate::develop::routes());
    app = app.merge(crate::people::routes());
    if let Some(dir) = ui {
        let index = dir.join("index.html");
        app = app.fallback_service(
            tower_http::services::ServeDir::new(dir)
                .fallback(tower_http::services::ServeFile::new(index)),
        );
    }
    app.layer(middleware::from_fn_with_state(state.clone(), auth::guard))
        .with_state(state)
}

pub struct ApiError(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(e: E) -> Self {
        ApiError(e.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        tracing::error!("{:#}", self.0);
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{:#}", self.0)).into_response()
    }
}

/// Runs `f` with the catalog on a blocking thread, since SQLite calls block.
pub async fn with_cat<T: Send + 'static>(
    st: &Arc<AppState>,
    f: impl FnOnce(&mut Catalog) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let st = st.clone();
    Ok(tokio::task::spawn_blocking(move || {
        f(&mut st.cat.lock().unwrap_or_else(|e| e.into_inner()))
    })
    .await??)
}

#[derive(Serialize)]
struct FolderOut {
    id: u32,
    parent: Option<u32>,
    root: u32,
    name: String,
    count: u32,
}

async fn folders(State(st): St) -> Result<Json<Vec<FolderOut>>, ApiError> {
    let out = with_cat(&st, |cat| {
        let mut counts: HashMap<u32, u32> = HashMap::new();
        for &f in &cat.index.folder {
            *counts.entry(f).or_default() += 1;
        }
        let mut stmt = cat.conn.prepare(
            "SELECT f.id, f.parent_id, f.rel_path, r.path, r.id
             FROM folders f JOIN roots r ON r.id = f.root_id",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: u32 = r.get(0)?;
            let rel: String = r.get(2)?;
            // A root's own folder has an empty relative path; show the folder's name.
            let root: String = r.get(3)?;
            let shown = if rel.is_empty() { &root } else { &rel };
            Ok(FolderOut {
                id,
                parent: r.get(1)?,
                root: r.get(4)?,
                name: shown
                    .trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(shown)
                    .to_owned(),
                count: counts.get(&id).copied().unwrap_or(0),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
    .await?;
    Ok(Json(out))
}

/// Binary reply: u32 header length, JSON header padded to 4 bytes, then ids[], info[]
/// and one array per requested extra, all u32 LE.
async fn view(State(st): St, Json(spec): Json<ViewSpec>) -> Result<Response, ApiError> {
    let v = with_cat(&st, move |cat| Ok(cat.view(&spec))).await?;
    let mut head = serde_json::to_vec(&serde_json::json!({
        "count": v.ids.len(), "sections": v.sections,
        "extras": v.extras.iter().map(|(e, _)| *e).collect::<Vec<_>>()
    }))?;
    head.resize(head.len().div_ceil(4) * 4, b' ');
    let mut body = Vec::with_capacity(4 + head.len() + v.ids.len() * 8);
    body.extend_from_slice(&(head.len() as u32).to_le_bytes());
    body.extend_from_slice(&head);
    let extra = v.extras.iter().flat_map(|(_, a)| a.iter());
    for x in v.ids.iter().chain(&v.info).chain(extra) {
        body.extend_from_slice(&x.to_le_bytes());
    }
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response())
}

async fn photo(State(st): St, Path(id): Path<u32>) -> Result<Response, ApiError> {
    Ok(match with_cat(&st, move |cat| cat.photo(id)).await? {
        Some(p) => Json(p).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}

#[derive(Deserialize)]
struct MarksIn {
    ids: Vec<u32>,
    change: MarkChange,
}

/// Every marks reply lists `[id, packed marks]` pairs so open views can patch in place.
async fn marks(State(st): St, Json(m): Json<MarksIn>) -> Result<Json<serde_json::Value>, ApiError> {
    let changed = with_cat(&st, move |cat| cat.set_marks(&m.ids, &m.change)).await?;
    Ok(Json(serde_json::json!({ "changed": changed })))
}

async fn undo(State(st): St) -> Result<Json<serde_json::Value>, ApiError> {
    let changed = with_cat(&st, |cat| cat.undo()).await?;
    let kind = changed.as_ref().map(|c| c.kind());
    if let Some(nr_catalog::Undone::Gps(c)) = &changed {
        crate::geo::changed(&st, c.len());
    }
    Ok(Json(
        serde_json::json!({ "kind": kind, "changed": changed }),
    ))
}

async fn redo(State(st): St) -> Result<Json<serde_json::Value>, ApiError> {
    let changed = with_cat(&st, |cat| cat.redo()).await?;
    let kind = changed.as_ref().map(|c| c.kind());
    if let Some(nr_catalog::Undone::Gps(c)) = &changed {
        crate::geo::changed(&st, c.len());
    }
    Ok(Json(
        serde_json::json!({ "kind": kind, "changed": changed }),
    ))
}
