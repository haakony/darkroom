use crate::fixtures::*;
use crate::tests_rig::*;
use crate::{Event, XmpQueue, xmpq};
use nr_catalog::MarkChange;
use std::fs;
use std::time::Duration;

fn rate(r: &Rig, id: u32, rating: u8) {
    let c = MarkChange {
        rating: Some(rating),
        ..Default::default()
    };
    r.cat.lock().unwrap().set_marks(&[id], &c).unwrap();
}

fn label(r: &Rig, id: u32, label: u8) {
    let c = MarkChange {
        label: Some(label),
        ..Default::default()
    };
    r.cat.lock().unwrap().set_marks(&[id], &c).unwrap();
}

#[test]
fn switch_parses() {
    assert!(xmpq::parse_switch(None));
    assert!(xmpq::parse_switch(Some("1")));
    assert!(!xmpq::parse_switch(Some(" 0 ")));
}

#[test]
fn switched_off_queue_writes_nothing() {
    let r = rig(false, Some(Duration::from_millis(50)));
    let q = r.xmp.clone().unwrap();
    r.put("a.jpg", &jpeg(&marked(20, 20)));
    r.index();
    let a = r.id("a.jpg");
    q.set_on(false);
    rate(&r, a, 3);
    assert!(q.flush(Duration::from_secs(5)));
    assert!(files(&r.photos, ".xmp").is_empty(), "off: no sidecar");
    q.set_on(true);
    rate(&r, a, 4);
    assert!(q.flush(Duration::from_secs(5)));
    assert!(r.photos.join("a.jpg.xmp").exists(), "back on: written");
}

#[test]
fn writes_are_debounced_atomic_and_per_file() {
    let r = rig(false, Some(Duration::from_millis(400)));
    let q = r.xmp.clone().unwrap();
    r.put("a.jpg", &jpeg(&marked(20, 20)));
    r.put("IMG_2.ARW", &raw());
    r.put("IMG_2.JPG", &jpeg(&marked(30, 20)));
    r.index();
    assert!(
        files(&r.photos, ".xmp").is_empty(),
        "indexing writes nothing"
    );
    let (a, arw, jpg) = (r.id("a.jpg"), r.id("IMG_2.ARW"), r.id("IMG_2.JPG"));

    rate(&r, a, 3);
    rate(&r, a, 4);
    label(&r, a, 1);
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        files(&r.photos, ".xmp").is_empty(),
        "nothing before the quiet period"
    );
    assert!(wait_until(5, || r.photos.join("a.jpg.xmp").exists()));
    assert!(q.flush(Duration::from_secs(5)));
    assert_eq!(q.writes(), 1, "three quick changes, one write");
    let f = nr_xmp::read(&fs::read_to_string(r.photos.join("a.jpg.xmp")).unwrap()).unwrap();
    assert_eq!((f.rating, f.label.as_deref()), (Some(4), Some("Red")));
    assert_eq!(r.info(a).xmp, "written");

    rate(&r, arw, 5);
    let reject = MarkChange {
        flag: Some(nr_catalog::index::Flag::Reject),
        ..Default::default()
    };
    r.cat.lock().unwrap().set_marks(&[jpg], &reject).unwrap();
    r.tag(arw, "places|Norway|Lofoten");
    assert!(q.flush(Duration::from_secs(5)));
    assert_eq!(
        files(&r.photos, ".xmp"),
        ["IMG_2.ARW.xmp", "IMG_2.JPG.xmp", "a.jpg.xmp"]
    );
    let read = |n: &str| nr_xmp::read(&fs::read_to_string(r.photos.join(n)).unwrap()).unwrap();
    let f = read("IMG_2.ARW.xmp");
    assert_eq!(f.rating, Some(5));
    assert_eq!(f.hierarchical(), ["places|Norway|Lofoten"]);
    assert_eq!(f.subjects(), ["Lofoten", "Norway", "places"]);
    assert_eq!(read("IMG_2.JPG.xmp").rating, Some(-1));
    assert!(files(&r.photos, ".nr-tmp").is_empty(), "no temp files left");
    assert_eq!(q.writes(), 3);

    // Same values again: the sidecar already matches, so it is not rewritten.
    rate(&r, a, 4);
    assert!(q.flush(Duration::from_secs(5)));
    assert_eq!(q.writes(), 3);
}

