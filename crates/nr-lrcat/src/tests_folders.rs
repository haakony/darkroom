//! The per-folder report and the folder choices: look in another folder, or skip one.

use crate::folders::Choice;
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

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let lrcat = dir.path().join("Lightroom Catalog.lrcat");
    sample::build(&lrcat, &dir.path().join("Photos"), &dir.path().join("Gone"));
    let cat = Catalog::open(&dir.path().join("cat")).unwrap();
    Rig { dir, lrcat, cat }
}

/// A present photo in its own root `dir`.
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
    cat.reload_index().unwrap();
    cat.conn.last_insert_rowid() as u32
}

fn lr(r: &Rig, rel: &str) -> String {
    let p = r.dir.path().join(rel).to_string_lossy().into_owned();
    crate::paths::key(&p, false)
}

fn import(r: &mut Rig, dry: bool, choices: &[(String, Choice)]) -> (crate::Summary, Vec<u32>) {
    let lr = crate::read(&r.lrcat).unwrap();
    let mut imp = Importer::new(&lr, dry);
    imp.keep_missing = false;
    for (f, c) in choices {
        imp.choose(f, c.clone());
    }
    let index = imp.roots(&mut r.cat).unwrap();
    imp.finish(&mut r.cat).unwrap();
    (imp.summary, index)
}

#[test]
fn reports_each_folder_with_where_its_photos_are() {
    let mut r = rig();
    let share = r.dir.path().join("Share/Trip");
    let a = put(&mut r.cat, &share, "a.jpg", "2019-08-13T10:00:00");
    let (s, _) = import(&mut r, true, &[]);
    let rows: Vec<_> = s.folders.iter().map(|f| f.lr.clone()).collect();
    assert_eq!(
        rows,
        [lr(&r, "Gone"), lr(&r, "Photos"), lr(&r, "Photos/2019/Trip")],
        "nothing found first, then partly found"
    );
    let trip = &s.folders[2];
    assert_eq!(
        (trip.images, trip.found, trip.rated),
        (4, 1, 3),
        "a, b, c, clip"
    );
    assert_eq!(trip.to.as_deref(), Some(share.to_str().unwrap()));
    assert_eq!(
        (trip.to_count, trip.sample.clone(), trip.how),
        (1, vec![a], "auto")
    );
}

#[test]
fn a_chosen_folder_is_looked_in_and_a_skipped_one_left_out() {
    let mut r = rig();
    let moved = r.dir.path().join("Moved/Trip");
    let b = put(&mut r.cat, &moved, "b.jpg", "2001-01-01T00:00:00");
    let choices = [
        (lr(&r, "Photos/2019/Trip"), Choice::To(moved.clone())),
        (lr(&r, "Gone"), Choice::Skip),
    ];
    let (s, _) = import(&mut r, false, &choices);
    assert_eq!(
        (s.files.matched, s.files.elsewhere),
        (1, 0),
        "b by path, though its time differs"
    );
    assert_eq!(s.files.skipped, 1, "x");
    assert_eq!(r.cat.photo(b).unwrap().unwrap().flag, Flag::Reject);
    let how: Vec<_> = s.folders.iter().map(|f| (f.lr.clone(), f.how)).collect();
    assert!(how.contains(&(lr(&r, "Photos/2019/Trip"), "chosen")));
    assert!(how.contains(&(lr(&r, "Gone"), "skipped")));
    assert!(
        s.roots.iter().all(|x| x.status == "unused"),
        "nothing needs Lightroom's folders"
    );
}

#[test]
fn a_chosen_folder_outside_the_library_is_added_and_indexed() {
    let mut r = rig();
    let outside = r.dir.path().join("Elsewhere");
    std::fs::create_dir_all(&outside).unwrap();
    let choice = [(lr(&r, "Photos"), Choice::To(outside.clone()))];
    let (_, index) = import(&mut r, true, &choice);
    assert!(index.is_empty(), "a dry run adds nothing");
    let (_, index) = import(&mut r, false, &choice);
    let roots = nr_index::roots::all(&r.cat).unwrap();
    let added = roots.iter().find(|(_, p)| *p == outside).map(|x| x.0);
    assert_eq!(index, added.into_iter().collect::<Vec<_>>());
}
