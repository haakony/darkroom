use super::*;
use crate::fixtures::*;
use nr_catalog::Catalog;
use nr_catalog::view::{Filter, ViewSpec};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Rig {
    _dir: tempfile::TempDir,
    photos: std::path::PathBuf,
    cat: Arc<Mutex<Catalog>>,
    images: Arc<Images>,
    indexer: Indexer,
    rx: Receiver<Event>,
}

fn rig() -> Rig {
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
    let indexer = Indexer::start(&cat_dir, cat.clone(), images.clone(), sink, 2).unwrap();
    Rig {
        _dir: dir,
        photos,
        cat,
        images,
        indexer,
        rx,
    }
}

/// Events until the root reports phase "done".
fn until_done(rx: &Receiver<Event>) -> Vec<Event> {
    let mut out = Vec::new();
    loop {
        let e = rx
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

fn put(dir: &Path, rel: &str, data: &[u8]) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn view_ids(cat: &Mutex<Catalog>, text: Option<&str>) -> Vec<u32> {
    let spec = ViewSpec {
        filter: Filter {
            text: text.map(Into::into),
            ..Default::default()
        },
        ..Default::default()
    };
    cat.lock().unwrap().view(&spec).ids
}

#[test]
fn indexes_a_root_then_picks_up_changes() {
    let r = rig();
    put(
        &r.photos,
        "2024/trip/a.jpg",
        &with_exif(&jpeg(&marked(60, 30)), &camera_fields(6)),
    );
    put(&r.photos, "2024/b.png", &png(&marked(30, 30)));
    put(&r.photos, "c.jpg", &jpeg(&marked(40, 20)));
    put(&r.photos, "bad.jpg", b"\xFF\xD8 not a jpeg");
    let root_path = roots::canonical(r.photos.to_str().unwrap()).unwrap();
    let (root, new) = roots::add(&mut r.cat.lock().unwrap(), &root_path).unwrap();
    assert!(new);
    let inner = roots::canonical(r.photos.join("2024").to_str().unwrap()).unwrap();
    assert_eq!(
        roots::add(&mut r.cat.lock().unwrap(), &inner).unwrap(),
        (root, false)
    );

    r.indexer.queue(root);
    let events = until_done(&r.rx);
    let phases: Vec<Phase> = events
        .iter()
        .filter_map(|e| match e {
            Event::Job { phase, .. } => Some(*phase),
            _ => None,
        })
        .collect();
    let mut order = phases.clone();
    order.dedup();
    assert_eq!(
        order,
        [Phase::Scan, Phase::Metadata, Phase::Thumbs, Phase::Done]
    );
    assert_eq!(photo_counts(&events).0, 4);
    let thumbs = events
        .iter()
        .filter(|e| matches!(e, Event::Thumb { .. }))
        .count();
    assert_eq!(thumbs, 3, "the undecodable file gets no thumb event");
    assert!(events.contains(&Event::Job {
        root,
        phase: Phase::Done,
        done: 4,
        total: 4
    }));

    let all = view_ids(&r.cat, None);
    assert_eq!(all.len(), 4);
    assert_eq!(view_ids(&r.cat, Some("ILCE")).len(), 1);
    assert_eq!(view_ids(&r.cat, Some("2024/TRIP")).len(), 1);
    assert_eq!(view_ids(&r.cat, Some(".png")).len(), 1);
    let listed = roots::list(&r.cat.lock().unwrap()).unwrap();
    assert_eq!(listed[0].photos, 4);
    assert_eq!(view_ids(&r.cat, Some("new south wales")).len(), 1);

    let a_id = view_ids(&r.cat, Some("a.jpg"))[0];
    let info = r.cat.lock().unwrap().photo(a_id).unwrap().unwrap();
    assert_eq!(
        (info.width, info.height, info.iso),
        (Some(30), Some(60), Some(400))
    );
    assert_eq!(info.place.map(|p| p.cc).as_deref(), Some("AU"));
    let src = r.images.source(a_id).unwrap().unwrap();
    let thumb = r.images.thumb(&src).unwrap().unwrap();
    let img = image::load_from_memory(&thumb).unwrap();
    assert_eq!((img.width(), img.height()), (30, 60));
    let bad = r
        .images
        .source(view_ids(&r.cat, Some("bad"))[0])
        .unwrap()
        .unwrap();
    assert_eq!(r.images.thumb(&bad).unwrap(), None);
    let preview = r.images.tier(&src, PREVIEW_EDGE, 85).unwrap().unwrap();
    assert_eq!(
        r.images.tier(&src, PREVIEW_EDGE, 85).unwrap(),
        Some(preview)
    );

    // Re-scan: one file rewritten bigger, one deleted, one added.
    let rated = nr_catalog::MarkChange {
        rating: Some(4),
        ..Default::default()
    };
    r.cat.lock().unwrap().set_marks(&[a_id], &rated).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    put(&r.photos, "c.jpg", &jpeg(&marked(80, 40)));
    fs::remove_file(r.photos.join("2024/b.png")).unwrap();
    put(&r.photos, "2025/d.jpg", &jpeg(&marked(20, 20)));
    r.indexer.queue(root);
    let events = until_done(&r.rx);
    let (added, changed) = photo_counts(&events);
    assert_eq!(added, 1);
    assert!(changed >= 2);
    assert_eq!(
        view_ids(&r.cat, None).len(),
        5,
        "the deleted file stays, missing"
    );
    let b_id = view_ids(&r.cat, Some("b.png"))[0];
    assert!(r.cat.lock().unwrap().photo(b_id).unwrap().unwrap().missing);
    let c_id = view_ids(&r.cat, Some("c.jpg"))[0];
    let c = r.images.source(c_id).unwrap().unwrap();
    assert_eq!(c.ver, 1);
    assert!(events.contains(&Event::Thumb { id: c_id, ver: 1 }));
    let img = image::load_from_memory(&r.images.thumb(&c).unwrap().unwrap()).unwrap();
    assert_eq!(img.width(), 80);
    let cat = r.cat.lock().unwrap();
    assert_eq!(cat.photo(a_id).unwrap().unwrap().rating, 4);
    let row = cat.index.row_of[&a_id] as usize;
    assert_eq!(
        cat.index.marks[row].rating(),
        4,
        "the reloaded index keeps marks"
    );
}

/// Total added and changed counts over the "photos" events.
fn photo_counts(events: &[Event]) -> (u64, u64) {
    events.iter().fold((0, 0), |(a, c), e| match e {
        Event::Photos { added, changed } => (a + added, c + changed),
        _ => (a, c),
    })
}