#[test]
fn merges_another_apps_edit_before_writing() {
    let r = rig(false, Some(Duration::from_millis(100)));
    let q = r.xmp.clone().unwrap();
    r.put("a.jpg", &jpeg(&marked(20, 20)));
    r.index();
    let a = r.id("a.jpg");
    rate(&r, a, 2);
    r.tag(a, "ours");
    assert!(q.flush(Duration::from_secs(5)));

    // The other app adds a label, a keyword and a property of its own.
    let side = r.photos.join("a.jpg.xmp");
    let text = fs::read_to_string(&side).unwrap();
    let mut theirs = nr_xmp::read(&text).unwrap();
    theirs.label = Some("Blue".into());
    theirs.keywords.insert(vec!["theirs".into()]);
    let edited = nr_xmp::update(Some(&text), &theirs).unwrap().replace(
        "xmlns:lr=",
        "xmlns:other=\"urn:other\" other:Kept=\"yes\"\n    xmlns:lr=",
    );
    fs::write(&side, &edited).unwrap();
    touch(&side, 3);

    rate(&r, a, 5);
    assert!(q.flush(Duration::from_secs(5)));
    let out = fs::read_to_string(&side).unwrap();
    let f = nr_xmp::read(&out).unwrap();
    assert_eq!((f.rating, f.label.as_deref()), (Some(5), Some("Blue")));
    assert_eq!(f.hierarchical(), ["ours", "theirs"]);
    assert!(out.contains("other:Kept=\"yes\""), "{out}");
    let info = r.info(a);
    assert_eq!(
        (info.rating, info.label),
        (5, 4),
        "the catalog took their label"
    );
    assert_eq!(r.keywords(a), ["ours", "theirs"]);
}

// Makes a folder read-only through Unix permission bits.
#[cfg(unix)]
#[test]
fn failures_are_events_and_leave_files_alone() {
    use std::os::unix::fs::PermissionsExt;
    let r = rig(false, Some(Duration::from_millis(100)));
    let q = r.xmp.clone().unwrap();
    r.put("ro/a.jpg", &jpeg(&marked(20, 20)));
    r.put("ro/a.jpg.xmp", b"<not xmp");
    r.put("ok/b.jpg", &jpeg(&marked(20, 20)));
    r.index();
    let (a, b) = (r.id("a.jpg"), r.id("b.jpg"));
    while r.rx.try_recv().is_ok() {}
    rate(&r, a, 3);
    assert!(q.flush(Duration::from_secs(5)));
    assert_eq!(
        fs::read(r.photos.join("ro/a.jpg.xmp")).unwrap(),
        b"<not xmp"
    );
    assert_eq!(r.info(a).xmp, "failed");

    let ro = r.photos.join("ok");
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
    let writable = fs::write(ro.join("probe"), b"").is_ok();
    rate(&r, b, 3);
    assert!(q.flush(Duration::from_secs(5)));
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
    let fails: Vec<u64> =
        r.rx.try_iter()
            .filter_map(|e| match e {
                Event::Xmp { failed, .. } => Some(failed),
                _ => None,
            })
            .collect();
    if !writable {
        assert_eq!(fails, [1, 1], "one event per failing batch");
        assert!(files(&ro, ".xmp").is_empty() && files(&ro, ".nr-tmp").is_empty());
    }
}

#[test]
fn dirty_flags_survive_a_restart() {
    let r = rig(false, Some(Duration::from_secs(60)));
    r.put("a.jpg", &jpeg(&marked(20, 20)));
    r.index();
    let a = r.id("a.jpg");
    rate(&r, a, 1);
    let dirty = || -> i64 {
        let cat = r.cat.lock().unwrap();
        cat.conn
            .query_row("SELECT xmp_dirty FROM photos WHERE id = ?1", [a], |x| {
                x.get(0)
            })
            .unwrap()
    };
    assert!(wait_until(5, || dirty() == 1));
    assert!(!r.photos.join("a.jpg.xmp").exists());
    // A second process starting on the same catalog writes what the first left.
    let q2 = XmpQueue::start(
        &r.cat_dir,
        r.cat.clone(),
        r.sink.clone(),
        Duration::from_millis(50),
    )
    .unwrap();
    assert!(q2.flush(Duration::from_secs(5)));
    assert!(r.photos.join("a.jpg.xmp").exists());
    assert_eq!(dirty(), 0);
}
