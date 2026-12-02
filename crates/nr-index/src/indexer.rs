//! The background indexer: one thread working through a queue of roots, each run
//! going scan, metadata, thumbs, done, with a worker pool for the heavy parts.

use crate::batch::Writer;
use crate::events::{Event, EventSink, Phase, Throttle};
use crate::images::Images;
use crate::meta::{self, Meta};
use crate::scan::{self, Found};
use anyhow::Result;
use nr_catalog::Catalog;
use nr_catalog::index::PhotoIndex;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Indexer {
    tx: Sender<u32>,
    pending: Arc<Mutex<HashSet<u32>>>,
}

struct Ctx {
    db: PathBuf,
    cat: Arc<Mutex<Catalog>>,
    images: Arc<Images>,
    events: EventSink,
    pool: rayon::ThreadPool,
}

/// Photos read and written per catalog transaction.
const BATCH: usize = 256;

impl Indexer {
    pub fn start(
        cat_dir: &Path,
        cat: Arc<Mutex<Catalog>>,
        images: Arc<Images>,
        events: EventSink,
        threads: usize,
    ) -> Result<Indexer> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads.max(1))
            .thread_name(|i| format!("nr-index-{i}"))
            .start_handler(|_| lower_priority())
            .build()?;
        let ctx = Ctx {
            db: cat_dir.join("catalog.db"),
            cat,
            images,
            events,
            pool,
        };
        let (tx, rx) = channel::<u32>();
        let pending = Arc::new(Mutex::new(HashSet::new()));
        let p = pending.clone();
        std::thread::Builder::new()
            .name("nr-indexer".into())
            .spawn(move || {
                for root in rx {
                    p.lock().unwrap_or_else(|e| e.into_inner()).remove(&root);
                    let t = std::time::Instant::now();
                    if let Err(e) = index_root(&ctx, root) {
                        tracing::error!("indexing root {root} failed: {e:#}");
                        (ctx.events)(job(root, Phase::Done, 0, 0));
                    }
                    tracing::info!(root, secs = t.elapsed().as_secs_f64(), "root indexed");
                }
            })?;
        Ok(Indexer { tx, pending })
    }

    /// Queues a (re)scan of `root` unless one is already waiting.
    pub fn queue(&self, root: u32) {
        if self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(root)
        {
            let _ = self.tx.send(root);
        }
    }
}

/// Background work yields the CPU to request threads. On Linux `setpriority` with
/// who = 0 changes only the calling thread; elsewhere it would renice the process.
#[cfg(target_os = "linux")]
fn lower_priority() {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

#[cfg(not(target_os = "linux"))]
fn lower_priority() {}

fn job(root: u32, phase: Phase, done: u64, total: u64) -> Event {
    Event::Job {
        root,
        phase,
        done,
        total,
    }
}

fn index_root(ctx: &Ctx, root: u32) -> Result<()> {
    let emit = |e| (ctx.events)(e);
    let mut w = Writer::open(&ctx.db, root)?;
    let root_path = PathBuf::from(&w.root_path);
    if !root_path.is_dir() {
        let n = w.photo_ids()?.len() as u64;
        emit(job(root, Phase::Done, n, n));
        return Ok(());
    }
    let skip: Vec<PathBuf> = {
        let cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
        crate::roots::all(&cat)?
    }
    .into_iter()
    .map(|(_, p)| p)
    .filter(|p| p != &root_path && p.starts_with(&root_path))
    .collect();

    let mut th = Throttle::new(Duration::from_millis(100));
    let found = scan::walk(&root_path, &skip, |n| {
        if th.ready(false) {
            emit(job(root, Phase::Scan, n as u64, n as u64));
        }
    });
    let n = found.len() as u64;
    emit(job(root, Phase::Scan, n, n));
    let diff = scan::diff(found, w.known()?);

    let total = (diff.new.len() + diff.changed.len()) as u64;
    let mut progress = Progress::new(ctx, root, total);
    for chunk in diff.new.chunks(BATCH) {
        let metas = read_metas(ctx, &root_path, chunk.iter());
        let new: Vec<(Found, Meta)> = chunk.iter().cloned().zip(metas).collect();
        let written = w.write(&new, &[])?;
        let mut cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
        for (id, parent, rel) in &written.folders {
            cat.index.add_folder(*id, *parent, &w.root_path, rel);
        }
        cat.index.append(written.rows);
        drop(cat);
        progress.step(chunk.len() as u64, chunk.len() as u64, 0);
    }
    let mut reload = false;
    for chunk in diff.changed.chunks(BATCH) {
        let metas = read_metas(ctx, &root_path, chunk.iter().map(|(_, f)| f));
        let changed: Vec<_> = chunk
            .iter()
            .cloned()
            .zip(metas)
            .map(|((id, f), m)| (id, f, m))
            .collect();
        w.write(&[], &changed)?;
        reload = true;
        progress.step(chunk.len() as u64, 0, chunk.len() as u64);
    }
    if !diff.removed.is_empty() {
        w.remove(&diff.removed)?;
        ctx.images.thumbs.remove(&diff.removed)?;
        reload = true;
        progress.step(0, 0, diff.removed.len() as u64);
    }
    if reload {
        reload_index(ctx)?;
    }
    progress.flush();

    let ids = w.photo_ids()?;
    thumbs_phase(ctx, root, &ids)?;
    let n = ids.len() as u64;
    emit(job(root, Phase::Done, n, n));
    Ok(())
}

fn read_metas<'a>(ctx: &Ctx, root: &Path, files: impl Iterator<Item = &'a Found>) -> Vec<Meta> {
    let files: Vec<&Found> = files.collect();
    ctx.pool.install(|| {
        files
            .par_iter()
            .map(|f| {
                let path = root.join(&f.rel_dir).join(&f.name);
                meta::read(&path, f.format).unwrap_or_else(|e| {
                    tracing::warn!("no metadata from {}: {e:#}", path.display());
                    Meta {
                        orientation: 1,
                        ..Default::default()
                    }
                })
            })
            .collect()
    })
}

