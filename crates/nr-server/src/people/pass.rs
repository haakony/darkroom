//! The faces pass: one low-priority thread that looks for faces on every photo the catalog
//! has not scanned at its current file version, then groups the new faces.

use super::crop::unedited;
use crate::AppState;
use anyhow::Result;
use image::RgbImage;
use nr_catalog::people::NewFace;
use rayon::prelude::*;
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Finds faces in an image; the models in production, a stand-in in tests.
pub trait Analyse: Send + Sync {
    fn faces(&self, img: &RgbImage) -> Result<Vec<NewFace>>;
}

impl Analyse for nr_faces::Engine {
    fn faces(&self, img: &RgbImage) -> Result<Vec<NewFace>> {
        Ok(self
            .analyse(img)?
            .into_iter()
            .map(|f| NewFace {
                x: f.x,
                y: f.y,
                w: f.w,
                h: f.h,
                score: f.score,
                landmarks: f.landmarks,
                embedding: f.embedding,
            })
            .collect())
    }
}

/// Where the pass is, for `GET /api/people`.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PassState {
    /// "off" (no models or not started), "idle", "running", "waiting" (for indexing) or "error".
    pub state: &'static str,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
}

pub struct Faces {
    models: Mutex<Option<PathBuf>>,
    wake: Mutex<Option<Sender<()>>>,
    pub(crate) state: Mutex<PassState>,
}

/// Photos analysed between groupings, progress events and indexer checks.
const CHUNK: usize = 16;

impl Faces {
    pub fn new(models: Option<PathBuf>) -> Arc<Faces> {
        Arc::new(Faces {
            models: Mutex::new(models),
            wake: Mutex::new(None),
            state: Mutex::new(PassState {
                state: "off",
                ..Default::default()
            }),
        })
    }

    pub fn models(&self) -> Option<PathBuf> {
        self.models.lock().unwrap().clone()
    }

    #[cfg(test)]
    pub fn set_models(&self, dir: Option<PathBuf>) {
        *self.models.lock().unwrap() = dir;
    }

    /// Asks a started pass to look for new work.
    pub fn wake(&self) {
        if let Some(tx) = &*self.wake.lock().unwrap() {
            let _ = tx.send(());
        }
    }

    /// The indexer hook: every finished indexing pass wakes the faces pass.
    pub fn hook(self: &Arc<Self>) -> nr_index::indexer::AfterPass {
        let me = self.clone();
        Arc::new(move || me.wake())
    }

    fn set(&self, f: impl FnOnce(&mut PassState)) {
        f(&mut self.state.lock().unwrap());
    }
}

/// Starts the pass with the models when they are present; otherwise it stays "off".
pub fn start(st: &Arc<AppState>) {
    let Some(dir) = st.faces.models() else {
        tracing::info!(
            "face models missing; run {} to turn on people",
            nr_faces::models::FETCH
        );
        return;
    };
    let engine = Arc::new(Mutex::new(None::<Arc<nr_faces::Engine>>));
    let load = move || -> Result<Arc<dyn Analyse>> {
        let mut e = engine.lock().unwrap();
        if e.is_none() {
            *e = Some(Arc::new(nr_faces::Engine::load(&dir)?));
        }
        Ok(e.clone().unwrap())
    };
    start_with(st, load);
}

/// As `start`, with the analyser made by `load` when there is first work to do.
pub fn start_with(
    st: &Arc<AppState>,
    load: impl Fn() -> Result<Arc<dyn Analyse>> + Send + 'static,
) {
    let (tx, rx) = channel();
    *st.faces.wake.lock().unwrap() = Some(tx);
    st.faces.set(|s| s.state = "idle");
    let st = st.clone();
    let spawned = std::thread::Builder::new()
        .name("nr-faces".into())
        .spawn(move || worker(st, rx, load));
    if let Err(e) = spawned {
        tracing::error!("cannot start the faces pass: {e}");
    }
}

