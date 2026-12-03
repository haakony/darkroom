//! The background indexer: one thread working through a queue of roots, each run
//! going scan, metadata, thumbs, done, with a worker pool for the heavy parts.

use crate::events::{Event, EventSink, Phase, Throttle};
use crate::images::Images;
use crate::meta::{self, Meta};
use crate::scan::{Found, Scope};
use crate::watch::Watcher;
use crate::xmpq::XmpQueue;
use anyhow::Result;
use nr_catalog::Catalog;
use nr_catalog::index::PhotoIndex;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Roots waiting for a pass, with the part of each to cover.
#[derive(Clone)]
pub struct Queue {
    tx: Sender<u32>,
    pending: Arc<Mutex<HashMap<u32, Scope>>>,
}

impl Queue {
    pub fn queue_scope(&self, root: u32, scope: Scope) {
        let mut p = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        match p.get_mut(&root) {
            Some(s) => s.add(scope),
            None => {
                p.insert(root, scope);
                let _ = self.tx.send(root);
            }
        }
    }
}

pub struct Indexer {
    queue: Queue,
    watcher: Option<Arc<Watcher>>,
    waiters: Waiters,
    busy: Arc<std::sync::atomic::AtomicBool>,
}

/// Called after each indexing pass, thumbnails included (the faces pass waits on it).
pub type AfterPass = Arc<dyn Fn() + Send + Sync>;

/// Per root, who wants to hear when its photos are in the catalog (thumbnails may follow).
pub(crate) type Waiters = Arc<Mutex<HashMap<u32, Vec<Sender<()>>>>>;

#[derive(Default)]
pub struct Options {
    pub threads: usize,
    /// Where sidecars whose catalog side changed on read are queued for writing.
    pub xmp: Option<XmpQueue>,
    /// Watch roots for changes after their first full pass.
    pub watch: bool,
    pub after_pass: Option<AfterPass>,
}

pub(crate) struct Ctx {
    pub db: PathBuf,
    pub cat: Arc<Mutex<Catalog>>,
    pub images: Arc<Images>,
    pub events: EventSink,
    pub pool: rayon::ThreadPool,
    pub xmp: Option<XmpQueue>,
    pub watcher: Option<Arc<Watcher>>,
    pub waiters: Waiters,
}

impl Ctx {
    /// Wakes everyone waiting for `root`'s photos to be in the catalog.
    pub fn indexed(&self, root: u32) {
        let mut w = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        for tx in w.remove(&root).unwrap_or_default() {
            let _ = tx.send(());
        }
    }
}

/// Photos read and written per catalog transaction.
pub(crate) const BATCH: usize = 256;

impl Indexer {
    pub fn start(
        cat_dir: &Path,
        cat: Arc<Mutex<Catalog>>,
        images: Arc<Images>,
        events: EventSink,
        threads: usize,
    ) -> Result<Indexer> {
        let opts = Options {
            threads,
            ..Default::default()
        };
        Indexer::start_with(cat_dir, cat, images, events, opts)
    }

    pub fn start_with(
        cat_dir: &Path,
        cat: Arc<Mutex<Catalog>>,
        images: Arc<Images>,
        events: EventSink,
        opts: Options,
    ) -> Result<Indexer> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(opts.threads.max(1))
            .thread_name(|i| format!("nr-index-{i}"))
            .start_handler(|_| lower_priority())
            .build()?;
        let (tx, rx) = channel::<u32>();
        let queue = Queue {
            tx,
            pending: Arc::new(Mutex::new(HashMap::new())),
        };
        let watcher = match opts.watch {
            true => Watcher::start(queue.clone())
                .inspect_err(|e| tracing::warn!("folder watching is off: {e:#}"))
                .ok()
                .map(Arc::new),
            false => None,
        };
        let waiters = Waiters::default();
        let ctx = Ctx {
            waiters: waiters.clone(),
            db: cat_dir.join("catalog.db"),
            cat,
            images,
            events,
            pool,
            xmp: opts.xmp,
            watcher: watcher.clone(),
        };
        let pending = queue.pending.clone();
        let busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (flag, after) = (busy.clone(), opts.after_pass);
        std::thread::Builder::new()
            .name("nr-indexer".into())
            .spawn(move || {
                for root in rx {
                    let scope = pending
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&root);
                    let Some(scope) = scope else { continue };
                    flag.store(true, Ordering::Relaxed);
                    let t = std::time::Instant::now();
                    if let Err(e) = crate::pass::index_pass(&ctx, root, &scope) {
                        tracing::error!("indexing root {root} failed: {e:#}");
                        if scope == Scope::Full {
                            (ctx.events)(job(root, Phase::Done, 0, 0));
                        }
                    }
                    ctx.indexed(root);
                    tracing::info!(root, secs = t.elapsed().as_secs_f64(), "root indexed");
                    let idle = pending.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
                    flag.store(!idle, Ordering::Relaxed);
                    if let Some(f) = &after {
                        f();
                    }
                }
            })?;
        Ok(Indexer {
            queue,
            watcher,
            waiters,
            busy,
        })
    }

    /// True while a pass runs or roots wait for one; background work defers to it.
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    /// The flag behind `busy`, for threads that do not hold the indexer.
    pub fn busy_flag(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.busy.clone()
    }

    /// Queues a full (re)scan of `root`.
    pub fn queue(&self, root: u32) {
        self.queue.queue_scope(root, Scope::Full);
    }

    /// Queues a full scan of `root`; the receiver hears once its photos are in the
    /// catalog (before thumbnails), or the pass failed.
    pub fn queue_wait(&self, root: u32) -> std::sync::mpsc::Receiver<()> {
        let (tx, rx) = channel();
        let mut w = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        w.entry(root).or_default().push(tx);
        drop(w);
        self.queue(root);
        rx
    }

    /// Queues a rescan of some folders of `root`: relative path and whether recursive.
    pub fn queue_dirs(&self, root: u32, dirs: BTreeMap<String, bool>) {
        self.queue.queue_scope(root, Scope::Dirs(dirs));
    }

    /// Stops watching a root (it was relinked or forgotten); its next full pass re-adds it.
    pub fn unwatch(&self, root: u32) {
        if let Some(w) = &self.watcher {
            w.unwatch(root);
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

/// As `lower_priority`, at the lowest level, for work that may wait for anything else.
#[cfg(target_os = "linux")]
pub fn lowest_priority() {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 19);
    }
}

