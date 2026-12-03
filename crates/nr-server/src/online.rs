//! Notices root folders coming back (a network share remounted, a disk plugged in) and
//! rescans them; the rescan also wakes the faces pass for the photos it had to skip.

use crate::AppState;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(20);

/// Which roots are reachable now, by id.
pub fn snapshot(st: &AppState) -> HashMap<u32, bool> {
    let roots = nr_index::roots::all(&st.cat.lock().unwrap_or_else(|e| e.into_inner()));
    roots
        .unwrap_or_default()
        .into_iter()
        .map(|(id, path)| (id, path.is_dir()))
        .collect()
}

/// Compares with `seen`, queues a rescan of every root that came back and returns their ids.
pub fn check(st: &AppState, seen: &mut HashMap<u32, bool>) -> Vec<u32> {
    let now = snapshot(st);
    let back: Vec<u32> = now
        .iter()
        .filter(|&(id, &on)| on && seen.get(id) == Some(&false))
        .map(|(&id, _)| id)
        .collect();
    let changed = now.iter().any(|(id, on)| seen.get(id) != Some(on));
    for &id in &back {
        tracing::info!(root = id, "folder is back online; rescanning");
        st.indexer.queue(id);
    }
    if changed {
        let online: HashMap<String, bool> =
            now.iter().map(|(id, on)| (id.to_string(), *on)).collect();
        let _ = st
            .events
            .send(json!({"type": "roots", "online": online}).to_string());
    }
    *seen = now;
    back
}

/// Checks every root every 20 s on its own thread: a stalled network mount blocks only it.
pub fn start(st: &Arc<AppState>) {
    let st = st.clone();
    let run = move || {
        let mut seen = snapshot(&st);
        loop {
            std::thread::sleep(EVERY);
            check(&st, &mut seen);
        }
    };
    if let Err(e) = std::thread::Builder::new()
        .name("nr-online".into())
        .spawn(run)
    {
        tracing::error!("cannot start the root monitor: {e}");
    }
}
