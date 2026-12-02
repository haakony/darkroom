//! Watches root folders with `notify` and queues debounced rescans of just the
//! folders that changed, sidecars included.

use crate::Format;
use crate::indexer::Queue;
use crate::scan::{Scope, rel_string};
use anyhow::Result;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Quiet time before a burst of changes is rescanned, and the longest wait in a busy folder.
pub const DEBOUNCE: Duration = Duration::from_millis(1000);
const MAX_WAIT: Duration = Duration::from_secs(5);

type Roots = Arc<Mutex<HashMap<u32, PathBuf>>>;

pub struct Watcher {
    inner: Mutex<RecommendedWatcher>,
    roots: Roots,
}

impl Watcher {
    pub fn start(queue: Queue) -> Result<Watcher> {
        let (tx, rx) = channel::<notify::Result<notify::Event>>();
        let inner = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })?;
        let roots: Roots = Arc::default();
        let r = roots.clone();
        std::thread::Builder::new()
            .name("nr-watch".into())
            .spawn(move || {
                let mut acc: HashMap<u32, Scope> = HashMap::new();
                let (mut first, mut last) = (Instant::now(), Instant::now());
                loop {
                    let got = if acc.is_empty() {
                        rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    } else {
                        let due = (last + DEBOUNCE).min(first + MAX_WAIT);
                        rx.recv_timeout(due.saturating_duration_since(Instant::now()))
                    };
                    match got {
                        Ok(Ok(ev)) => {
                            let roots = r.lock().unwrap_or_else(|e| e.into_inner()).clone();
                            for (root, scope) in classify(&ev, &roots) {
                                if acc.is_empty() {
                                    first = Instant::now();
                                }
                                last = Instant::now();
                                acc.entry(root)
                                    .or_insert(Scope::Dirs(BTreeMap::new()))
                                    .add(scope);
                            }
                        }
                        Ok(Err(e)) => tracing::warn!("folder watch: {e}"),
                        Err(RecvTimeoutError::Timeout) => {
                            for (root, scope) in acc.drain() {
                                queue.queue_scope(root, scope);
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })?;
        Ok(Watcher {
            inner: Mutex::new(inner),
            roots,
        })
    }

    /// Watches `path` recursively for `root`, replacing the root's earlier path.
    pub fn watch(&self, root: u32, path: &Path) {
        let mut roots = self.roots.lock().unwrap_or_else(|e| e.into_inner());
        if roots.get(&root).is_some_and(|p| p == path) {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = roots.remove(&root) {
            let _ = inner.unwatch(&old);
        }
        match inner.watch(path, RecursiveMode::Recursive) {
            Ok(()) => {
                roots.insert(root, path.to_owned());
            }
            Err(e) => tracing::warn!("cannot watch {}: {e}", path.display()),
        }
    }

    pub fn unwatch(&self, root: u32) {
        let mut roots = self.roots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = roots.remove(&root) {
            let _ = self
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unwatch(&old);
        }
    }
}

fn is_relevant_file(p: &Path) -> bool {
    Format::from_path(p).is_some() || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xmp"))
}

/// The root and folder scope each path of an event touches. A changed photo or sidecar
/// rescans its folder; a folder, or a path gone without a photo extension, rescans its subtree.
pub fn classify(ev: &notify::Event, roots: &HashMap<u32, PathBuf>) -> Vec<(u32, Scope)> {
    let root_of = |p: &Path| {
        roots
            .iter()
            .filter(|(_, r)| p.starts_with(r))
            .max_by_key(|(_, r)| r.as_os_str().len())
            .map(|(&id, r)| (id, r.clone()))
    };
    if ev.need_rescan() {
        let mut ids: Vec<u32> = ev
            .paths
            .iter()
            .filter_map(|p| root_of(p))
            .map(|r| r.0)
            .collect();
        if ids.is_empty() {
            ids = roots.keys().copied().collect();
        }
        return ids.into_iter().map(|id| (id, Scope::Full)).collect();
    }
    if matches!(ev.kind, EventKind::Access(_) | EventKind::Other) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in &ev.paths {
        let Some((id, root)) = root_of(p) else {
            continue;
        };
        let Ok(rel) = p.strip_prefix(&root) else {
            continue;
        };
        if rel
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        {
            continue;
        }
        let (dir, recursive) = if p.is_dir() {
            (rel_string(rel), true)
        } else if is_relevant_file(p) {
            (rel.parent().map(rel_string).unwrap_or_default(), false)
        } else if p.exists() {
            continue;
        } else {
            (rel_string(rel), true)
        };
        out.push((id, Scope::Dirs(BTreeMap::from([(dir, recursive)]))));
    }
    out
}
