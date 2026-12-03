mod api;
mod auth;
mod develop;
mod files;
mod geo;
mod live;
mod lrcat;
mod lrcat_saved;
mod online;
mod organise;
mod people;
mod settings;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_develop;
#[cfg(test)]
mod tests_edit;
#[cfg(test)]
mod tests_files;
#[cfg(test)]
mod tests_geo;
#[cfg(test)]
mod tests_lrcat;
#[cfg(test)]
mod tests_lrcat_saved;
#[cfg(test)]
mod tests_online;
#[cfg(test)]
mod tests_organise;
#[cfg(test)]
mod tests_people;
#[cfg(test)]
mod tests_people_ops;
mod thumbs;

use anyhow::{Context, Result, bail};
use nr_catalog::Catalog;
use nr_index::{Event, Images, Indexer, Options, XmpQueue};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::{Semaphore, broadcast};

pub struct AppState {
    pub cat: Arc<Mutex<Catalog>>,
    pub images: Arc<Images>,
    pub indexer: Indexer,
    /// Develop engine: proxies, LUTs, edited-tier refresh.
    pub develop: Arc<develop::Develop>,
    /// The faces pass (started by `people::start`) and where the models are.
    pub faces: Arc<people::Faces>,
    /// Sidecar auto-write; `None` when `NR_XMP_WRITE=0`.
    pub xmp: Option<XmpQueue>,
    /// JSON event messages for `WS /api/events`.
    pub events: broadcast::Sender<String>,
    /// Bounds decodes started by requests, so a scroll burst cannot exhaust memory.
    pub renders: Semaphore,
    pub token: String,
    pub port: u16,
}

impl AppState {
    /// Opens the image tiers and the indexer; `NR_XMP_WRITE` decides sidecar auto-write.
    pub fn new(dir: &Path, cat: Catalog, token: String, port: u16) -> Result<Arc<AppState>> {
        Self::with_sidecars(dir, cat, token, port, nr_index::xmpq::enabled())
    }

    /// As `new`, with sidecar auto-write chosen by the caller instead of the environment.
    pub fn with_sidecars(
        dir: &Path,
        cat: Catalog,
        token: String,
        port: u16,
        sidecars: bool,
    ) -> Result<Arc<AppState>> {
        let cat = Arc::new(Mutex::new(cat));
        let (events, _) = broadcast::channel(4096);
        let tx = events.clone();
        let sink: nr_index::EventSink = Arc::new(move |e: Event| {
            let _ = tx.send(e.to_json());
        });
        let cache_mb: u64 = std::env::var("NR_CACHE_MB")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4096);
        let images = Arc::new(Images::open(
            dir,
            cat.clone(),
            sink.clone(),
            cache_mb << 20,
        )?);
        let develop = develop::Develop::start(cat.clone(), images.clone(), events.clone())?;
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let threads = std::env::var("NR_INDEX_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or((cores / 2).clamp(1, 12));
        let xmp = match sidecars {
            true => Some(XmpQueue::start(
                dir,
                cat.clone(),
                sink.clone(),
                std::time::Duration::from_secs(1),
            )?),
            false => None,
        };
        if let Some(q) = &xmp {
            cat.lock()
                .unwrap_or_else(|e| e.into_inner())
                .photos_changed
                .push(q.hook());
        }
        let faces = people::Faces::new(nr_faces::models::find());
        let opts = Options {
            threads,
            after_pass: Some(faces.hook()),
            xmp: xmp.clone(),
            watch: std::env::var("NR_WATCH").map_or(true, |v| v.trim() != "0"),
        };
        let indexer = Indexer::start_with(dir, cat.clone(), images.clone(), sink, opts)?;
        Ok(Arc::new(AppState {
            cat,
            images,
            indexer,
            develop,
            faces,
            xmp,
            events,
            renders: Semaphore::new((cores / 2).clamp(2, 16)),
            token,
            port,
        }))
    }

    /// Re-scans every root whose folder is present, picking up changes made while closed.
    pub fn rescan_all(&self) -> Result<()> {
        let roots = nr_index::roots::all(&self.cat.lock().unwrap_or_else(|e| e.into_inner()))?;
        for (id, path) in roots {
            if path.is_dir() {
                self.indexer.queue(id);
            }
        }
        Ok(())
    }
}

struct Args {
    catalog: PathBuf,
    ui: Option<PathBuf>,
    port: u16,
    token: Option<String>,
}

fn parse_args() -> Result<Args> {
    let mut it = std::env::args().skip(1);
    let mut args = Args {
        catalog: PathBuf::new(),
        ui: None,
        port: 0,
        token: std::env::var("NR_TOKEN").ok(),
    };
    while let Some(a) = it.next() {
        let mut val = || it.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--catalog" => args.catalog = val()?.into(),
            "--ui" => args.ui = Some(val()?.into()),
            "--port" => args.port = val()?.parse().context("--port")?,
            _ => bail!(
                "unknown argument {a}\nusage: nr-core --catalog <dir> [--ui <dir>] [--port <n>]"
            ),
        }
    }
    if args.catalog.as_os_str().is_empty() {
        bail!("--catalog <dir> is required");
    }
    Ok(args)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let args = parse_args()?;
    let cat = tokio::task::spawn_blocking({
        let dir = args.catalog.clone();
        move || Catalog::open(&dir)
    })
    .await??;
    let listener =
        tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], args.port))).await?;
    let port = listener.local_addr()?.port();
    let token = args.token.unwrap_or_else(auth::random_token);
    tracing::info!(photos = cat.index.ids.len(), port, "catalog open");
    let state = AppState::new(&args.catalog, cat, token, port)?;
    state.rescan_all()?;
    geo::start_backfill(&state);
    people::start(&state);
    online::start(&state);
    let app = api::router(state.clone(), args.ui);
    // The Electron shell waits for this exact line on stdout.
    println!("NR_CORE_READY {}", serde_json::json!({ "port": port }));
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    if let Some(q) = state.xmp.clone() {
        tokio::task::spawn_blocking(move || q.flush(std::time::Duration::from_secs(10))).await?;
    }
    Ok(())
}

/// Stops on Ctrl-C, SIGTERM, or (with NR_STDIN_SHUTDOWN=1) when the parent closes our
/// stdin, which is how the Electron shell asks for a clean stop on Windows too.
async fn shutdown() {
    let stdin_closed = async {
        if std::env::var("NR_STDIN_SHUTDOWN").as_deref() != Ok("1") {
            return std::future::pending::<()>().await;
        }
        use tokio::io::AsyncReadExt;
        let (mut input, mut buf) = (tokio::io::stdin(), [0u8; 64]);
        while matches!(input.read(&mut buf).await, Ok(n) if n > 0) {}
    };
    #[cfg(unix)]
    let term = async {
        let kind = tokio::signal::unix::SignalKind::terminate();
        match tokio::signal::unix::signal(kind) {
            Ok(mut t) => drop(t.recv().await),
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term => {}
        _ = stdin_closed => {}
    }
}