/// Loads a fresh index without holding the catalog lock, then swaps it in,
/// keeping marks that changed meanwhile.
fn reload_index(ctx: &Ctx) -> Result<()> {
    let conn = nr_catalog::schema::open(&ctx.db)?;
    let mut fresh = PhotoIndex::load(&conn)?;
    let mut cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
    fresh.carry_marks(&cat.index);
    cat.index = fresh;
    Ok(())
}

fn thumbs_phase(ctx: &Ctx, root: u32, ids: &[u32]) -> Result<()> {
    let stored = ctx.images.thumbs.versions()?;
    let todo: Vec<_> = ids
        .iter()
        .filter_map(|&id| ctx.images.source(id).ok().flatten())
        .filter(|s| stored.get(&s.id) != Some(&s.ver))
        .collect();
    let total = todo.len() as u64;
    let done = AtomicU64::new(0);
    let th = Mutex::new(Throttle::new(Duration::from_millis(100)));
    (ctx.events)(job(root, Phase::Thumbs, 0, total));
    ctx.pool.install(|| {
        todo.par_iter().for_each(|src| {
            if !ctx.images.has_thumb(src).unwrap_or(false)
                && let Err(e) = ctx.images.thumb(src)
            {
                tracing::warn!("thumbnail for {} failed: {e:#}", src.id);
            }
            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            if th
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .ready(d == total)
            {
                (ctx.events)(job(root, Phase::Thumbs, d, total));
            }
        })
    });
    Ok(())
}

/// Metadata-phase progress, plus the "photos" events telling views to refetch,
/// sent at most once a second.
struct Progress<'a> {
    ctx: &'a Ctx,
    root: u32,
    total: u64,
    done: u64,
    added: u64,
    changed: u64,
    jobs: Throttle,
    photos: Throttle,
}

impl<'a> Progress<'a> {
    fn new(ctx: &'a Ctx, root: u32, total: u64) -> Progress<'a> {
        (ctx.events)(job(root, Phase::Metadata, 0, total));
        Progress {
            ctx,
            root,
            total,
            done: 0,
            added: 0,
            changed: 0,
            jobs: Throttle::new(Duration::from_millis(100)),
            photos: Throttle::new(Duration::from_secs(1)),
        }
    }

    fn step(&mut self, done: u64, added: u64, changed: u64) {
        self.done += done;
        self.added += added;
        self.changed += changed;
        if self.jobs.ready(false) {
            (self.ctx.events)(job(self.root, Phase::Metadata, self.done, self.total));
        }
        if self.photos.ready(false) {
            self.send_photos();
        }
    }

    fn send_photos(&mut self) {
        if self.added + self.changed > 0 {
            (self.ctx.events)(Event::Photos {
                added: self.added,
                changed: self.changed,
            });
            (self.added, self.changed) = (0, 0);
        }
    }

    fn flush(&mut self) {
        (self.ctx.events)(job(self.root, Phase::Metadata, self.done, self.total));
        self.send_photos();
    }
}
