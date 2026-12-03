use super::*;
use index::Marks;
use rusqlite::params;
use view::{Filter, SortKey, ViewSpec};

/// Folders: 1 = /a, 2 = /a/b, 3 = /c. Photos (id, folder, day, name, rating, flag, label).
pub(crate) fn fixture() -> (tempfile::TempDir, Catalog) {
    let dir = tempfile::tempdir().unwrap();
    let cat = Catalog::open(dir.path()).unwrap();
    cat.conn
        .execute_batch(
            "INSERT INTO roots VALUES (1, '/photos');
             INSERT INTO folders VALUES (1, 1, NULL, 'a'), (2, 1, 1, 'a/b'), (3, 1, NULL, 'c');",
        )
        .unwrap();
    let rows = [
        (1, 1, 0, "IMG_10.jpg", 0, 0, 0),
        (2, 1, 0, "IMG_2.jpg", 3, 1, 1),
        (3, 2, 1, "img_3.jpg", 5, 0, 2),
        (4, 3, 2, "IMG_1.jpg", 1, -1, 0),
        (5, 3, 2, "IMG_01.jpg", 3, 0, 1),
    ];
    for (id, folder, day, name, rating, flag, label) in rows {
        cat.conn
            .execute(
                "INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format,
                     capture_time, rating, flag, label, added_time)
                 VALUES (?1, ?2, ?3, 1, 0, 'jpeg', ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    folder,
                    name,
                    1_700_000_000 + day * 86_400 + id,
                    rating,
                    flag,
                    label,
                    100 - id
                ],
            )
            .unwrap();
    }
    let mut cat = cat;
    cat.reload_index().unwrap();
    (dir, cat)
}

pub(crate) fn ids(cat: &Catalog, spec: ViewSpec) -> Vec<u32> {
    cat.view(&spec).ids
}

#[test]
fn sorts_by_time_name_added_and_rating() {
    let (_d, cat) = fixture();
    assert_eq!(ids(&cat, ViewSpec::default()), [1, 2, 3, 4, 5]);
    assert_eq!(
        ids(
            &cat,
            ViewSpec {
                desc: true,
                ..Default::default()
            }
        ),
        [5, 4, 3, 2, 1]
    );
    assert_eq!(
        ids(
            &cat,
            ViewSpec {
                sort: SortKey::Added,
                ..Default::default()
            }
        ),
        [5, 4, 3, 2, 1]
    );
    assert_eq!(
        ids(
            &cat,
            ViewSpec {
                sort: SortKey::Name,
                ..Default::default()
            }
        ),
        [4, 5, 2, 3, 1]
    );
    let by_rating = ViewSpec {
        sort: SortKey::Rating,
        desc: true,
        ..Default::default()
    };
    assert_eq!(ids(&cat, by_rating), [3, 5, 2, 4, 1]);
}

#[test]
fn filters_by_marks_and_folder() {
    let (_d, cat) = fixture();
    let spec = |filter| ViewSpec {
        filter,
        ..Default::default()
    };
    assert_eq!(
        ids(
            &cat,
            spec(Filter {
                rating_min: Some(3),
                ..Default::default()
            })
        ),
        [2, 3, 5]
    );
    assert_eq!(
        ids(
            &cat,
            spec(Filter {
                flags: Some(vec![Flag::Pick]),
                ..Default::default()
            })
        ),
        [2]
    );
    assert_eq!(
        ids(
            &cat,
            spec(Filter {
                labels: Some(vec![1, 2]),
                ..Default::default()
            })
        ),
        [2, 3, 5]
    );
    assert_eq!(
        ids(
            &cat,
            spec(Filter {
                folder: Some(1),
                ..Default::default()
            })
        ),
        [1, 2, 3]
    );
    let flat = Filter {
        folder: Some(1),
        recursive: Some(false),
        ..Default::default()
    };
    assert_eq!(ids(&cat, spec(flat)), [1, 2]);
}

