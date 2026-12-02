use super::tests::{fixture, ids};
use super::*;
use index::{Marks, NewRow};
use rusqlite::params;
use view::{Filter, SortKey, ViewSpec};

fn text(t: &str) -> ViewSpec {
    ViewSpec {
        filter: Filter {
            text: Some(t.into()),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn text_filter_matches_name_folder_and_camera() {
    let (_d, mut cat) = fixture();
    cat.conn
        .execute(
            "UPDATE photos SET camera = 'Sony ILCE-7M4' WHERE id = 4",
            [],
        )
        .unwrap();
    cat.reload_index().unwrap();
    assert_eq!(ids(&cat, text("ilce")), [4]);
    assert_eq!(ids(&cat, text("IMG_1")), [1, 4]);
    assert_eq!(ids(&cat, text("a/b")), [3]);
    assert_eq!(ids(&cat, text("PHOTOS/c")), [4, 5]);
    assert_eq!(ids(&cat, text("photos")), [1, 2, 3, 4, 5]);
    assert_eq!(ids(&cat, text("  ")), [1, 2, 3, 4, 5]);
    assert_eq!(ids(&cat, text("nothing")), Vec::<u32>::new());
    let mut both = text("img_");
    both.filter.rating_min = Some(3);
    assert_eq!(ids(&cat, both), [2, 3, 5]);
}

fn order(cat: &Catalog, sort: SortKey) -> Vec<u32> {
    ids(
        cat,
        ViewSpec {
            sort,
            ..Default::default()
        },
    )
}

#[test]
fn append_gives_the_same_orders_as_a_reload() {
    let (_d, mut cat) = fixture();
    let new = [
        (6, 1, 1_700_000_000 + 3, "IMG_5.jpg", Some("Nikon Z8")),
        (7, 3, 1_700_000_000 + 2 * 86_400, "IMG_02.jpg", None),
        (8, 2, 1_600_000_000, "a.jpg", None),
    ];
    let mut rows = Vec::new();
    for (id, folder, time, name, camera) in new {
        cat.conn
            .execute(
                "INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format,
                     capture_time, camera, added_time)
                 VALUES (?1, ?2, ?3, 1, 0, 'jpeg', ?4, ?5, ?6)",
                params![id, folder, name, time, camera, 200 - id],
            )
            .unwrap();
        rows.push(NewRow {
            id,
            time: Some(time),
            added: 200 - id as i64,
            folder,
            marks: Marks::default(),
            color: 0x808080,
            aspect: 1.5,
            name: name.into(),
            camera: camera.map(Into::into),
        });
    }
    cat.index.append(rows);
    let appended: Vec<_> = [SortKey::Time, SortKey::Added, SortKey::Name]
        .map(|s| order(&cat, s))
        .into();
    let found = ids(&cat, text("nikon"));
    cat.reload_index().unwrap();
    let reloaded: Vec<_> = [SortKey::Time, SortKey::Added, SortKey::Name]
        .map(|s| order(&cat, s))
        .into();
    assert_eq!(appended, reloaded);
    assert_eq!(appended[0], [8, 1, 2, 6, 3, 7, 4, 5]);
    assert_eq!(found, [6]);
    assert_eq!(ids(&cat, text("nikon")), [6]);
}

#[test]
fn set_look_and_new_folders_reach_views() {
    let (_d, mut cat) = fixture();
    cat.index.set_look(3, 0x112233, 0.5);
    cat.index.add_folder(9, Some(3), "/photos", "c/new trip");
    let v = cat.view(&ViewSpec {
        extras: vec![view::Extra::Aspect],
        ..Default::default()
    });
    assert_eq!(v.info[2] & 0xff_ffff, 0x112233);
    assert_eq!(v.extras[0].1[2], 500);
    assert!(cat.index.subtree(3).contains(&9));
}

#[test]
fn missing_filter_and_change_hook() {
    let (_d, mut cat) = fixture();
    cat.conn
        .execute("UPDATE photos SET missing = 1 WHERE id IN (2, 4)", [])
        .unwrap();
    cat.reload_index().unwrap();
    let only = |m| ViewSpec {
        filter: Filter {
            missing: Some(m),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(ids(&cat, only(true)), [2, 4]);
    assert_eq!(ids(&cat, only(false)), [1, 3, 5]);
    let p = cat.photo(2).unwrap().unwrap();
    assert_eq!((p.missing, p.xmp), (true, "none"));

    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let s = seen.clone();
    cat.photos_changed
        .push(Box::new(move |ids| s.lock().unwrap().push(ids.to_vec())));
    let c = MarkChange {
        rating: Some(2),
        ..Default::default()
    };
    cat.set_marks(&[1, 3], &c).unwrap();
    cat.undo().unwrap();
    cat.redo().unwrap();
    assert_eq!(*seen.lock().unwrap(), [vec![1, 3], vec![1, 3], vec![1, 3]]);
}
