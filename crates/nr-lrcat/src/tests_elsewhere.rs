//! Images whose Lightroom path is not on this computer, matched to our photos by file name
//! and capture time (a catalog from another computer, a share mounted elsewhere).

use crate::importer::Importer;
use crate::sample;
use nr_catalog::Catalog;
use nr_catalog::index::Flag;
use std::path::{Path, PathBuf};

struct Rig {
    dir: tempfile::TempDir,
    lrcat: PathBuf,
    cat: Catalog,
}

/// The sample catalog, both of its folders gone, and an empty library.
fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let lrcat = dir.path().join("Lightroom Catalog.lrcat");
    sample::build(&lrcat, &dir.path().join("Photos"), &dir.path().join("Gone"));
    let cat = Catalog::open(&dir.path().join("cat")).unwrap();
    Rig { dir, lrcat, cat }
}

/// A present photo in its own root `dir`, taken at `time` (Lightroom's notation).
fn put(cat: &mut Catalog, dir: &Path, name: &str, time: &str) -> u32 {
    std::fs::create_dir_all(dir).unwrap();
    let (root, _) = nr_index::roots::add(cat, dir).unwrap();
    let folder: u32 = cat
        .conn
        .query_row(
            "SELECT id FROM folders WHERE root_id = ?1 AND rel_path = ''",
            [root],
            |r| r.get(0),
        )
        .unwrap();
    cat.conn
        .execute(
            "INSERT INTO photos (folder_id, file_name, file_size, file_mtime, format,
                 capture_time, added_time) VALUES (?1, ?2, 1, 1, 'jpeg', ?3, 1)",
            rusqlite::params![folder, name, crate::time::capture(time)],
        )
        .unwrap();
    let id = cat.conn.last_insert_rowid() as u32;
    cat.reload_index().unwrap();
    id
}

fn import(r: &mut Rig, dry: bool, keep_missing: bool) -> crate::Summary {
    let lr = crate::read(&r.lrcat).unwrap();
    let mut imp = Importer::new(&lr, dry);
    imp.keep_missing = keep_missing;
    imp.roots(&mut r.cat).unwrap();
    imp.finish(&mut r.cat).unwrap();
    imp.summary
}

fn roots(cat: &Catalog) -> i64 {
    cat.conn
        .query_row("SELECT COUNT(*) FROM roots", [], |r| r.get(0))
        .unwrap()
}

/// Two copies of a.jpg (one with its name in capitals) and a c.jpg taken on another day.
fn library(r: &mut Rig) -> (u32, u32, u32) {
    let base = r.dir.path().to_owned();
    let a = put(
        &mut r.cat,
        &base.join("Share/A"),
        "A.JPG",
        "2019-08-13T10:00:00",
    );
    let copy = put(
        &mut r.cat,
        &base.join("Backup"),
        "a.jpg",
        "2019-08-13T10:00:00",
    );
    let c = put(
        &mut r.cat,
        &base.join("Share/C"),
        "c.jpg",
        "2019-08-15T09:00:00",
    );
    (a, copy, c)
}

#[test]
fn moved_photos_get_their_marks_by_name_and_time() {
    let mut r = rig();
    let (a, copy, c) = library(&mut r);
    let s = import(&mut r, false, true);
    assert_eq!(
        (s.files.matched, s.files.elsewhere, s.files.copies),
        (1, 1, 1)
    );
    assert_eq!(
        s.files.missing, 4,
        "b, c (another day), d and x stay missing"
    );
    let p = |id| r.cat.photo(id).unwrap().unwrap();
    for id in [a, copy] {
        assert_eq!((p(id).rating, p(id).flag, p(id).label), (3, Flag::Pick, 1));
        let kw: Vec<String> = p(id).keywords.into_iter().map(|k| k.path).collect();
        assert_eq!(kw, ["Places/Norway/Lofoten"]);
    }
    assert_eq!(p(c).rating, 0, "same name, other day: not the same photo");
    assert!(s.roots.iter().all(|x| x.status == "added"));
}

#[test]
fn photos_found_nowhere_can_be_left_out() {
    let mut r = rig();
    let (a, _, _) = library(&mut r);
    let before = roots(&r.cat);
    let dry = import(&mut r, true, false);
    let s = import(&mut r, false, false);
    for s in [&dry, &s] {
        assert_eq!((s.files.elsewhere, s.files.missing), (1, 0));
        assert_eq!((s.files.left_out, s.files.unsupported), (4, 1));
        let status: Vec<_> = s.roots.iter().map(|x| x.status).collect();
        assert_eq!(
            status,
            ["unused", "unused"],
            "nothing needs Lightroom's folders"
        );
    }
    assert_eq!(s.marks.changed, 2, "a and its copy");
    assert_eq!(
        roots(&r.cat),
        before,
        "no folders added for photos left out"
    );
    assert_eq!(r.cat.photo(a).unwrap().unwrap().rating, 3);
    let gone = s.files.unmapped.iter().filter(|u| u.reason == "not found");
    assert_eq!(gone.count(), 4);
}

#[test]
fn the_copy_in_folders_like_lightrooms_holds_albums_and_stacks() {
    let mut r = rig();
    let (a, copy, _) = library(&mut r);
    let base = r.dir.path().join("Mount/2019/Trip");
    let trip = put(&mut r.cat, &base, "a.jpg", "2019-08-13T10:00:00");
    let s = import(&mut r, false, true);
    assert_eq!((s.files.elsewhere, s.files.copies), (1, 2));
    let norway = r.cat.albums().into_iter().find(|x| x.name == "Norway 2019");
    let spec = nr_catalog::view::ViewSpec {
        filter: nr_catalog::view::Filter {
            album: Some(norway.unwrap().id),
            ..Default::default()
        },
        ..Default::default()
    };
    let ids = r.cat.view(&spec).ids;
    assert!(ids.contains(&trip) && !ids.contains(&a) && !ids.contains(&copy));
    let p = |id| r.cat.photo(id).unwrap().unwrap();
    assert_eq!([p(a).rating, p(copy).rating, p(trip).rating], [3, 3, 3]);
}
