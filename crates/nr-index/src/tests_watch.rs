use crate::fixtures::*;
use crate::scan::Scope;
use crate::tests_rig::*;
use crate::watch::classify;
use nr_catalog::MarkChange;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;

const SECS: u64 = 20;

#[test]
fn watched_changes_reach_the_catalog() {
    let r = rig(true, None);
    r.put("a.jpg", &jpeg(&marked(20, 20)));
    r.put("trip/b.jpg", &dated_jpeg(30));
    r.index();
    let b = r.id("b.jpg");
    let three = MarkChange {
        rating: Some(3),
        ..Default::default()
    };
    r.cat.lock().unwrap().set_marks(&[b], &three).unwrap();

    r.put("new.jpg", &jpeg(&marked(10, 10)));
    assert!(
        wait_until(SECS, || r.ids("new.jpg", None).len() == 1),
        "create"
    );

    let a = r.id("a.jpg");
    r.put("a.jpg", &jpeg(&marked(50, 20)));
    assert!(wait_until(SECS, || r.info(a).width == Some(50)), "modify");

    fs::remove_file(r.photos.join("new.jpg")).unwrap();
    assert!(
        wait_until(SECS, || r.ids("new.jpg", Some(true)).len() == 1),
        "delete"
    );

    fs::rename(r.photos.join("trip"), r.photos.join("trip 2")).unwrap();
    assert!(
        wait_until(SECS, || r.info(b).path.contains("trip 2")
            && !r.info(b).missing),
        "a renamed folder is a move: {:?}",
        r.info(b)
    );
    assert_eq!(r.info(b).rating, 3);

    let side = r.put(
        "trip 2/b.jpg.xmp",
        nr_xmp::update(
            None,
            &nr_xmp::Fields {
                rating: Some(1),
                ..Default::default()
            },
        )
        .unwrap()
        .as_bytes(),
    );
    assert!(
        wait_until(SECS, || r.info(b).rating == 1),
        "a new sidecar flows in"
    );
    let text = fs::read_to_string(&side)
        .unwrap()
        .replace("Rating=\"1\"", "Rating=\"4\"");
    fs::write(&side, text).unwrap();
    touch(&side, 3);
    assert!(
        wait_until(SECS, || r.info(b).rating == 4),
        "an edited sidecar flows in"
    );
    assert!(files(&r.photos, ".xmp").is_empty());
}

fn ev(kind: notify::EventKind, paths: &[PathBuf]) -> notify::Event {
    let mut e = notify::Event::new(kind);
    e.paths = paths.to_vec();
    e
}

#[test]
fn events_map_to_folder_scopes() {
    use notify::EventKind::*;
    use notify::event::{AccessKind, CreateKind, RemoveKind};
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    fs::create_dir_all(root.join("sub/deeper")).unwrap();
    fs::write(root.join("sub/x.jpg"), b"x").unwrap();
    fs::write(root.join("notes.txt"), b"x").unwrap();
    let roots = HashMap::from([(7, root.clone()), (8, root.join("sub/deeper"))]);
    let dirs = |pairs: &[(&str, bool)]| {
        Scope::Dirs(
            pairs
                .iter()
                .map(|&(d, r)| (d.to_owned(), r))
                .collect::<BTreeMap<_, _>>(),
        )
    };
    let one = |kind, p: PathBuf| classify(&ev(kind, &[p]), &roots);
    assert_eq!(
        one(Create(CreateKind::File), root.join("sub/x.jpg")),
        [(7, dirs(&[("sub", false)]))]
    );
    assert_eq!(
        one(Create(CreateKind::File), root.join("sub/x.JPG.XMP")),
        [(7, dirs(&[("sub", false)]))]
    );
    assert_eq!(
        one(Create(CreateKind::Folder), root.join("sub")),
        [(7, dirs(&[("sub", true)]))]
    );
    assert_eq!(
        one(Remove(RemoveKind::Any), root.join("gone")),
        [(7, dirs(&[("gone", true)]))]
    );
    assert_eq!(
        one(Create(CreateKind::File), root.join("sub/deeper/y.png")),
        [(8, dirs(&[("", false)]))]
    );
    assert!(one(Create(CreateKind::File), root.join("notes.txt")).is_empty());
    assert!(one(Create(CreateKind::File), root.join("sub/.x.jpg.xmp.nr-tmp")).is_empty());
    assert!(one(Access(AccessKind::Any), root.join("sub/x.jpg")).is_empty());
    assert!(one(Create(CreateKind::File), d.path().join("elsewhere.jpg")).is_empty());
    let rescan = ev(Other, &[]).set_flag(notify::event::Flag::Rescan);
    let mut all = classify(&rescan, &roots);
    all.sort_by_key(|x| x.0);
    assert_eq!(all, [(7, Scope::Full), (8, Scope::Full)]);
}
