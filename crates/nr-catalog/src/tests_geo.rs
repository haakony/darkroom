use super::tests::{fixture, ids};
use super::*;
use clusters::clusters;
use geo_edit::fill_places;
use rusqlite::params;
use std::sync::Mutex;
use view::{Filter, ViewSpec};

const OSLO: (f64, f64) = (59.9139, 10.7522);
const BERGEN: (f64, f64) = (60.3913, 5.3221);
const TOKYO: (f64, f64) = (35.6895, 139.6917);
const SUVA: (f64, f64) = (-18.1416, 178.4415);
const APIA: (f64, f64) = (-13.8333, -171.7667);

fn spec(f: Filter) -> ViewSpec {
    ViewSpec {
        filter: f,
        ..Default::default()
    }
}

fn bbox(b: [f64; 4]) -> ViewSpec {
    spec(Filter {
        bbox: Some(b),
        ..Default::default()
    })
}

/// Fixture photos 1-4 at Oslo, Tokyo, Suva and Apia (5 has no location), places filled.
fn located() -> (tempfile::TempDir, Mutex<Catalog>) {
    let (d, mut cat) = fixture();
    for (id, (lat, lon)) in [(1, OSLO), (2, TOKYO), (3, SUVA), (4, APIA)] {
        cat.conn
            .execute(
                "UPDATE photos SET gps_lat = ?2, gps_lon = ?3 WHERE id = ?1",
                params![id, lat, lon],
            )
            .unwrap();
    }
    cat.reload_index().unwrap();
    let cat = Mutex::new(cat);
    assert_eq!(fill_places(&cat).unwrap(), 4);
    (d, cat)
}

fn city(cat: &Catalog, id: u32) -> Option<String> {
    cat.photo(id).unwrap().unwrap().place.map(|p| p.city)
}

#[test]
fn nearest_city_on_known_coordinates() {
    let g = places::global();
    assert!(g.len() > 50_000, "{} places", g.len());
    let oslo = g.nearest(OSLO.0, OSLO.1).unwrap();
    assert_eq!(
        oslo,
        places::Place {
            city: "Oslo".into(),
            admin1: Some("Oslo".into()),
            country: "Norway".into(),
            cc: "NO".into()
        }
    );
    let bergen = g.nearest(60.39, 5.33).unwrap();
    assert_eq!((bergen.city.as_str(), bergen.cc.as_str()), ("Bergen", "NO"));
    assert_eq!(g.nearest(SUVA.0, SUVA.1).unwrap().country, "Fiji");
    assert_eq!(g.nearest(APIA.0, APIA.1).unwrap().cc, "WS");
    let sf = g.nearest(37.7793, -122.4193).unwrap();
    assert_eq!((sf.city.as_str(), sf.cc.as_str()), ("San Francisco", "US"));
    assert_eq!(sf.admin1.as_deref(), Some("California"));
    assert_eq!(
        g.nearest(0.0, -150.0),
        None,
        "mid-Pacific is far from any city"
    );
    assert_eq!(g.nearest(f64::NAN, 0.0), None);
}

#[test]
fn bbox_and_has_gps_filters_cross_the_antimeridian() {
    let (_d, cat) = located();
    let cat = cat.lock().unwrap();
    assert_eq!(ids(&cat, bbox([0.0, 50.0, 20.0, 70.0])), [1]);
    assert_eq!(ids(&cat, bbox([170.0, -30.0, -160.0, 0.0])), [3, 4]);
    assert_eq!(ids(&cat, bbox([-190.0, -30.0, -160.0, 0.0])), [3, 4]);
    assert_eq!(ids(&cat, bbox([170.0, -30.0, 200.0, 0.0])), [3, 4]);
    assert_eq!(
        ids(&cat, bbox([179.0, -30.0, 180.0, 0.0])),
        Vec::<u32>::new()
    );
    assert_eq!(ids(&cat, bbox([-540.0, -90.0, 540.0, 90.0])), [1, 2, 3, 4]);
    assert_eq!(ids(&cat, bbox([100.0, 0.0, -100.0, 50.0])), [2]);
    let has = |h| {
        spec(Filter {
            has_gps: Some(h),
            ..Default::default()
        })
    };
    assert_eq!(ids(&cat, has(true)), [1, 2, 3, 4]);
    assert_eq!(ids(&cat, has(false)), [5]);
    let mut both = bbox([-180.0, -90.0, 180.0, 90.0]);
    both.filter.rating_min = Some(3);
    assert_eq!(ids(&cat, both), [2, 3]);
}