fn worker(st: Arc<AppState>, rx: Receiver<()>, load: impl Fn() -> Result<Arc<dyn Analyse>>) {
    nr_index::indexer::lowest_priority();
    let threads = std::env::var("NR_FACES_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map_or(1, |n| n.get() / 4)
                .max(1)
        });
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("nr-faces-{i}"))
        .start_handler(|_| nr_index::indexer::lowest_priority())
        .build();
    let Ok(pool) = pool else { return };
    loop {
        if let Err(e) = run_pass(&st, &pool, &load) {
            tracing::error!("faces pass failed: {e:#}");
            st.faces
                .set(|s| (s.state, s.error) = ("error", Some(format!("{e:#}"))));
        }
        if rx.recv().is_err() {
            return;
        }
        while rx.try_recv().is_ok() {}
    }
}

fn emit(st: &AppState, v: serde_json::Value) {
    let _ = st.events.send(v.to_string());
}

/// Groups loose faces in short locked batches; tells views when groups changed.
pub fn group(st: &AppState) -> Result<u32> {
    let mut assigned = 0;
    loop {
        let s = st
            .cat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cluster_faces()?;
        assigned += s.assigned;
        if !s.more {
            break;
        }
    }
    if assigned > 0 {
        emit(st, json!({"type": "people", "assigned": assigned}));
    }
    Ok(assigned)
}

/// Scans every photo waiting for faces, then groups; returns how many photos it scanned.
pub fn run_pass(
    st: &AppState,
    pool: &rayon::ThreadPool,
    load: &dyn Fn() -> Result<Arc<dyn Analyse>>,
) -> Result<u64> {
    let todo = st
        .cat
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .faces_todo()?;
    let total = todo.len() as u64;
    if total == 0 {
        group(st)?;
        st.faces.set(|s| s.state = "idle");
        return Ok(0);
    }
    let an = load()?;
    st.faces.set(|s| {
        *s = PassState {
            state: "running",
            total,
            ..Default::default()
        }
    });
    emit(
        st,
        json!({"type": "job", "kind": "faces", "done": 0, "total": total}),
    );
    let (done, skipped) = (AtomicU64::new(0), AtomicU64::new(0));
    let t = Instant::now();
    for chunk in todo.chunks(CHUNK) {
        while st.indexer.busy() {
            st.faces.set(|s| s.state = "waiting");
            std::thread::sleep(Duration::from_millis(500));
        }
        st.faces.set(|s| s.state = "running");
        pool.install(|| {
            chunk.par_iter().for_each(|(id, stamp)| {
                match scan_photo(st, an.as_ref(), *id, stamp) {
                    Ok(true) => {}
                    Ok(false) => drop(skipped.fetch_add(1, Ordering::Relaxed)),
                    Err(e) => tracing::warn!("faces on photo {id} failed: {e:#}"),
                }
                done.fetch_add(1, Ordering::Relaxed);
            })
        });
        group(st)?;
        let d = done.load(Ordering::Relaxed);
        st.faces.set(|s| s.done = d);
        emit(
            st,
            json!({"type": "job", "kind": "faces", "done": d, "total": total}),
        );
    }
    st.faces.set(|s| s.state = "idle");
    let skipped = skipped.load(Ordering::Relaxed);
    tracing::info!(
        photos = total,
        skipped,
        secs = t.elapsed().as_secs_f64(),
        "faces pass done"
    );
    if skipped > 0 {
        tracing::info!(
            "{skipped} photos skipped: their files are unreachable; they are scanned once the folder is back"
        );
    }
    Ok(total)
}

/// Finds and stores the faces on one photo; an undecodable photo is stored with none.
/// Returns false, storing nothing, when the file is unreachable, so a later pass retries it.
fn scan_photo(st: &AppState, an: &dyn Analyse, id: u32, stamp: &str) -> Result<bool> {
    let found = match st.images.source(id)? {
        None => return Ok(true),
        Some(src) => match unedited(&st.images, &src)? {
            Some(img) => an.faces(&img)?,
            None if !src.synthetic && !nr_index::images::reachable(&src.path) => return Ok(false),
            None => Vec::new(),
        },
    };
    st.cat
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .save_faces(id, stamp, &found)?;
    Ok(true)
}