#[cfg(not(target_os = "linux"))]
pub fn lowest_priority() {}

pub(crate) fn job(root: u32, phase: Phase, done: u64, total: u64) -> Event {
    Event::Job {
        root,
        phase,
        done,
        total,
    }
}

pub(crate) fn read_metas<'a>(
    ctx: &Ctx,
    root: &Path,
    files: impl Iterator<Item = &'a Found>,
) -> Vec<Meta> {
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
/// keeping marks and locations that changed meanwhile.
pub(crate) fn reload_index(ctx: &Ctx) -> Result<()> {
    let seen = ctx
        .cat
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .index
        .geo
        .edits();
    let conn = nr_catalog::schema::open(&ctx.db)?;
    let fresh = PhotoIndex::load(&conn)?;
    let mut cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
    cat.swap_index(fresh, seen)
}

pub(crate) fn thumbs_phase(ctx: &Ctx, root: u32, ids: &[u32], quiet: bool) -> Result<()> {
    let stored = ctx.images.thumbs.versions()?;
    let todo: Vec<_> = ids
        .iter()
        .filter_map(|&id| ctx.images.source(id).ok().flatten())
        .filter(|s| stored.get(&s.id) != Some(&s.ver))
        .collect();
    let total = todo.len() as u64;
    let done = AtomicU64::new(0);
    let th = Mutex::new(Throttle::new(Duration::from_millis(100)));
    if !quiet {
        (ctx.events)(job(root, Phase::Thumbs, 0, total));
    }
    ctx.pool.install(|| {
        todo.par_iter().for_each(|src| {
            if !ctx.images.has_thumb(src).unwrap_or(false)
                && let Err(e) = ctx.images.thumb(src)
            {
                tracing::warn!("thumbnail for {} failed: {e:#}", src.id);
            }
            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            if !quiet
                && th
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
/// sent at most once a second. Folder passes from the watcher send no job events.
pub(crate) struct Progress<'a> {
    ctx: &'a Ctx,
    root: u32,
    total: u64,
    done: u64,
    added: u64,
    changed: u64,
    quiet: bool,
    jobs: Throttle,
    photos: Throttle,
}

impl<'a> Progress<'a> {
    pub fn new(ctx: &'a Ctx, root: u32, total: u64, quiet: bool) -> Progress<'a> {
        if !quiet {
            (ctx.events)(job(root, Phase::Metadata, 0, total));
        }
        Progress {
            ctx,
            root,
            total,
            done: 0,
            added: 0,
            changed: 0,
            quiet,
            jobs: Throttle::new(Duration::from_millis(100)),
            photos: Throttle::new(Duration::from_secs(1)),
        }
    }

    pub fn step(&mut self, done: u64, added: u64, changed: u64) {
        self.done += done;
        self.added += added;
        self.changed += changed;
        if !self.quiet && self.jobs.ready(false) {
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

    pub fn flush(&mut self) {
        if !self.quiet {
            (self.ctx.events)(job(self.root, Phase::Metadata, self.done, self.total));
        }
        self.send_photos();
    }
}
