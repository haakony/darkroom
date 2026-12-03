use crate::importer::Importer;
use crate::read::CollectionKind;
use crate::sample;
use nr_catalog::Catalog;
use nr_catalog::index::Flag;
use nr_catalog::view::{Filter, SortKey, ViewSpec};
use serde_json::json;
use std::path::PathBuf;

struct Rig {
    _dir: tempfile::TempDir,
    lrcat: PathBuf,
    photos: PathBuf,
    cat: Catalog,
    s: sample::Sample,
}

/// The sample catalog with neither photo folder on disk.
fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let lrcat = dir.path().join("Lightroom Catalog.lrcat");
    let photos = dir.path().join("Photos");
    let s = sample::build(&lrcat, &photos, &dir.path().join("Gone"));
    let cat = Catalog::open(&dir.path().join("cat")).unwrap();
    Rig {
        _dir: dir,
        lrcat,
        photos,
        cat,
        s,
    }
}

fn import(r: &mut Rig, dry: bool) -> crate::Summary {
    let lr = crate::read(&r.lrcat).unwrap();
    let mut imp = Importer::new(&lr, dry);
    imp.roots(&mut r.cat).unwrap();
    imp.finish(&mut r.cat).unwrap();
    imp.summary
}

fn id(cat: &Catalog, name: &str) -> u32 {
    cat.conn
        .query_row("SELECT id FROM photos WHERE file_name = ?1", [name], |r| {
            r.get(0)
        })
        .unwrap()
}

fn counts(cat: &Catalog) -> (usize, usize, usize, usize, usize) {
    let n = |sql: &str| cat.conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap() as usize;
    (
        n("SELECT COUNT(*) FROM roots"),
        n("SELECT COUNT(*) FROM photos"),
        n("SELECT COUNT(*) FROM keywords"),
        n("SELECT COUNT(*) FROM albums"),
        n("SELECT COUNT(*) FROM stacks"),
    )
}

#[test]
fn sees_changes_still_in_the_write_ahead_log() {
    let dir = tempfile::tempdir().unwrap();
    let lrcat = dir.path().join("Open.lrcat");
    let mut f = crate::fixture::Fixture::create(&lrcat, "1400000");
    f.conn
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
        .unwrap();
    f.keyword(None, "Fresh");
    let wal = dir.path().join("Open.lrcat-wal");
    assert!(
        std::fs::metadata(&wal).unwrap().len() > 0,
        "Lightroom still open"
    );
    let (main, log) = (std::fs::read(&lrcat).unwrap(), std::fs::read(&wal).unwrap());
    let lr = crate::read(&lrcat).unwrap();
    assert_eq!(lr.keywords.len(), 1, "read through a scratch copy");
    assert_eq!(std::fs::read(&lrcat).unwrap(), main);
    assert_eq!(std::fs::read(&wal).unwrap(), log);
    drop(f);
}

#[test]
fn reads_the_catalog_read_only() {
    let r = rig();
    let before = std::fs::read(&r.lrcat).unwrap();
    let lr = crate::read(&r.lrcat).unwrap();
    assert_eq!(lr.version, "1300025");
    assert_eq!(lr.roots.len(), 2);
    assert!(lr.roots[0].absolute_path.ends_with("/Photos/"));
    assert_eq!(lr.images.len(), 7);
    let by = lr.image_by_id();
    assert_eq!(by[&r.s.a].file_name, "a.jpg");
    assert_eq!(by[&r.s.a].path_from_root, "2019/Trip/");
    assert_eq!((by[&r.s.b].pick, by[&r.s.b].label.as_str()), (-1, "Teal"));
    assert_eq!(by[&r.s.copy].master, Some(r.s.a));
    assert_eq!(by[&r.s.copy].file_name, "a.jpg");
    let names: Vec<_> = lr.keywords.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(
        names,
        ["Places", "Norway", "Lofoten", "People"],
        "hidden root left out"
    );
    assert_eq!(lr.keywords[0].parent, None);
    let kinds: Vec<_> = lr.collections.iter().map(|c| c.kind).collect();
    use CollectionKind::*;
    assert_eq!(
        kinds,
        [Set, Manual, Manual, Smart, Smart, Smart, Smart, Smart]
    );
    assert_eq!(lr.other_collections, ["My Book"]);
    let norway: Vec<i64> = lr
        .collection_images
        .iter()
        .filter(|c| c.0 == r.s.norway)
        .map(|c| c.1)
        .collect();
    assert_eq!(norway, [r.s.c, r.s.a, r.s.x, r.s.copy]);
    assert_eq!(lr.stacks[0].members[0].0, r.s.b);
    assert!(lr.stacks[0].collapsed);
    assert_eq!(
        std::fs::read(&r.lrcat).unwrap(),
        before,
        "catalog bytes unchanged"
    );
    assert!(crate::read(&r.photos).is_err(), "a folder is not a catalog");
}

