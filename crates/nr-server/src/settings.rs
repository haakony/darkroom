//! Catalog settings: sidecar auto-write, the quick keyword bar and the map style. They live in a small
//! key/value table created on first use, so they need no migration slot.

use crate::AppState;
use crate::api::{ApiError, with_cat};
use axum::{Json, Router, extract::State, routing::get};
use nr_catalog::Catalog;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

type St = State<Arc<AppState>>;

/// Most keywords the quick keyword bar holds (Alt+1..9).
const QUICK_MAX: usize = 9;
/// MapLibre style of the map view: OpenFreeMap needs no key.
pub const MAP_STYLE: &str = "https://tiles.openfreemap.org/styles/liberty";

#[derive(Serialize, Debug, PartialEq)]
pub struct Settings {
    /// Write `.xmp` sidecars after marks or keyword changes (default on).
    pub xmp_write: bool,
    /// `NR_XMP_WRITE=0` turned auto-write off for this process, whatever the setting says.
    pub xmp_env_off: bool,
    pub quick_keywords: Vec<u32>,
    /// MapLibre style URL for the map view.
    pub map_style: String,
}

#[derive(Deserialize)]
struct SettingsIn {
    xmp_write: Option<bool>,
    quick_keywords: Option<Vec<u32>>,
    /// Blank restores the default.
    map_style: Option<String>,
}

/// The settings routes; also applies the saved auto-write setting to the sidecar queue.
pub fn routes(st: &Arc<AppState>) -> Router<Arc<AppState>> {
    let saved = read(&st.cat.lock().unwrap_or_else(|e| e.into_inner())).map(|s| s.xmp_write);
    match saved {
        Ok(on) => apply(st, on),
        Err(e) => tracing::warn!("could not read settings: {e:#}"),
    }
    Router::new().route("/api/settings", get(get_settings).put(put_settings))
}

fn apply(st: &AppState, on: bool) {
    if let Some(q) = &st.xmp {
        q.set_on(on);
    }
}

pub(crate) fn ensure_table(cat: &Catalog) -> anyhow::Result<()> {
    cat.conn.execute(
        "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        [],
    )?;
    Ok(())
}

pub(crate) fn get_value<T: serde::de::DeserializeOwned>(
    cat: &Catalog,
    key: &str,
) -> anyhow::Result<Option<T>> {
    let raw: Option<String> = cat
        .conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
}

pub(crate) fn set_value<T: Serialize + ?Sized>(
    cat: &Catalog,
    key: &str,
    v: &T,
) -> anyhow::Result<()> {
    cat.conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, serde_json::to_string(v)?],
    )?;
    Ok(())
}

pub fn read(cat: &Catalog) -> anyhow::Result<Settings> {
    ensure_table(cat)?;
    Ok(Settings {
        xmp_write: get_value(cat, "xmp_write")?.unwrap_or(true),
        xmp_env_off: !nr_index::xmpq::enabled(),
        quick_keywords: get_value(cat, "quick_keywords")?.unwrap_or_default(),
        map_style: get_value::<String>(cat, "map_style")?
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| MAP_STYLE.into()),
    })
}

async fn get_settings(State(st): St) -> Result<Json<Settings>, ApiError> {
    Ok(Json(with_cat(&st, |cat| read(cat)).await?))
}

async fn put_settings(
    State(st): St,
    Json(b): Json<SettingsIn>,
) -> Result<Json<Settings>, ApiError> {
    let out = with_cat(&st, move |cat| {
        ensure_table(cat)?;
        if let Some(on) = b.xmp_write {
            set_value(cat, "xmp_write", &on)?;
        }
        if let Some(ids) = b.quick_keywords {
            let mut q: Vec<u32> = Vec::new();
            ids.into_iter().filter(|&id| id != 0).for_each(|id| {
                if !q.contains(&id) {
                    q.push(id);
                }
            });
            q.truncate(QUICK_MAX);
            set_value(cat, "quick_keywords", &q)?;
        }
        if let Some(style) = b.map_style {
            set_value(cat, "map_style", &style.trim())?;
        }
        read(cat)
    })
    .await?;
    apply(&st, out.xmp_write);
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    async fn send(
        app: &Router,
        method: &str,
        body: Option<serde_json::Value>,
    ) -> serde_json::Value {
        let req = Request::builder()
            .method(method)
            .uri("/api/settings")
            .header("host", "127.0.0.1:1")
            .header("x-nr-token", "t")
            .header("content-type", "application/json")
            .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert!(resp.status().is_success(), "{}", resp.status());
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn settings_persist_and_switch_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let cat_dir = dir.path().join("cat");
        let cat = Catalog::open(&cat_dir).unwrap();
        let st = AppState::with_sidecars(&cat_dir, cat, "t".into(), 1, true).unwrap();
        let app = api::router(st.clone(), None);
        let s = send(&app, "GET", None).await;
        assert_eq!(s["xmp_write"], true);
        assert_eq!(s["quick_keywords"], serde_json::json!([]));
        let body = serde_json::json!({"xmp_write": false, "quick_keywords": [3, 3, 1, 2, 4, 5, 6, 7, 8, 9, 10]});
        let s = send(&app, "PUT", Some(body)).await;
        assert_eq!(s["xmp_write"], false);
        assert_eq!(
            s["quick_keywords"],
            serde_json::json!([3, 1, 2, 4, 5, 6, 7, 8, 9])
        );
        assert!(!st.xmp.as_ref().unwrap().is_on());
        // A fresh router (as on the next start) reads the saved value back and applies it.
        let saved = read(&st.cat.lock().unwrap_or_else(|e| e.into_inner())).unwrap();
        assert!(!saved.xmp_write);
        send(&app, "PUT", Some(serde_json::json!({"xmp_write": true}))).await;
        assert!(st.xmp.as_ref().unwrap().is_on());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn map_style_defaults_saves_and_resets() {
        let dir = tempfile::tempdir().unwrap();
        let cat_dir = dir.path().join("cat");
        let cat = Catalog::open(&cat_dir).unwrap();
        let st = AppState::with_sidecars(&cat_dir, cat, "t".into(), 1, false).unwrap();
        let app = api::router(st, None);
        assert_eq!(send(&app, "GET", None).await["map_style"], MAP_STYLE);
        let mine = "https://example.test/style.json";
        let body = serde_json::json!({ "map_style": format!(" {mine} ") });
        let s = send(&app, "PUT", Some(body)).await;
        assert_eq!(
            (s["map_style"].as_str(), s["xmp_write"].as_bool()),
            (Some(mine), Some(true))
        );
        assert_eq!(send(&app, "GET", None).await["map_style"], mine);
        let s = send(&app, "PUT", Some(serde_json::json!({ "map_style": "" }))).await;
        assert_eq!(s["map_style"], MAP_STYLE, "blank restores the default");
    }
}