#[test]
fn place_names_join_text_search_and_photo_info() {
    let (_d, cat) = located();
    let cat = cat.lock().unwrap();
    let text = |t: &str| {
        spec(Filter {
            text: Some(t.into()),
            ..Default::default()
        })
    };
    assert_eq!(ids(&cat, text("NORWAY")), [1]);
    assert_eq!(ids(&cat, text("oslo")), [1]);
    assert_eq!(ids(&cat, text("japan")), [2]);
    assert_eq!(ids(&cat, text("samoa")), [4]);
    let p = cat.photo(3).unwrap().unwrap().place.unwrap();
    assert_eq!((p.country.as_str(), p.cc.as_str()), ("Fiji", "FJ"));
    assert_eq!(cat.photo(5).unwrap().unwrap().place, None);
}

#[test]
fn backfill_fills_new_and_moved_locations_only() {
    let (_d, cat) = located();
    let c = cat.lock().unwrap();
    assert_eq!(c.index.geo.lat[0] as f64, OSLO.0 as f32 as f64);
    c.conn
        .execute(
            "UPDATE photos SET gps_lat = ?1, gps_lon = ?2 WHERE id = 1",
            params![BERGEN.0, BERGEN.1],
        )
        .unwrap();
    c.conn
        .execute(
            "UPDATE photos SET gps_lat = 0, gps_lon = -150 WHERE id = 5",
            [],
        )
        .unwrap();
    assert_eq!(city(&c, 1), None, "a moved location loses its place");
    assert_eq!(city(&c, 2).as_deref(), Some("Tokyo"));
    drop(c);
    assert_eq!(fill_places(&cat).unwrap(), 2);
    assert_eq!(fill_places(&cat).unwrap(), 0, "no city near is remembered");
    let c = cat.lock().unwrap();
    assert_eq!(city(&c, 1).as_deref(), Some("Bergen"));
    assert_eq!(city(&c, 5), None);
    assert_eq!(ids(&c, bbox([0.0, 55.0, 8.0, 65.0])), [1]);
    assert_eq!(ids(&c, bbox([-151.0, -1.0, -149.0, 1.0])), [5]);
}

#[test]
fn manual_placement_undoes_and_redoes() {
    let (_d, cat) = located();
    let mut c = cat.into_inner().unwrap();
    c.set_marks(&[5], &MarkChange::default()).unwrap();
    let placed = c.place_photos(&[1, 5, 99], Some(BERGEN)).unwrap();
    assert_eq!(placed.len(), 2);
    assert_eq!(placed[1].place.as_ref().unwrap().city, "Bergen");
    assert_eq!(ids(&c, bbox([0.0, 55.0, 8.0, 65.0])), [1, 5]);
    assert_eq!(city(&c, 5).as_deref(), Some("Bergen"));

    let u = c.undo().unwrap().unwrap();
    assert_eq!(u.kind(), "gps");
    let history::Undone::Gps(back) = u else {
        panic!("not a gps undo")
    };
    assert_eq!((back[0].lat, back[0].lon), (Some(OSLO.0), Some(OSLO.1)));
    assert_eq!((back[1].lat, back[1].place.as_ref()), (None, None));
    assert_eq!(city(&c, 1).as_deref(), Some("Oslo"));
    assert_eq!(city(&c, 5), None);
    assert_eq!(ids(&c, bbox([0.0, 55.0, 8.0, 65.0])), Vec::<u32>::new());
    assert_eq!(c.undo().unwrap().unwrap().kind(), "marks");
    c.redo().unwrap();
    assert_eq!(c.redo().unwrap().unwrap().kind(), "gps");
    assert_eq!(ids(&c, bbox([0.0, 55.0, 8.0, 65.0])), [1, 5]);

    c.place_photos(&[1], None).unwrap();
    assert_eq!(city(&c, 1), None);
    assert_eq!(c.photo(1).unwrap().unwrap().gps_lat, None);
    assert!(!c.index.geo.has(0));
    c.undo().unwrap();
    assert_eq!(city(&c, 1).as_deref(), Some("Bergen"));
    c.reload_index().unwrap();
    assert_eq!(ids(&c, bbox([0.0, 55.0, 8.0, 65.0])), [1, 5]);
    let err = c.place_photos(&[1], Some((91.0, 0.0))).unwrap_err();
    assert!(err.downcast_ref::<Refused>().is_some());
    let wrapped = c.place_photos(&[2], Some((35.0, 500.0))).unwrap();
    assert_eq!(wrapped[0].lon, Some(140.0));
}

