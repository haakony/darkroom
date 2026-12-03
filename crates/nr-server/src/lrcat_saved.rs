//! Lightroom catalogs kept in the Lightroom window, remembered by path in the settings table:
//! `GET /api/import/catalogs` (oldest first), `POST {path}` adds one, `DELETE {path}` forgets one.

use crate::AppState;
use crate::api::{ApiError, with_cat};
use crate::settings::{ensure_table, get_value, set_value};
use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::get};
use nr_catalog::Catalog;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

type St = State<Arc<AppState>>;
const KEY: &str = "lr_catalogs";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Saved {
    pub path: String,
    /// The catalog file's modification time (Unix seconds): its age, for "oldest first".
    pub modified: i64,
    pub images: u64,
    pub rated: u64,
    pub picked: u64,
    pub labelled: u64,
    /// When it was last imported, and how many photos' marks that changed.
    pub imported: Option<i64>,
    pub changed: Option<u64>,
    /// Whether the file is reachable now (not stored).
    #[serde(default, skip_deserializing)]
    pub exists: bool,
}

#[derive(Deserialize)]
struct PathIn {
    path: String,
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/api/import/catalogs", get(list).post(add).delete(remove))
}

pub fn load(cat: &Catalog) -> anyhow::Result<Vec<Saved>> {
    ensure_table(cat)?;
    let mut all: Vec<Saved> = get_value(cat, KEY)?.unwrap_or_default();
    all.sort_by(|a, b| (a.modified, &a.path).cmp(&(b.modified, &b.path)));
    Ok(all)
}

fn store(cat: &Catalog, all: &[Saved]) -> anyhow::Result<()> {
    ensure_table(cat)?;
    set_value(cat, KEY, all)
}

/// Notes a finished import on the saved entry for `path`, if there is one.
pub fn imported(cat: &Catalog, path: &str, changed: u64) -> anyhow::Result<()> {
    let mut all = load(cat)?;
    let Some(s) = all.iter_mut().find(|s| s.path == path) else {
        return Ok(());
    };
    (s.imported, s.changed) = (Some(nr_catalog::now()), Some(changed));
    store(cat, &all)
}

fn with_exists(mut all: Vec<Saved>) -> Vec<Saved> {
    for s in &mut all {
        s.exists = Path::new(&s.path).is_file();
    }
    all
}

async fn list(State(st): St) -> Result<Json<Vec<Saved>>, ApiError> {
    let all = with_cat(&st, |cat| load(cat)).await?;
    Ok(Json(
        tokio::task::spawn_blocking(move || with_exists(all)).await?,
    ))
}

/// Reads the catalog's counts; a file that is not a readable catalog is a 400.
async fn add(State(st): St, Json(b): Json<PathIn>) -> Result<axum::response::Response, ApiError> {
    let path = b.path.trim().to_owned();
    let read = tokio::task::spawn_blocking(move || counts(Path::new(&path))).await?;
    let fresh = match read {
        Ok(s) => s,
        Err(e) => return Ok((StatusCode::BAD_REQUEST, format!("{e:#}")).into_response()),
    };
    let all = with_cat(&st, move |cat| {
        let mut all = load(cat)?;
        match all.iter_mut().find(|s| s.path == fresh.path) {
            Some(s) => {
                let (imported, changed) = (s.imported, s.changed);
                *s = Saved {
                    imported,
                    changed,
                    ..fresh
                };
            }
            None => all.push(fresh),
        }
        store(cat, &all)?;
        load(cat)
    })
    .await?;
    Ok(Json(with_exists(all)).into_response())
}

async fn remove(State(st): St, Json(b): Json<PathIn>) -> Result<Json<Vec<Saved>>, ApiError> {
    let path = b.path.trim().to_owned();
    let all = with_cat(&st, move |cat| {
        let mut all = load(cat)?;
        all.retain(|s| s.path != path);
        store(cat, &all)?;
        Ok(all)
    })
    .await?;
    Ok(Json(with_exists(all)))
}

fn counts(path: &Path) -> anyhow::Result<Saved> {
    let lr = nr_lrcat::read(path)?;
    let modified = std::fs::metadata(path)?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let mut s = Saved {
        path: path.to_string_lossy().into_owned(),
        modified,
        ..Default::default()
    };
    for i in lr.images.iter().filter(|i| i.master.is_none()) {
        s.images += 1;
        s.rated += u64::from(i.rating > 0);
        s.picked += u64::from(i.pick == 1);
        s.labelled += u64::from(!i.label.trim().is_empty());
    }
    Ok(s)
}
