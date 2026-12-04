//! Develop (M3): edit documents, live renders, history, presets, LUTs, virtual copies and
//! export. The engine keeps the proxy cache and loaded LUTs and refreshes edited tiers.

mod edit;
mod export;
mod library;
mod original;
mod render;

use crate::AppState;
use axum::{
    Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post},
};
use nr_catalog::{Catalog, Refused};
use nr_image::raw::{PreviewOnly, RawDecoder, Rawler};
use nr_image::{EditDoc, Lut, ProxyCache};
use nr_index::{Images, PREVIEW_EDGE, Source};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/photos/{id}/edit",
            get(edit::get_edit).put(edit::put_edit),
        )
        .route("/api/photos/{id}/history", get(edit::history))
        .route("/api/photos/{id}/history/{n}/restore", post(edit::restore))
        .route(
            "/api/photos/{id}/virtual",
            post(edit::virtual_copy).delete(edit::remove_virtual),
        )
        .route("/api/edits/apply", post(edit::apply))
        .route("/api/render", post(render::render))
        .route(
            "/api/presets",
            get(library::presets).post(library::create_preset),
        )
        .route(
            "/api/presets/{id}",
            patch(library::edit_preset).delete(library::delete_preset),
        )
        .route("/api/luts", get(library::luts).post(library::import_lut))
        .route("/api/luts/{id}", delete(library::delete_lut))
        .route("/api/export", post(export::export))
}