#[test]
fn clusters_count_at_several_zooms() {
    let (_d, cat) = located();
    let mut c = cat.into_inner().unwrap();
    let base = 100;
    for i in 0..15u32 {
        let (lat, lon) = if i < 10 { OSLO } else { BERGEN };
        let jitter = i as f64 * 0.0005;
        c.conn
            .execute(
                "INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format,
                     capture_time, rating, added_time, gps_lat, gps_lon)
                 VALUES (?1, 1, 'x.jpg' || ?1, 1, 0, 'jpeg', ?1, ?2, 0, ?3, ?4)",
                params![base + i, (i == 12) as u8 * 5, lat + jitter, lon + jitter],
            )
            .unwrap();
    }
    c.reload_index().unwrap();
    let world = [-180.0, -85.0, 180.0, 85.0];
    let all = Filter::default();
    let counts = |z: f64, b: [f64; 4]| {
        let mut v: Vec<u32> = clusters(&c.index, &all, z, b)
            .clusters
            .iter()
            .map(|k| k.count)
            .collect();
        v.sort_unstable();
        v
    };
    let z0 = clusters(&c.index, &all, 0.0, world);
    assert_eq!((z0.total, z0.unplaced), (19, 1));
    assert_eq!(z0.clusters.iter().map(|k| k.count).sum::<u32>(), 19);
    assert_eq!(counts(3.0, world), [1, 1, 1, 16]);
    assert_eq!(counts(8.0, world), [1, 1, 1, 5, 11]);
    let near = [4.0, 58.0, 12.0, 62.0];
    assert_eq!(counts(8.0, near), [5, 11]);
    assert_eq!(counts(18.0, near).iter().sum::<u32>(), 16);
    assert!(counts(18.0, near).len() > 10);
    let bergen = clusters(&c.index, &all, 8.0, [5.0, 60.0, 6.0, 61.0]).clusters;
    assert_eq!(
        (bergen[0].count, bergen[0].sample, bergen[0].id),
        (5, 112, None)
    );
    assert!((bergen[0].lat - (BERGEN.0 + 0.006)).abs() < 0.01);
    let tokyo = clusters(&c.index, &all, 8.0, [139.0, 35.0, 140.0, 36.0]).clusters;
    assert_eq!((tokyo.len(), tokyo[0].id, tokyo[0].sample), (1, Some(2), 2));
    let pacific = clusters(&c.index, &all, 3.0, [170.0, -30.0, -160.0, 0.0]);
    assert_eq!(pacific.clusters.len(), 2, "no merge across 180°");
    let picks = Filter {
        rating_min: Some(5),
        ..Default::default()
    };
    let five = clusters(&c.index, &picks, 0.0, world);
    assert_eq!((five.total, five.unplaced), (2, 0));
}

#[test]
fn drag_during_reload_stays() {
    let (_d, cat) = located();
    let mut c = cat.into_inner().unwrap();
    let seen = c.index.geo.edits();
    let fresh = index::PhotoIndex::load(&c.conn).unwrap();
    c.place_photos(&[5], Some(BERGEN)).unwrap();
    c.swap_index(fresh, seen).unwrap();
    let west_norway = bbox([5.0, 60.0, 6.0, 61.0]);
    assert_eq!(
        ids(&c, west_norway.clone()),
        [5],
        "a drag during a reload stays"
    );
    let seen = c.index.geo.edits();
    let fresh = index::PhotoIndex::load(&c.conn).unwrap();
    c.swap_index(fresh, seen).unwrap();
    assert_eq!(ids(&c, west_norway), [5]);
    assert_eq!(ids(&c, bbox([0.0, 55.0, 12.0, 65.0])), [1, 5]);
}
