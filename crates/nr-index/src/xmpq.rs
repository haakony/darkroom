//! The sidecar write queue: ids whose marks or keywords changed are flagged dirty in
//! the catalog at once, then written after a quiet period, merged with on-disk edits.

use crate::events::{Event, EventSink};
use crate::sidecar::DirList;
use crate::xmpdb::{Keywords, STATE_FAILED};
use anyhow::Result;
use nr_catalog::Catalog;
use rusqlite::{Connection, params};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct XmpQueue {
    sh: Arc<Shared>,
}

struct Shared {
    st: Mutex<St>,
    cv: Condvar,
    writes: AtomicU64,
    debounce: Duration,
    /// The catalog's "write sidecars automatically" setting; off drops new pushes.
    on: AtomicBool,
}

#[derive(Default)]
struct St {
    incoming: Vec<u32>,
    pending: BTreeSet<u32>,
    first: Option<Instant>,
    last: Option<Instant>,
    busy: bool,
    urgent: bool,
}

/// Whether `NR_XMP_WRITE` leaves auto-write on (the default).
pub fn enabled() -> bool {
    parse_switch(std::env::var("NR_XMP_WRITE").ok().as_deref())
}

/// An on/off environment switch: on unless set to "0".
pub fn parse_switch(v: Option<&str>) -> bool {
    v.is_none_or(|v| v.trim() != "0")
}

impl XmpQueue {
    pub fn start(
        cat_dir: &Path,
        cat: Arc<Mutex<Catalog>>,
        events: EventSink,
        debounce: Duration,
    ) -> Result<XmpQueue> {
        let conn = nr_catalog::schema::open(&cat_dir.join("catalog.db"))?;
        let sh = Arc::new(Shared {
            st: Mutex::new(St::default()),
            cv: Condvar::new(),
            writes: AtomicU64::new(0),
            debounce,
            on: AtomicBool::new(true),
        });
        let dirty: Vec<u32> = conn
            .prepare("SELECT id FROM photos WHERE xmp_dirty = 1")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let q = XmpQueue { sh };
        q.push(&dirty);
        let sh = q.sh.clone();
        std::thread::Builder::new()
            .name("nr-xmp-write".into())
            .spawn(move || run(&sh, &conn, &cat, &events))?;
        Ok(q)
    }

    pub fn push(&self, ids: &[u32]) {
        if ids.is_empty() || !self.is_on() {
            return;
        }
        let mut st = self.lock();
        st.incoming.extend_from_slice(ids);
        let now = Instant::now();
        st.first.get_or_insert(now);
        st.last = Some(now);
        self.sh.cv.notify_all();
    }

    /// Turns auto-write on or off at runtime; while off, changes are not queued.
    pub fn set_on(&self, on: bool) {
        self.sh.on.store(on, Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.sh.on.load(Ordering::Relaxed)
    }

    /// A catalog hook that queues the changed photos.
    pub fn hook(&self) -> nr_catalog::org::PhotosHook {
        let q = self.clone();
        Box::new(move |ids| q.push(ids))
    }

    /// Writes everything queued now, without waiting out the debounce. False on timeout.
    pub fn flush(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut st = self.lock();
        st.urgent = true;
        self.sh.cv.notify_all();
        while !(st.incoming.is_empty() && st.pending.is_empty() && !st.busy) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            st = self
                .sh
                .cv
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        true
    }

    /// Sidecar files written so far.
    pub fn writes(&self) -> u64 {
        self.sh.writes.load(Ordering::Relaxed)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, St> {
        self.sh.st.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn run(sh: &Shared, conn: &Connection, cat: &Mutex<Catalog>, events: &EventSink) {
    let lock = || sh.st.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let mut st = lock();
        loop {
            if !st.incoming.is_empty() {
                let ids = std::mem::take(&mut st.incoming);
                st.busy = true;
                drop(st);
                if let Err(e) = mark_dirty(conn, &ids) {
                    tracing::warn!("could not flag sidecars dirty: {e:#}");
                }
                st = lock();
                st.busy = false;
                st.pending.extend(ids);
                continue;
            }
            if st.pending.is_empty() {
                st.urgent = false;
                sh.cv.notify_all();
                st = sh.cv.wait(st).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let now = Instant::now();
            let quiet = st.last.map_or(now, |t| t + sh.debounce);
            let cap = st.first.map_or(now, |t| t + sh.debounce * 5);
            let due = quiet.min(cap);
            if st.urgent || now >= due {
                break;
            }
            st = sh
                .cv
                .wait_timeout(st, due - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        let batch = std::mem::take(&mut st.pending);
        (st.first, st.busy) = (None, true);
        drop(st);
        let n = flush_batch(sh, conn, cat, events, &batch);
        if let Err(e) = n {
            tracing::error!("sidecar writes failed: {e:#}");
        }
        let mut st = lock();
        st.busy = false;
        sh.cv.notify_all();
    }
}

fn mark_dirty(conn: &Connection, ids: &[u32]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for id in ids {
        // Sidecars hold the master's marks; a virtual copy's own marks stay in the catalog.
        tx.prepare_cached(
            "UPDATE photos SET xmp_dirty = 1 WHERE id = ?1 AND synthetic = 0 AND master_id IS NULL",
        )?
        .execute([id])?;
    }
    tx.commit()?;
    Ok(())
}

fn flush_batch(
    sh: &Shared,
    conn: &Connection,
    cat: &Mutex<Catalog>,
    events: &EventSink,
    ids: &BTreeSet<u32>,
) -> Result<()> {
    let mut kw = Keywords::load(conn)?;
    let mut dirs: HashMap<PathBuf, DirList> = HashMap::new();
    let (mut failed, mut reason, mut changed) = (0u64, String::new(), 0u64);
    for &id in ids {
        match crate::xmpwrite::write_one(&sh.writes, conn, cat, &mut kw, &mut dirs, id) {
            Ok(c) => changed += c as u64,
            Err(e) => {
                failed += 1;
                reason = format!("{e:#}");
                tracing::warn!("sidecar for photo {id}: {reason}");
                conn.execute(
                    "UPDATE photos SET xmp_state = ?2 WHERE id = ?1",
                    params![id, STATE_FAILED],
                )?;
            }
        }
    }
    if failed > 0 {
        (events)(Event::Xmp { failed, reason });
    }
    if changed > 0 {
        (events)(Event::Photos { added: 0, changed });
    }
    Ok(())
}