#[test]
fn dry_run_changes_nothing() {
    let mut r = rig();
    let before = counts(&r.cat);
    let s = import(&mut r, true);
    assert_eq!(counts(&r.cat), before);
    assert!(s.roots.iter().all(|x| x.status == "new" && x.id.is_none()));
    assert_eq!(
        (s.files.masters, s.files.missing, s.files.unsupported),
        (6, 5, 1)
    );
    assert_eq!(s.keywords.created, 4);
    assert_eq!((s.albums.created, s.albums.smart), (7, 4));
    assert_eq!(s.smart_skipped.len(), 1);
    assert_eq!(s.virtual_copies.count, 1);
}

#[test]
fn imports_offline_catalog_then_again_without_duplicates() {
    let mut r = rig();
    let s = import(&mut r, false);
    assert!(s.roots.iter().all(|x| x.status == "added" && !x.on_disk));
    assert_eq!(
        (s.files.missing, s.files.unsupported, s.files.matched),
        (5, 1, 0)
    );
    assert_eq!(s.files.unmapped.len(), 6);
    let (a, b, c, d, x) = ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "x.jpg"]
        .map(|n| id(&r.cat, n))
        .into();
    let p = |id| r.cat.photo(id).unwrap().unwrap();
    assert!(p(a).missing);
    assert_eq!((p(a).rating, p(a).flag, p(a).label), (3, Flag::Pick, 1));
    assert_eq!(
        (p(b).flag, p(b).label),
        (Flag::Reject, 0),
        "Teal is unknown: no label"
    );
    assert_eq!(
        (p(c).rating, p(c).label, p(x).label, p(d).label),
        (5, 1, 4, 5),
        "Rot is German for red"
    );
    assert_eq!(s.unknown_labels.len(), 1);
    assert_eq!(
        (s.unknown_labels[0].text.as_str(), s.unknown_labels[0].count),
        ("Teal", 1)
    );
    let kw: Vec<String> = p(a).keywords.into_iter().map(|k| k.path).collect();
    assert_eq!(kw, ["Places/Norway/Lofoten"]);
    assert_eq!(p(x).keywords[0].path, "Places/Norway");

    let albums = r.cat.albums();
    let named = |n: &str| albums.iter().find(|x| x.name == n).unwrap();
    let norway = named("Norway 2019");
    assert_eq!(norway.parent, Some(named("Trips").id));
    let spec = ViewSpec {
        filter: Filter {
            album: Some(norway.id),
            ..Default::default()
        },
        sort: SortKey::Album,
        ..Default::default()
    };
    assert_eq!(
        r.cat.view(&spec).ids,
        [c, a, x],
        "Lightroom's order, copy left out"
    );
    assert_eq!(named("Best").spec, Some(json!({"rating_min": 4})));
    assert_eq!(named("Best").count, 2);
    assert_eq!(named("Red picks").count, 1);
    assert_eq!(named("August 13").count, 2);
    let skipped: Vec<_> = s.smart_skipped.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(skipped, ["Recent"]);
    let mixed = named("Mixed").spec.clone().unwrap();
    assert_eq!(mixed["any"].as_array().map(Vec::len), Some(2), "{mixed}");
    assert_eq!(named("Mixed").count, 3, "c rated 5; a and x under Norway");
    assert_eq!(s.virtual_copies.names, ["a.jpg (Copy 1)"]);
    assert_eq!(s.virtual_copies.in_collections, 1);

    let st = p(a).stack.unwrap();
    assert_eq!((st.top, st.count), (b, 3), "Lightroom's top");
    assert_eq!(
        (s.stacks.created, s.stacks.skipped, s.stacks.collapsed),
        (1, 1, 1)
    );

    let before = counts(&r.cat);
    let again = import(&mut r, false);
    assert_eq!(counts(&r.cat), before, "a second import adds nothing");
    assert!(again.roots.iter().all(|x| x.status == "reused"));
    assert_eq!((again.albums.created, again.albums.reused), (0, 7));
    assert_eq!((again.keywords.created, again.keywords.photos), (0, 0));
    assert_eq!((again.stacks.kept, again.marks.changed), (1, 0));
    assert_eq!(again.files.matched, 5);
    assert_eq!(r.cat.view(&spec).ids, [c, a, x]);
}