#[test]
fn time_view_has_day_sections_and_packed_info() {
    let (_d, cat) = fixture();
    let v = cat.view(&ViewSpec::default());
    let s: Vec<(u32, u32, &str)> = v
        .sections
        .iter()
        .map(|s| (s.start, s.count, s.label.as_str()))
        .collect();
    assert_eq!(
        s,
        [
            (0, 2, "2023-11-14"),
            (2, 1, "2023-11-15"),
            (3, 2, "2023-11-16")
        ]
    );
    let m = Marks((v.info[1] >> 24) as u8);
    assert_eq!((m.rating(), m.flag(), m.label()), (3, Flag::Pick, 1));
}

#[test]
fn set_marks_updates_db_and_index_and_logs() {
    let (dir, mut cat) = fixture();
    let n = cat
        .set_marks(
            &[1, 4, 999],
            &MarkChange {
                rating: Some(4),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(n.len(), 2);
    let p = cat.photo(4).unwrap().unwrap();
    assert_eq!((p.rating, p.flag), (4, Flag::Reject));
    let want = std::path::Path::new("/photos").join("c").join("IMG_1.jpg");
    assert_eq!(p.path, want.to_string_lossy());
    let ops: i64 = cat
        .conn
        .query_row("SELECT COUNT(*) FROM ops", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ops, 1);
    drop(cat);
    let cat = Catalog::open(dir.path()).unwrap();
    let four = ViewSpec {
        filter: Filter {
            rating_min: Some(4),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(ids(&cat, four), [1, 3, 4]);
}

#[test]
fn natural_order_and_calendar() {
    use std::cmp::Ordering::*;
    assert_eq!(index::natural_cmp("IMG_2", "IMG_10"), Less);
    assert_eq!(index::natural_cmp("img_002", "IMG_2"), Equal);
    assert_eq!(index::natural_cmp("a", "a1"), Less);
    assert_eq!(view::civil_from_days(0), (1970, 1, 1));
    assert_eq!(view::civil_from_days(19_782), (2024, 2, 29));
    assert_eq!(view::civil_from_days(-1), (1969, 12, 31));
}

#[test]
fn undo_and_redo_marks() {
    let (_d, mut cat) = fixture();
    let rating = |cat: &Catalog, id| cat.photo(id).unwrap().unwrap().rating;
    cat.set_marks(
        &[2, 3],
        &MarkChange {
            rating: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    cat.set_marks(
        &[2],
        &MarkChange {
            flag: Some(Flag::Reject),
            ..Default::default()
        },
    )
    .unwrap();
    let back = cat.undo().unwrap().unwrap();
    assert_eq!(
        back,
        Undone::Marks(vec![(2, Marks::new(1, Flag::Pick, 1).0)])
    );
    cat.undo().unwrap().unwrap();
    assert_eq!((rating(&cat, 2), rating(&cat, 3)), (3, 5));
    assert!(cat.undo().unwrap().is_none());
    cat.redo().unwrap().unwrap();
    assert_eq!((rating(&cat, 2), rating(&cat, 3)), (1, 1));
    cat.set_marks(
        &[1],
        &MarkChange {
            label: Some(4),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        cat.redo().unwrap().is_none(),
        "a new change clears the redo stack"
    );
    let picks = ViewSpec {
        filter: Filter {
            flags: Some(vec![Flag::Pick]),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(ids(&cat, picks), [2]);
}

#[test]
fn extras_carry_aspect_and_bursts() {
    let (_d, mut cat) = fixture();
    cat.conn
        .execute("UPDATE photos SET aspect = 0.6667 WHERE id = 3", [])
        .unwrap();
    cat.reload_index().unwrap();
    let spec = ViewSpec {
        extras: vec![view::Extra::Aspect, view::Extra::Burst],
        ..Default::default()
    };
    let v = cat.view(&spec);
    assert_eq!(v.extras[0].1, [1500, 1500, 667, 1500, 1500]);
    assert_eq!(v.extras[1].1, [0, 0, 2, 3, 3]);
    let by_name = ViewSpec {
        sort: SortKey::Name,
        extras: vec![view::Extra::Burst],
        ..Default::default()
    };
    assert_eq!(cat.view(&by_name).extras[0].1, [0, 1, 2, 3, 4]);
}
