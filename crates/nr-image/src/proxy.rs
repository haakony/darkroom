//! A memory-capped LRU of linear proxies (about 4 MP decodes) so renders during slider
//! drags never decode the file again; concurrent requests for one photo decode once.

use crate::Rgbf;
use crate::raw::Origin;
use anyhow::Result;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Long edge of a proxy decode.
pub const PROXY_EDGE: u32 = 2560;

pub struct Proxy {
    pub img: Rgbf,
    /// Upright full-resolution size of the source.
    pub full: (u32, u32),
    pub origin: Origin,
}

/// Identifies one decode of one file: path, orientation, size and modification time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub path: PathBuf,
    pub orientation: u16,
    pub len: u64,
    pub mtime: Option<SystemTime>,
}

impl Key {
    pub fn of(path: &std::path::Path, orientation: u16) -> Key {
        let meta = std::fs::metadata(path).ok();
        Key {
            path: path.to_owned(),
            orientation,
            len: meta.as_ref().map_or(0, |m| m.len()),
            mtime: meta.and_then(|m| m.modified().ok()),
        }
    }
}

type Slot = Arc<Mutex<Option<Arc<Proxy>>>>;

struct State {
    slots: HashMap<Key, (Slot, u64)>,
    tick: u64,
}

pub struct ProxyCache {
    cap: usize,
    state: Mutex<State>,
}

impl ProxyCache {
    pub fn new(cap_bytes: usize) -> ProxyCache {
        ProxyCache {
            cap: cap_bytes,
            state: Mutex::new(State {
                slots: HashMap::new(),
                tick: 0,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The cached proxy for `key`, or the result of `load` (cached when it succeeds).
    pub fn get(&self, key: &Key, load: impl FnOnce() -> Result<Proxy>) -> Result<Arc<Proxy>> {
        let slot = {
            let mut st = self.lock();
            st.tick += 1;
            let tick = st.tick;
            let e = st
                .slots
                .entry(key.clone())
                .or_insert_with(|| (Slot::default(), 0));
            e.1 = tick;
            e.0.clone()
        };
        let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = guard.as_ref() {
            return Ok(p.clone());
        }
        let p = match load() {
            Ok(p) => Arc::new(p),
            Err(e) => {
                drop(guard);
                self.lock().slots.remove(key);
                return Err(e);
            }
        };
        *guard = Some(p.clone());
        drop(guard);
        self.evict(key);
        Ok(p)
    }

    /// Drops least recently used proxies until the loaded ones fit the cap (never `keep`).
    fn evict(&self, keep: &Key) {
        let mut st = self.lock();
        let size = |s: &Slot| {
            s.try_lock()
                .ok()
                .and_then(|g| g.as_ref().map(|p| p.img.bytes()))
                .unwrap_or(0)
        };
        let mut used: usize = st.slots.values().map(|(s, _)| size(s)).sum();
        while used > self.cap {
            let victim = st
                .slots
                .iter()
                .filter(|(k, (s, _))| *k != keep && size(s) > 0)
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, (s, _))| (k.clone(), size(s)));
            let Some((k, n)) = victim else { break };
            st.slots.remove(&k);
            used -= n;
        }
    }

    pub fn used(&self) -> usize {
        let st = self.lock();
        st.slots
            .values()
            .filter_map(|(s, _)| {
                s.try_lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|p| p.img.bytes()))
            })
            .sum()
    }

    pub fn clear(&self) {
        self.lock().slots.clear();
    }
}

/// Decodes a proxy of `path` (sensor data for RAW through `dec`).
pub fn load(
    path: &std::path::Path,
    format: crate::Format,
    orientation: u16,
    dec: &dyn crate::raw::RawDecoder,
) -> Result<Proxy> {
    let l = crate::linear::load_linear(path, format, orientation, PROXY_EDGE, dec)?;
    Ok(Proxy {
        img: l.img,
        full: l.full,
        origin: l.origin,
    })
}
