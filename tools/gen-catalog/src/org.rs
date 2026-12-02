//! Keywords, albums and stacks for synthetic catalogs, and their timings.

use anyhow::Result;
use nr_catalog::{
    Catalog, KeywordRef,
    albums::AlbumKind,
    index::{Flag, PhotoIndex},
    stacks::AutoBy,
    view::{Extra, Filter, KeywordsMode, SortKey, ViewSpec},
};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rusqlite::params;
use serde_json::json;
use std::time::Instant;

const COUNTRIES: &[&str] = &[
    "Norway", "Iceland", "Japan", "Italy", "Peru", "Kenya", "Canada", "Chile", "Spain", "Nepal",
];

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// Tags every photo (a city per event folder, some subjects and people), makes a few
/// albums and stacks the bursts.
pub fn make(cat: &mut Catalog) -> Result<()> {
    let t = Instant::now();
    let mut rng = StdRng::seed_from_u64(11);
    let mut cities = Vec::new();
    for c in COUNTRIES {
        for i in 1..=10 {
            cities.push(cat.create_keyword(&format!("places/{c}/{c} city {i}"))?);
        }
    }
    let subjects: Vec<u32> = (1..=40)
        .map(|i| cat.create_keyword(&format!("subjects/subject {i}")))
        .collect::<Result<_>>()?;
    let people: Vec<u32> = (1..=200)
        .map(|i| cat.create_keyword(&format!("people/person {i}")))
        .collect::<Result<_>>()?;
    let photos: Vec<(u32, u32)> = cat
        .conn
        .prepare("SELECT id, folder_id FROM photos ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let tx = cat.conn.transaction()?;
    let mut ins = tx.prepare("INSERT OR IGNORE INTO photo_keywords VALUES (?1, ?2)")?;
    let mut n = 0u64;
    for &(id, folder) in &photos {
        let mut tag = |k: u32| -> Result<()> {
            n += ins.execute(params![id, k])? as u64;
            Ok(())
        };
        tag(cities[(folder as usize * 7919) % cities.len()])?;
        for _ in 0..rng.random_range(0..3) {
            let i = (rng.random_range(0.0f64..1.0).powi(2) * subjects.len() as f64) as usize;
            tag(subjects[i])?;
        }
        if rng.random_range(0..10) < 3 {
            tag(people[rng.random_range(0..people.len())])?;
        }
    }
    drop(ins);
    tx.commit()?;
    cat.reload_index()?;
    println!(
        "tagged {n} photo keywords in {:.1}s",
        t.elapsed().as_secs_f64()
    );

    let t = Instant::now();
    let ids: Vec<u32> = photos.iter().map(|p| p.0).collect();
    let set = cat.create_album("Portfolio", AlbumKind::Set, None, None)?;
    for (name, size) in [("Prints", 1_000), ("Family", 20_000), ("Travel", 100_000)] {
        let a = cat.create_album(name, AlbumKind::Manual, Some(set), None)?;
        let pick: Vec<u32> = (0..size)
            .map(|_| ids[rng.random_range(0..ids.len())])
            .collect();
        cat.album_photos(a, &pick, &[], None)?;
    }
    let norway = cat
        .index
        .keywords
        .find(None, "places")
        .and_then(|p| cat.index.keywords.find(Some(p), "Norway"));
    let spec = json!({"keywords": [norway], "flags": ["pick"]});
    cat.create_album("Norway picks", AlbumKind::Smart, None, Some(spec))?;
    let spec = json!({"rating_min": 5});
    cat.create_album("Five stars", AlbumKind::Smart, None, Some(spec))?;
    println!("albums in {:.1}s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let made = cat.auto_stack(&ids, AutoBy::Burst)?;
    println!(
        "auto-stacked {} bursts in {:.1}s",
        made.len(),
        t.elapsed().as_secs_f64()
    );
    Ok(())
}

fn find(cat: &Catalog, path: &[&str]) -> u32 {
    let mut at = None;
    for p in path {
        at = cat.index.keywords.find(at, p);
    }
    at.expect("keyword from gen-catalog make")
}

fn album(cat: &Catalog, name: &str) -> u32 {
    let a = cat.albums().into_iter().find(|a| a.name == name);
    a.expect("album from gen-catalog make").id
}

pub fn bench(cat: &mut Catalog, time: impl Fn(&Catalog, &str, &ViewSpec)) -> Result<()> {
    if cat.index.keywords.nodes.is_empty() {
        println!("(no keywords: run `gen-catalog org <dir>` for keyword, album and stack timings)");
        return Ok(());
    }
    let f = |filter: Filter| ViewSpec {
        filter,
        ..Default::default()
    };
    let kw = |ids: Vec<u32>, mode| {
        f(Filter {
            keywords: Some(ids),
            keywords_mode: mode,
            ..Default::default()
        })
    };
    let (any, all) = (KeywordsMode::Any, KeywordsMode::All);
    let city = find(cat, &["places", "Norway", "Norway city 3"]);
    let places = find(cat, &["places"]);
    let norway = find(cat, &["places", "Norway"]);
    let person = find(cat, &["people", "person 7"]);
    let s1 = find(cat, &["subjects", "subject 1"]);
    let s2 = find(cat, &["subjects", "subject 2"]);
    let in_album = |name: &str, sort| ViewSpec {
        filter: Filter {
            album: Some(album(cat, name)),
            ..Default::default()
        },
        sort,
        ..Default::default()
    };
    let cases = vec![
        ("kw one city", kw(vec![city], any)),
        ("kw country subtree", kw(vec![norway], any)),
        ("kw places (all)", kw(vec![places], any)),
        ("kw one person", kw(vec![person], any)),
        ("kw 2 subjects all", kw(vec![s1, s2], all)),
        ("kw city + rating>=3", {
            let mut v = kw(vec![norway], any);
            v.filter.rating_min = Some(3);
            v
        }),
        (
            "text keyword",
            f(Filter {
                text: Some("city 3".into()),
                ..Default::default()
            }),
        ),
        ("album 100k by time", in_album("Travel", SortKey::Time)),
        ("album 100k own order", in_album("Travel", SortKey::Album)),
        ("set of 3 albums", in_album("Portfolio", SortKey::Time)),
        ("smart five stars", in_album("Five stars", SortKey::Time)),
        (
            "smart norway picks",
            in_album("Norway picks", SortKey::Time),
        ),
        (
            "collapse stacks",
            ViewSpec {
                filter: Filter {
                    collapse_stacks: true,
                    ..Default::default()
                },
                extras: vec![Extra::Stack, Extra::Burst],
                ..Default::default()
            },
        ),
    ];
    for (name, spec) in &cases {
        time(cat, name, spec);
    }
    let ids: Vec<u32> = cat
        .index
        .ids
        .iter()
        .copied()
        .step_by(997)
        .take(1000)
        .collect();
    let t = Instant::now();
    cat.tag_photos(&ids, &[KeywordRef::Path("bench/tagged".into())], &[])?;
    println!("tag 1000 photos:     {:>8.1} ms", ms(t));
    let t = Instant::now();
    cat.undo()?;
    println!("undo that:           {:>8.1} ms", ms(t));
    let travel = album(cat, "Travel");
    let t = Instant::now();
    cat.album_photos(travel, &ids, &[], None)?;
    println!("add 1000 to album:   {:>8.1} ms", ms(t));
    cat.undo()?;
    let t = Instant::now();
    let n = cat.albums().len();
    println!("list albums+counts:  {:>8.1} ms ({n} albums)", ms(t));
    let t = Instant::now();
    let n = cat.keywords().len();
    println!("list keywords:       {:>8.1} ms ({n} keywords)", ms(t));
    let t = Instant::now();
    let mut fresh = PhotoIndex::load(&cat.conn)?;
    let load = ms(t);
    let t = Instant::now();
    fresh.carry_marks(&cat.index);
    println!("reload {load:.0} ms, carry: {:>8.1} ms", ms(t));
    let picks = cat.view(&f(Filter {
        flags: Some(vec![Flag::Pick]),
        ..Default::default()
    }));
    let t = Instant::now();
    cat.auto_stack(&picks.ids, AutoBy::Pair)?;
    println!("auto pair over {} picks: {:.1} ms", picks.ids.len(), ms(t));
    Ok(())
}
