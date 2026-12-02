//! A catalog, indexer and photo folder in a temp dir, for the files tests.

use crate::fixtures::*;
use crate::{Event, EventSink, Images, Indexer, Options, Phase, XmpQueue, roots};
use nr_catalog::Catalog;
use nr_catalog::view::{Filter, ViewSpec};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Rig {
    pub dir: tempfile::TempDir,
    pub photos: PathBuf,
    pub cat_dir: PathBuf,
    pub cat: Arc<Mutex<Catalog>>,
    pub images: Arc<Images>,
    pub indexer: Indexer,
    pub rx: Receiver<Event>,
    pub sink: EventSink,
    pub xmp: Option<XmpQueue>,
    pub root: u32,
}

/// A rig over `<tmp>/photos`; `xmp` is the write debounce when auto-write is on.
pub fn rig(watch: bool, xmp: Option<Duration>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("photos");
    let cat_dir = dir.path().join("catalog");
    fs::create_dir_all(&photos).unwrap();
    let cat = Arc::new(Mutex::new(Catalog::open(&cat_dir).unwrap()));
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let sink: EventSink = Arc::new(move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    let images = Arc::new(Images::open(&cat_dir, cat.clone(), sink.clone(), 1 << 30).unwrap());
    let xmp = xmp.map(|d| XmpQueue::start(&cat_dir, cat.clone(), sink.clone(), d).unwrap());
    if let Some(q) = &xmp {
        cat.lock().unwrap().photos_changed.push(q.hook());
    }
    let opts = Options {
        threads: 2,
        xmp: xmp.clone(),
        watch,
    };
    let indexer =
        Indexer::start_with(&cat_dir, cat.clone(), images.clone(), sink.clone(), opts).unwrap();
    let root_path = roots::canonical(photos.to_str().unwrap()).unwrap();
    let (root, _) = roots::add(&mut cat.lock().unwrap(), &root_path).unwrap();
    Rig {
        photos: root_path,
        dir,
        cat_dir,
        cat,
        images,
        indexer,
        rx,
        sink,
        xmp,
        root,
    }
}

impl Rig {
    /// Runs a full pass and waits for it.
    pub fn index(&self) -> Vec<Event> {
        self.indexer.queue(self.root);
        let mut out = Vec::new();
        loop {
            let e = self
                .rx
                .recv_timeout(Duration::from_secs(30))
                .expect("indexer stalled");
            let done = matches!(
                e,
                Event::Job {
                    phase: Phase::Done,
                    ..
                }
            );
            out.push(e);
            if done {
                return out;
            }
        }
    }

    pub fn put(&self, rel: &str, data: &[u8]) -> PathBuf {
        let p = self.photos.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }

    /// The ids of photos whose name contains `text`, plus a missing filter.
    pub fn ids(&self, text: &str, missing: Option<bool>) -> Vec<u32> {
        let spec = ViewSpec {
            filter: Filter {
                text: (!text.is_empty()).then(|| text.into()),
                missing,
                ..Default::default()
            },
            ..Default::default()
        };
        self.cat.lock().unwrap().view(&spec).ids
    }

    pub fn id(&self, name: &str) -> u32 {
        let ids = self.ids(name, None);
        assert_eq!(ids.len(), 1, "{name}: {ids:?}");
        ids[0]
    }

    pub fn info(&self, id: u32) -> nr_catalog::PhotoInfo {
        self.cat.lock().unwrap().photo(id).unwrap().unwrap()
    }

    /// Keyword paths of a photo, read from the tables, '|'-joined and sorted.
    pub fn keywords(&self, id: u32) -> Vec<String> {
        let cat = self.cat.lock().unwrap();
        let mut stmt = cat
            .conn
            .prepare(
                "WITH RECURSIVE up(start, id, parent, path) AS (
                     SELECT k.id, k.id, k.parent_id, k.name FROM keywords k
                     UNION ALL
                     SELECT up.start, p.id, p.parent_id, p.name || '|' || up.path
                     FROM up JOIN keywords p ON p.id = up.parent)
                 SELECT up.path FROM up JOIN photo_keywords pk ON pk.keyword_id = up.start
                 WHERE pk.photo_id = ?1 AND up.parent IS NULL ORDER BY up.path",
            )
            .unwrap();
        stmt.query_map([id], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Tags a photo with a keyword path directly in the tables, as the org side would.
    pub fn tag(&self, id: u32, path: &str) {
        let cat = self.cat.lock().unwrap();
        let mut parent: Option<i64> = None;
        for name in path.split('|') {
            cat.conn
                .execute(
                    "INSERT OR IGNORE INTO keywords (parent_id, name) VALUES (?1, ?2)",
                    rusqlite::params![parent, name],
                )
                .unwrap();
            parent = Some(
                cat.conn
                    .query_row(
                        "SELECT id FROM keywords WHERE COALESCE(parent_id, 0) = ?1 AND name = ?2",
                        rusqlite::params![parent.unwrap_or(0), name],
                        |r| r.get(0),
                    )
                    .unwrap(),
            );
        }
        cat.conn
            .execute(
                "INSERT OR IGNORE INTO photo_keywords VALUES (?1, ?2)",
                rusqlite::params![id, parent],
            )
            .unwrap();
        cat.on_photos_changed(&[id]);
    }
}

/// Polls `f` until it holds or `secs` pass.
pub fn wait_until(secs: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    f()
}

/// A JPEG with a capture time, so a moved copy is recognised.
pub fn dated_jpeg(w: u32) -> Vec<u8> {
    with_exif(&jpeg(&marked(w, 20)), &camera_fields(1))
}

/// A fake TIFF-structured RAW holding a preview.
pub fn raw() -> Vec<u8> {
    tiff(&camera_fields(1), Some(&jpeg(&marked(30, 20))))
}

/// Sets a file's mtime `secs` from now, so a rewrite is seen as newer.
pub fn touch(p: &Path, secs: i64) {
    let t = std::time::SystemTime::now()
        .checked_add(Duration::from_secs(secs.max(0) as u64))
        .unwrap();
    fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// Files in `dir` whose name ends with `suffix`, sorted.
pub fn files(dir: &Path, suffix: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(suffix))
        .collect();
    v.sort();
    v
}
