//! Lightroom catalog import: `POST /api/import/lrcat {path, dry_run?, keep_missing?}` starts
//! a job and answers `{job}`; `GET /api/import/lrcat/{job}` reports its progress and summary.

use crate::AppState;
use crate::api::ApiError;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use nr_catalog::Catalog;
use nr_lrcat::folders::Choice;
use nr_lrcat::{Importer, Summary};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

type St = State<Arc<AppState>>;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/import/lrcat", post(start))
        .route("/api/import/lrcat/{job}", get(status))
}

#[derive(Clone, Debug, Serialize)]
pub struct Job {
    pub job: u32,
    pub path: String,
    pub dry_run: bool,
    /// "running", "done" or "failed".
    pub state: &'static str,
    /// "read", "roots", "index", "apply" or "done".
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    pub summary: Option<Summary>,
}

static JOBS: LazyLock<Mutex<HashMap<u32, Job>>> = LazyLock::new(Default::default);
static NEXT: AtomicU32 = AtomicU32::new(1);

fn jobs() -> MutexGuard<'static, HashMap<u32, Job>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Deserialize)]
struct StartIn {
    path: String,
    #[serde(default)]
    dry_run: bool,
    /// Keep images found nowhere as missing photos; on unless turned off.
    #[serde(default = "yes")]
    keep_missing: bool,
    /// Lightroom folder (as the summary's `folders` show it) to a folder here, or null to skip.
    #[serde(default)]
    choices: HashMap<String, Option<String>>,
}

fn yes() -> bool {
    true
}

/// Checks that the file is a catalog we can read (400 with a plain message if not),
/// then runs the import on its own thread.
async fn start(State(st): St, Json(b): Json<StartIn>) -> Result<Response, ApiError> {
    let path = std::path::PathBuf::from(b.path.trim());
    let check = path.clone();
    if let Err(e) =
        tokio::task::spawn_blocking(move || nr_lrcat::open::open(&check).map(drop)).await?
    {
        return Ok((StatusCode::BAD_REQUEST, format!("{e:#}")).into_response());
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let job = Job {
        job: id,
        path: path.to_string_lossy().into_owned(),
        dry_run: b.dry_run,
        state: "running",
        phase: "read",
        done: 0,
        total: 0,
        error: None,
        summary: None,
    };
    jobs().insert(id, job);
    std::thread::Builder::new()
        .name(format!("nr-lrcat-{id}"))
        .spawn(move || {
            let out = run(&st, id, &path, &b);
            let mut j = jobs();
            let Some(job) = j.get_mut(&id) else { return };
            match out {
                Ok(summary) => (job.state, job.summary) = ("done", Some(summary)),
                Err(e) => {
                    tracing::error!("Lightroom import failed: {e:#}");
                    (job.state, job.error) = ("failed", Some(format!("{e:#}")));
                }
            }
            job.phase = "done";
            emit(&st, job);
        })?;
    Ok(Json(json!({ "job": id })).into_response())
}

async fn status(Path(job): Path<u32>) -> Response {
    match jobs().get(&job) {
        Some(j) => Json(j.clone()).into_response(),
        None => (StatusCode::NOT_FOUND, format!("no import job {job}")).into_response(),
    }
}

/// `{"type":"job","kind":"import",...}` on the event channel.
fn emit(st: &AppState, j: &Job) {
    let msg = json!({
        "type": "job", "kind": "import", "job": j.job, "phase": j.phase, "state": j.state,
        "done": j.done, "total": j.total, "dry_run": j.dry_run,
    });
    let _ = st.events.send(msg.to_string());
}

fn progress(st: &AppState, id: u32, phase: &'static str, done: u64, total: u64) {
    let mut j = jobs();
    if let Some(job) = j.get_mut(&id) {
        (job.phase, job.done, job.total) = (phase, done, total);
        emit(st, job);
    }
}

fn run(st: &AppState, id: u32, path: &std::path::Path, b: &StartIn) -> anyhow::Result<Summary> {
    let dry = b.dry_run;
    progress(st, id, "read", 0, 1);
    let lr = nr_lrcat::read(path)?;
    let mut imp = Importer::new(&lr, dry);
    imp.keep_missing = b.keep_missing;
    for (lr, to) in &b.choices {
        let c = match to {
            Some(dir) => Choice::To(dir.trim().into()),
            None => Choice::Skip,
        };
        imp.choose(lr, c);
    }
    progress(st, id, "roots", 0, lr.roots.len() as u64);
    let lock = || st.cat.lock().unwrap_or_else(|e| e.into_inner());
    let index = imp.roots(&mut lock())?;
    if !dry {
        let total = index.len() as u64;
        progress(st, id, "index", 0, total);
        let waits: Vec<_> = index.iter().map(|&r| st.indexer.queue_wait(r)).collect();
        for (i, rx) in waits.into_iter().enumerate() {
            // A closed channel means the indexer stopped; match whatever got indexed.
            let _ = rx.recv();
            progress(st, id, "index", i as u64 + 1, total);
        }
    }
    type Step<'a> = fn(&mut Importer<'a>, &mut Catalog) -> anyhow::Result<()>;
    let steps: [Step; 6] = [
        Importer::match_files,
        |imp, _| {
            imp.folders();
            Ok(())
        },
        Importer::marks,
        Importer::keywords,
        Importer::albums,
        Importer::stacks,
    ];
    for (i, step) in steps.iter().enumerate() {
        progress(st, id, "apply", i as u64, steps.len() as u64 + 1);
        step(&mut imp, &mut lock())?;
    }
    imp.virtual_copies();
    if !dry {
        let changed = imp.summary.files.matched + imp.summary.files.missing;
        let msg = json!({ "type": "photos", "added": 0, "changed": changed });
        let _ = st.events.send(msg.to_string());
        let key = path.to_string_lossy();
        crate::lrcat_saved::imported(&lock(), &key, imp.summary.marks.changed)?;
    }
    Ok(imp.summary)
}