/// Refused requests answer 400 or 404 with a plain message, anything else 500.
pub struct DevError(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for DevError {
    fn from(e: E) -> Self {
        DevError(e.into())
    }
}

impl IntoResponse for DevError {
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

pub type Reply = Result<Json<Value>, DevError>;

/// Runs blocking work (catalog or pixels) off the async threads.
pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, DevError> {
    Ok(tokio::task::spawn_blocking(f).await??)
}

/// Runs `f` with the catalog locked on a blocking thread.
pub async fn with_cat<T: Send + 'static>(
    st: &Arc<AppState>,
    f: impl FnOnce(&mut Catalog) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, DevError> {
    let cat = st.cat.clone();
    blocking(move || f(&mut cat.lock().unwrap_or_else(|e| e.into_inner()))).await
}

/// Ids whose tiers should be re-rendered, optionally reported as job progress.
struct Regen {
    ids: Vec<u32>,
    job: Option<u32>,
}

pub struct Develop {
    cat: Arc<Mutex<Catalog>>,
    images: Arc<Images>,
    events: broadcast::Sender<String>,
    pub proxies: ProxyCache,
    luts: Mutex<HashMap<u32, Arc<Lut>>>,
    geom: render::GeomCache,
    raw: Box<dyn RawDecoder>,
    regen: Mutex<Sender<Regen>>,
    /// Set while an apply job saves, so the edit hook tags its refresh with the job.
    pending_job: Mutex<Option<u32>>,
    jobs: AtomicU32,
}

impl Develop {
    /// Creates the engine, hooks it into the image tiers and the catalog's edit changes,
    /// and starts the thread that refreshes edited thumbnails and previews.
    pub fn start(
        cat: Arc<Mutex<Catalog>>,
        images: Arc<Images>,
        events: broadcast::Sender<String>,
    ) -> anyhow::Result<Arc<Develop>> {
        let mb: usize = std::env::var("NR_PROXY_MB")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1536);
        let raw: Box<dyn RawDecoder> = match std::env::var("NR_RAW_DECODE").as_deref() {
            Ok("0") => Box::new(PreviewOnly),
            _ => Box::new(Rawler),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let dev = Arc::new(Develop {
            cat: cat.clone(),
            images: images.clone(),
            events,
            proxies: ProxyCache::new(mb << 20),
            luts: Mutex::new(HashMap::new()),
            geom: render::GeomCache::default(),
            raw,
            regen: Mutex::new(tx),
            pending_job: Mutex::new(None),
            jobs: AtomicU32::new(0),
        });
        let d = dev.clone();
        images.set_renderer(Arc::new(move |src: &Source, edge: u32| {
            d.render_tier(src, edge)
        }));
        let d = Arc::downgrade(&dev);
        cat.lock()
            .unwrap_or_else(|e| e.into_inner())
            .edits_changed
            .push(Box::new(move |ids: &[u32]| {
                if let Some(d) = d.upgrade() {
                    let job = d.pending_job.lock().unwrap().take();
                    d.queue(ids.to_vec(), job);
                }
            }));
        let d = Arc::downgrade(&dev);
        std::thread::Builder::new()
            .name("nr-develop-regen".into())
            .spawn(move || regen_loop(d, rx))?;
        Ok(dev)
    }

    fn queue(&self, ids: Vec<u32>, job: Option<u32>) {
        let _ = self.regen.lock().unwrap().send(Regen { ids, job });
    }

    pub fn next_job(&self) -> u32 {
        self.jobs.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn emit(&self, v: Value) {
        let _ = self.events.send(v.to_string());
    }

    /// The loaded LUT for `id`: a built-in look or a parsed catalog entry.
    pub fn lut(&self, id: u32) -> Option<Arc<Lut>> {
        if let Some(l) = self.luts.lock().unwrap().get(&id) {
            return Some(l.clone());
        }
        let data = self
            .cat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lut_data(id)
            .ok()
            .flatten()?;
        let lut = match (data.kind.as_str(), data.data) {
            ("builtin", _) => nr_image::looks::builtin(id as usize - 1)?,
            ("hald", Some(bytes)) => nr_image::cube::parse_hald(&bytes).ok()?,
            (_, Some(bytes)) => {
                nr_image::cube::parse_cube(std::str::from_utf8(&bytes).ok()?).ok()?
            }
            _ => return None,
        };
        let lut = Arc::new(lut);
        self.luts.lock().unwrap().insert(id, lut.clone());
        Some(lut)
    }

    pub fn forget_lut(&self, id: u32) {
        self.luts.lock().unwrap().remove(&id);
    }

    /// Thumbnail and preview tiers of an edited photo, rendered from its proxy.
    fn render_tier(&self, src: &Source, edge: u32) -> anyhow::Result<image::RgbImage> {
        let doc = EditDoc::parse_str(src.edit.as_deref().unwrap_or("null"))?;
        let proxy = self.proxy(src)?;
        let lut = doc.lut.and_then(|l| self.lut(l.id));
        let p = nr_image::render::Params {
            doc: &doc,
            lut: lut.as_deref(),
            base: nr_image::tone::Base::for_origin(proxy.origin),
            edge: Some(edge),
        };
        let out = nr_image::render(&proxy.img, proxy.full, &p);
        Ok(nr_image::output::to_rgb8(&out))
    }

    pub fn proxy(&self, src: &Source) -> anyhow::Result<Arc<nr_image::Proxy>> {
        let format = src
            .format
            .ok_or_else(|| anyhow::anyhow!("unknown format"))?;
        let key = nr_image::proxy::Key::of(&src.path, src.orientation);
        self.proxies.get(&key, || {
            nr_image::proxy::load(&src.path, format, src.orientation, self.raw.as_ref())
        })
    }
}

fn regen_loop(dev: std::sync::Weak<Develop>, rx: Receiver<Regen>) {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .thread_name(|i| format!("nr-regen-{i}"))
        .build()
        .expect("regen pool");
    while let Ok(item) = rx.recv() {
        let Some(dev) = dev.upgrade() else { return };
        let total = item.ids.len();
        let done = AtomicU32::new(0);
        let progress = |n: u32| {
            if let Some(job) = item.job {
                dev.emit(
                    serde_json::json!({"type": "job", "kind": "apply", "job": job,
                    "done": n, "total": total}),
                );
            }
        };
        progress(0);
        pool.install(|| {
            use rayon::prelude::*;
            item.ids.par_iter().for_each(|&id| {
                if let Ok(Some(src)) = dev.images.source(id)
                    && !src.synthetic
                    && let Err(e) = dev.images.tier(&src, PREVIEW_EDGE, 85)
                {
                    tracing::warn!("refreshing photo {id}: {e:#}");
                }
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n as usize == total || n.is_multiple_of(8) {
                    progress(n);
                }
            });
        });
    }
}
