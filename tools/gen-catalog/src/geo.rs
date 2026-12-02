//! Locations for synthetic catalogs (40% of event folders, around a few hundred real
//! cities) and the map timings: clusters at several zooms, bbox views, place fill.

use anyhow::Result;
use nr_catalog::{
    Catalog, clusters, geo_edit, places,
    view::{Filter, ViewSpec},
};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rusqlite::params;
use std::sync::Mutex;
use std::time::Instant;

const PLACES: usize = 300;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// Gives 40% of event folders a place (a few places far more often than the rest),
/// scatters their photos a few km around it, then fills place names.
pub fn make(cat: Catalog) -> Result<Catalog> {
    let t = Instant::now();
    let g = places::global();
    let mut rng = StdRng::seed_from_u64(13);
    let spots: Vec<(f64, f64)> = (0..PLACES)
        .map(|_| g.coords(rng.random_range(0..g.len())))
        .collect();
    let photos: Vec<(u32, u32)> = cat
        .conn
        .prepare("SELECT id, folder_id FROM photos ORDER BY folder_id, id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let tx = cat.conn.unchecked_transaction()?;
    let mut set = tx.prepare("UPDATE photos SET gps_lat = ?2, gps_lon = ?3 WHERE id = ?1")?;
    let (mut folder, mut centre, mut n) = (u32::MAX, None, 0u32);
    for (id, f) in photos {
        if f != folder {
            folder = f;
            centre = rng.random_bool(0.4).then(|| {
                let skew: f64 = rng.random_range(0.0..1.0);
                let (lat, lon) = spots[(skew * skew * PLACES as f64) as usize];
                let near = |v: f64, r: &mut StdRng| v + r.random_range(-0.1..0.1);
                (near(lat, &mut rng), near(lon, &mut rng))
            });
        }
        if let Some((lat, lon)) = centre {
            let jitter = |r: &mut StdRng| (0..3).map(|_| r.random_range(-0.01..0.01)).sum::<f64>();
            let lat = (lat + jitter(&mut rng)).clamp(-89.9, 89.9);
            let lon = lon + jitter(&mut rng);
            set.execute(params![id, lat, (lon + 180.0).rem_euclid(360.0) - 180.0])?;
            n += 1;
        }
    }
    drop(set);
    tx.commit()?;
    println!("located {n} photos in {:.1}s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let cat = Mutex::new(cat);
    let filled = geo_edit::fill_places(&cat)?;
    println!(
        "filled {filled} place names in {:.1}s",
        t.elapsed().as_secs_f64()
    );
    let mut cat = cat.into_inner().unwrap_or_else(|e| e.into_inner());
    cat.reload_index()?;
    Ok(cat)
}

/// Prints the median of seven cluster runs.
fn time_clusters(cat: &Catalog, name: &str, f: &Filter, z: f64, bbox: [f64; 4]) {
    let mut times = Vec::new();
    let mut out = None;
    for _ in 0..7 {
        let t = Instant::now();
        out = Some(clusters::clusters(&cat.index, f, z, bbox));
        times.push(ms(t));
    }
    times.sort_by(f64::total_cmp);
    let c = out.unwrap();
    println!(
        "{name:<26} {:>7.1} ms  {:>8} photos {:>6} clusters",
        times[3],
        c.total,
        c.clusters.len()
    );
}

pub fn bench(cat: &Catalog, time: impl Fn(&Catalog, &str, &ViewSpec)) {
    let located = cat.index.geo.lat.iter().filter(|v| !v.is_nan()).count();
    if located == 0 {
        println!("(no locations: run `gen-catalog geo <dir>` for map timings)");
        return;
    }
    let world = [-180.0, -85.0, 180.0, 85.0];
    let all = Filter::default();
    for z in [0.0, 2.0, 4.0] {
        time_clusters(cat, &format!("clusters world z{z}"), &all, z, world);
    }
    let europe = [-12.0, 35.0, 32.0, 62.0];
    time_clusters(cat, "clusters Europe z5", &all, 5.0, europe);
    let first = cat
        .index
        .geo
        .lat
        .iter()
        .position(|v| !v.is_nan())
        .unwrap_or(0);
    let (lat, lon) = (
        cat.index.geo.lat[first] as f64,
        cat.index.geo.lon[first] as f64,
    );
    let city = [lon - 0.2, lat - 0.1, lon + 0.2, lat + 0.1];
    time_clusters(cat, "clusters one city z12", &all, 12.0, city);
    time_clusters(
        cat,
        "clusters Pacific (180°) z3",
        &all,
        3.0,
        [120.0, -50.0, -120.0, 30.0],
    );
    let rated = Filter {
        rating_min: Some(3),
        ..Default::default()
    };
    time_clusters(cat, "clusters rating>=3 z2", &rated, 2.0, world);
    let text = Filter {
        text: Some("img_0".into()),
        ..Default::default()
    };
    time_clusters(cat, "clusters text img_0 z2", &text, 2.0, world);
    let v = |f: Filter| ViewSpec {
        filter: f,
        ..Default::default()
    };
    time(
        cat,
        "view has_gps",
        &v(Filter {
            has_gps: Some(true),
            ..Default::default()
        }),
    );
    time(
        cat,
        "view bbox Europe",
        &v(Filter {
            bbox: Some(europe),
            ..Default::default()
        }),
    );
    let name = cat
        .photo(cat.index.ids[0])
        .ok()
        .flatten()
        .and_then(|p| p.place);
    if let Some(p) = name {
        time(
            cat,
            "view text country",
            &v(Filter {
                text: Some(p.country),
                ..Default::default()
            }),
        );
    }
    let mut ix = nr_catalog::index::PhotoIndex::default();
    ix.ids.clone_from(&cat.index.ids);
    let t = Instant::now();
    let _ = nr_catalog::geo::load(&mut ix, &cat.conn);
    println!(
        "geo columns load:     {:>8.1} ms ({located} located)",
        ms(t)
    );
}
