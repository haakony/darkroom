use super::tests::{fixture, ids};
use super::*;
use albums::AlbumKind::{Manual, Set, Smart};
use serde_json::json;
use view::{Filter, SortKey, ViewSpec};

fn album(a: u32, sort: SortKey, desc: bool) -> ViewSpec {
    ViewSpec {
        filter: Filter {
            album: Some(a),
            ..Default::default()
        },
        sort,
        desc,
        ..Default::default()
    }
}

fn order(cat: &Catalog, a: u32) -> Vec<u32> {
    ids(cat, album(a, SortKey::Album, false))
}

#[test]
fn manual_album_order_and_undo() {
    let (_d, mut cat) = fixture();
    let trip = cat.create_album("Trip", Manual, None, None).unwrap();
    let ch = cat.album_photos(trip, &[3, 1, 5, 99], &[], None).unwrap();
    assert_eq!(ch, [(1, vec![trip]), (3, vec![trip]), (5, vec![trip])]);
    assert_eq!(order(&cat, trip), [3, 1, 5]);
    assert_eq!(ids(&cat, album(trip, SortKey::Album, true)), [5, 1, 3]);
    assert_eq!(ids(&cat, album(trip, SortKey::Time, false)), [1, 3, 5]);
    cat.album_photos(trip, &[4], &[], Some(1)).unwrap();
    assert_eq!(order(&cat, trip), [3, 4, 1, 5]);
    cat.album_photos(trip, &[5, 1], &[], Some(3)).unwrap();
    assert_eq!(order(&cat, trip), [5, 1, 3, 4]);
    cat.album_photos(trip, &[3], &[], None).unwrap();
    assert_eq!(
        order(&cat, trip),
        [5, 1, 3, 4],
        "adding a member without before keeps it"
    );
    let ch = cat.album_photos(trip, &[], &[4], None).unwrap();
    assert_eq!(ch, [(4, vec![])]);
    assert!(
        cat.album_photos(trip, &[2], &[], Some(4)).is_err(),
        "4 left the album"
    );

    let u = cat.undo().unwrap().unwrap();
    assert_eq!((u.kind(), order(&cat, trip)), ("album", vec![5, 1, 3, 4]));
    assert_eq!(serde_json::to_value(&u).unwrap(), json!([[4, [trip]]]));
    cat.undo().unwrap().unwrap();
    assert_eq!(order(&cat, trip), [3, 4, 1, 5]);
    cat.redo().unwrap().unwrap();
    assert_eq!(order(&cat, trip), [5, 1, 3, 4]);
    let fresh = index::PhotoIndex::load(&cat.conn).unwrap();
    let rows: Vec<u32> = fresh
        .albums
        .rows(trip)
        .map(|r| fresh.ids[r as usize])
        .collect();
    assert_eq!(rows, [5, 1, 3, 4], "stored order matches");
    assert_eq!(cat.photo(4).unwrap().unwrap().albums, [trip]);

    let tight = cat.create_album("Tight", Manual, None, None).unwrap();
    cat.album_photos(tight, &[1, 2], &[], None).unwrap();
    for i in 0..40 {
        let (m, n) = if i % 2 == 0 { (3, 4) } else { (4, 3) };
        if i == 0 {
            cat.album_photos(tight, &[n], &[], Some(2)).unwrap();
        }
        cat.album_photos(tight, &[m], &[], Some(n)).unwrap();
        assert_eq!(order(&cat, tight), [1, m, n, 2], "step {i}");
    }
}

#[test]
fn smart_albums_sets_and_counts() {
    let (_d, mut cat) = fixture();
    let set = cat.create_album("Work", Set, None, None).unwrap();
    let trip = cat.create_album("Trip", Manual, Some(set), None).unwrap();
    let good = cat
        .create_album("Good", Smart, None, Some(json!({"rating_min": 3})))
        .unwrap();
    let rejects = cat
        .create_album(
            "Rejects",
            Smart,
            Some(set),
            Some(json!({"flags": ["reject"]})),
        )
        .unwrap();
    assert!(
        cat.create_album("x", Manual, Some(trip), None).is_err(),
        "parent must be a set"
    );
    assert!(
        cat.create_album("x", Manual, None, Some(json!({})))
            .is_err()
    );
    assert!(
        cat.create_album("x", Smart, None, Some(json!({"rating_min": "a"})))
            .is_err()
    );
    assert!(cat.create_album(" ", Manual, None, None).is_err());
    assert!(cat.edit_album(set, None, Some(Some(set)), None).is_err());
    assert!(
        cat.album_photos(good, &[1], &[], None).is_err(),
        "smart albums take no photos"
    );
    cat.album_photos(trip, &[1, 3], &[], None).unwrap();

    assert_eq!(ids(&cat, album(good, SortKey::Time, false)), [2, 3, 5]);
    assert_eq!(
        ids(&cat, album(good, SortKey::Album, false)),
        [2, 3, 5],
        "time order"
    );
    let mut merged = album(good, SortKey::Time, false);
    merged.filter.labels = Some(vec![1]);
    assert_eq!(ids(&cat, merged), [2, 5], "spec and filter both apply");
    assert_eq!(ids(&cat, album(set, SortKey::Time, false)), [1, 3, 4]);
    assert_eq!(
        ids(&cat, album(99, SortKey::Time, false)),
        Vec::<u32>::new()
    );
    let counts: Vec<(String, u32)> = cat
        .albums()
        .into_iter()
        .map(|a| (a.name, a.count))
        .collect();
    assert_eq!(
        counts,
        [
            ("Good".into(), 3),
            ("Rejects".into(), 1),
            ("Trip".into(), 2),
            ("Work".into(), 3)
        ]
    );
    cat.set_marks(
        &[1],
        &MarkChange {
            rating: Some(4),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        ids(&cat, album(good, SortKey::Time, false)),
        [1, 2, 3, 5],
        "live"
    );

    cat.edit_album(good, Some("Best"), None, Some(json!({"rating_min": 5})))
        .unwrap();
    assert_eq!(ids(&cat, album(good, SortKey::Time, false)), [3]);
    assert!(cat.edit_album(trip, None, None, Some(json!({}))).is_err());
    let nested = cat
        .create_album(
            "In trip",
            Smart,
            None,
            Some(json!({"album": trip, "rating_min": 4})),
        )
        .unwrap();
    assert_eq!(ids(&cat, album(nested, SortKey::Time, false)), [1, 3]);
    cat.edit_album(nested, None, None, Some(json!({"album": nested})))
        .unwrap();
    assert_eq!(
        ids(&cat, album(nested, SortKey::Time, false)),
        Vec::<u32>::new(),
        "no loop"
    );
    cat.edit_album(rejects, None, Some(None), None).unwrap();
    assert_eq!(ids(&cat, album(set, SortKey::Time, false)), [1, 3]);
    let listed = cat.albums();
    let r = listed.iter().find(|a| a.id == rejects).unwrap();
    assert_eq!(
        (r.parent, r.spec.clone()),
        (None, Some(json!({"flags": ["reject"]})))
    );

    cat.delete_album(set).unwrap();
    assert!(!cat.index.albums.albums.contains_key(&trip));
    assert_eq!(cat.photo(1).unwrap().unwrap().albums, Vec::<u32>::new());
    let fresh = index::PhotoIndex::load(&cat.conn).unwrap();
    let mut left: Vec<u32> = fresh.albums.albums.keys().copied().collect();
    left.sort();
    assert_eq!(left, [good, rejects, nested]);
    assert_eq!(fresh.albums.albums[&good].filter.rating_min, Some(5));
}
