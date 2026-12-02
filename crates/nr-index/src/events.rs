//! Messages the core pushes to open UIs over `WS /api/events`.

use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Scan,
    Metadata,
    Thumbs,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    /// Progress of indexing one root.
    Job {
        root: u32,
        phase: Phase,
        done: u64,
        total: u64,
    },
    /// The catalog changed; open views should refetch.
    Photos { added: u64, changed: u64 },
    /// A thumbnail now exists or changed.
    Thumb { id: u32, ver: u32 },
    /// Sidecar writes that failed in one batch, with the last reason.
    Xmp { failed: u64, reason: String },
}

impl Event {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

pub type EventSink = Arc<dyn Fn(Event) + Send + Sync>;

/// Lets a progress event through at most every `every`, plus any marked `force`.
pub struct Throttle {
    every: Duration,
    last: Option<Instant>,
}

impl Throttle {
    pub fn new(every: Duration) -> Throttle {
        Throttle { every, last: None }
    }

    pub fn ready(&mut self, force: bool) -> bool {
        let now = Instant::now();
        if force || self.last.is_none_or(|t| now - t >= self.every) {
            self.last = Some(now);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_serialize_to_the_contract_shapes() {
        let job = Event::Job {
            root: 2,
            phase: Phase::Metadata,
            done: 5,
            total: 9,
        };
        assert_eq!(
            job.to_json(),
            r#"{"type":"job","root":2,"phase":"metadata","done":5,"total":9}"#
        );
        let photos = Event::Photos {
            added: 3,
            changed: 1,
        };
        assert_eq!(
            photos.to_json(),
            r#"{"type":"photos","added":3,"changed":1}"#
        );
        let thumb = Event::Thumb { id: 7, ver: 2 };
        assert_eq!(thumb.to_json(), r#"{"type":"thumb","id":7,"ver":2}"#);
        let xmp = Event::Xmp {
            failed: 2,
            reason: "read-only".into(),
        };
        assert_eq!(
            xmp.to_json(),
            r#"{"type":"xmp","failed":2,"reason":"read-only"}"#
        );
    }

    #[test]
    fn throttle_passes_first_and_forced() {
        let mut t = Throttle::new(Duration::from_secs(60));
        assert!(t.ready(false));
        assert!(!t.ready(false));
        assert!(t.ready(true));
    }
}
