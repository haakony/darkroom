//! Builds synthetic catalogs for scale tests and times views against them.
//! Usage: `gen-catalog make <dir> [count]`, `gen-catalog org|geo|people|bench <dir>`.

mod filters;
mod geo;
mod org;
mod people;

use anyhow::{Context, Result, bail};
use nr_catalog::{Catalog, MarkChange, index::Flag, view};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rusqlite::params;
use std::{path::Path, time::Instant};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["make", dir] => make(Path::new(dir), 1_000_000),
        ["make", dir, n] => make(Path::new(dir), n.parse().context("count")?),
        ["org", dir] => org::make(&mut Catalog::open(Path::new(dir))?),
        ["geo", dir] => geo::make(Catalog::open(Path::new(dir))?).map(drop),
        ["people", dir] => people::make(&mut Catalog::open(Path::new(dir))?),
        ["bench", dir] => bench(Path::new(dir)),
        _ => bail!("usage: gen-catalog make|org|geo|people|bench <dir> [count]"),
    }
}

const CAMERAS: &[&str] = &[
    "Canon EOS R5",
    "Nikon Z8",
    "Sony A7 IV",
    "Fujifilm X-T5",
    "iPhone 15 Pro",
];

fn make(dir: &Path, count: u32) -> Result<()> {
    if dir.join("catalog.db").exists() {
        bail!("{} already holds a catalog", dir.display());
    }
    let started = Instant::now();
    let mut cat = Catalog::open(dir)?;
    let mut rng = StdRng::seed_from_u64(7);
    let tx = cat.conn.transaction()?;
    tx.execute("INSERT INTO roots (id, path) VALUES (1, '/synthetic')", [])?;
    let mut folder_id = 0u32;
    let mut ensure_folder =
        |tx: &rusqlite::Transaction, parent: Option<u32>, rel: &str| -> Result<u32> {
            folder_id += 1;
            tx.execute(
                "INSERT INTO folders (id, root_id, parent_id, rel_path) VALUES (?1, 1, ?2, ?3)",
                params![folder_id, parent, rel],
            )?;
            Ok(folder_id)
        };
    let mut ins = tx.prepare(
        "INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format, width, height,
             capture_time, camera, rating, flag, label, avg_color, synthetic, added_time, aspect)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 1, ?15, ?16)",
    )?;
    let start_2015 = 1_420_070_400i64;
    let years = 11;
    let per_year = count.div_ceil(years);
    let mut id = 0u32;
    for y in 0..years {
        let year = 2015 + y;
        let yid = ensure_folder(&tx, None, &year.to_string())?;
        let mut left = per_year.min(count - id);
        let (mut day, mut events) = (0i64, 0u32);
        while left > 0 {
            day += rng.random_range(0..3);
            events += 1;
            let n = rng.random_range(20..600).min(left);
            let (m, d) = month_day(day.min(364));
            let event = ensure_folder(
                &tx,
                Some(yid),
                &format!("{year}/{year}-{m:02}-{d:02} event {events}"),
            )?;
            let camera = CAMERAS[rng.random_range(0..CAMERAS.len())];
            let mut t = start_2015 + y as i64 * 365 * 86_400 + day.min(364) * 86_400 + 9 * 3600;
            let hue: f32 = rng.random_range(0.0..360.0);
            let mut burst_left = 0;
            for _ in 0..n {
                id += 1;
                if burst_left > 0 {
                    t += rng.random_range(0..2);
                    burst_left -= 1;
                } else {
                    t += rng.random_range(3..120);
                    if rng.random_range(0..10) == 0 {
                        burst_left = rng.random_range(2..9);
                    }
                }
                let aspect: f64 = match rng.random_range(0..20) {
                    0..14 => 1.5,
                    14..17 => 2.0 / 3.0,
                    17 => 4.0 / 3.0,
                    18 => 0.75,
                    _ => rng.random_range(2.2..3.2),
                };
                let (w, h) = if aspect >= 1.0 {
                    (6000, (6000.0 / aspect) as i64)
                } else {
                    ((6000.0 * aspect) as i64, 6000)
                };
                let rating = [0, 0, 0, 0, 1, 2, 3, 3, 4, 5][rng.random_range(0..10)];
                let flag = [0, 0, 0, 0, 0, 1, -1][rng.random_range(0..7)];
                let label = if rng.random_range(0..8) == 0 {
                    rng.random_range(1..6)
                } else {
                    0
                };
                let color = hsl_to_rgb(
                    hue + rng.random_range(-25.0..25.0),
                    0.45,
                    rng.random_range(0.25..0.7),
                );
                let raw = rng.random_range(0..3) == 0;
                let name = format!(
                    "{}_{:05}.{}",
                    if raw { "DSC" } else { "IMG" },
                    id % 100_000,
                    if raw { "ARW" } else { "JPG" }
                );
                ins.execute(params![
                    id,
                    event,
                    name,
                    rng.random_range(2_000_000..40_000_000i64),
                    t,
                    if raw { "raw" } else { "jpeg" },
                    w,
                    h,
                    t,
                    camera,
                    rating,
                    flag,
                    label,
                    color,
                    t + 86_400 * 3,
                    aspect
                ])?;
            }
            left -= n;
        }
    }
    drop(ins);
    tx.commit()?;
    println!(
        "made {id} photos in {:.1}s",
        started.elapsed().as_secs_f64()
    );
    cat.reload_index()?;
    org::make(&mut cat)?;
    geo::make(cat).map(drop)
}

fn bench(dir: &Path) -> Result<()> {
    let t = Instant::now();
    let mut cat = Catalog::open(dir)?;
    println!(
        "open + index load: {:>8.1} ms ({} photos)",
        ms(t),
        cat.index.ids.len()
    );
    let f = |filter| view::ViewSpec {
        filter,
        ..Default::default()
    };
    let cases: Vec<(&str, view::ViewSpec)> = vec![
        ("all, by time", view::ViewSpec::default()),
        (
            "all, by time desc",
            view::ViewSpec {
                desc: true,
                ..Default::default()
            },
        ),
        (
            "all, by name",
            view::ViewSpec {
                sort: view::SortKey::Name,
                ..Default::default()
            },
        ),
        (
            "all, by rating",
            view::ViewSpec {
                sort: view::SortKey::Rating,
                ..Default::default()
            },
        ),
        (
            "rating >= 3",
            f(view::Filter {
                rating_min: Some(3),
                ..Default::default()
            }),
        ),
        (
            "picks",
            f(view::Filter {
                flags: Some(vec![Flag::Pick]),
                ..Default::default()
            }),
        ),
        (
            "red or yellow",
            f(view::Filter {
                labels: Some(vec![1, 2]),
                ..Default::default()
            }),
        ),
        (
            "one year subtree",
            f(view::Filter {
                folder: Some(1),
                ..Default::default()
            }),
        ),
    ];
    let text = |t: &str| {
        f(view::Filter {
            text: Some(t.into()),
            ..Default::default()
        })
    };
    let mut cases = cases;
    cases.extend([
        ("text name dsc_0001", text("dsc_0001")),
        ("text common img", text("img")),
        ("text camera nikon", text("NIKON")),
        ("text folder event 7", text("event 7")),
        ("text no match", text("zzzz")),
    ]);
    for (name, spec) in &cases {
        time_view(&cat, name, spec);
    }
    org::bench(&mut cat, time_view)?;
    geo::bench(&cat, time_view);
    filters::bench(&cat, time_view);
    people::bench(&mut cat, time_view)?;
    let ids: Vec<u32> = cat.index.ids.iter().copied().take(1000).collect();
    let t = Instant::now();
    cat.set_marks(
        &ids,
        &MarkChange {
            rating: Some(2),
            ..Default::default()
        },
    )?;
    println!("rate 1000 photos:    {:>8.1} ms", ms(t));
    bench_append(&mut cat);
    Ok(())
}

/// Times adding one indexer batch to the loaded index, and a full reload for comparison.
fn bench_append(cat: &mut Catalog) {
    use nr_catalog::index::{Marks, NewRow, PhotoIndex};
    let mut rng = StdRng::seed_from_u64(9);
    let base = cat.index.ids.iter().copied().max().unwrap_or(0) + 1;
    let rows = (0..256)
        .map(|i| NewRow {
            id: base + i,
            time: Some(rng.random_range(1_420_070_400..1_770_000_000)),
            added: 1_770_000_000,
            folder: 1,
            marks: Marks::default(),
            color: 0x808080,
            aspect: 1.5,
            name: format!("NEW_{:05}.JPG", rng.random_range(0..100_000)),
            camera: Some("Sony A7 IV".into()),
        })
        .collect();
    let t = Instant::now();
    cat.index.append(rows);
    println!("append 256 photos:   {:>8.1} ms", ms(t));
    let t = Instant::now();
    let fresh = PhotoIndex::load(&cat.conn).map(|ix| ix.ids.len());
    println!("full index reload:   {:>8.1} ms ({fresh:?} photos)", ms(t));
}

/// Prints the median of seven runs of a view.
fn time_view(cat: &Catalog, name: &str, spec: &view::ViewSpec) {
    let mut times = Vec::new();
    let mut v = None;
    for _ in 0..7 {
        let t = Instant::now();
        v = Some(cat.view(spec));
        times.push(ms(t));
    }
    times.sort_by(f64::total_cmp);
    let v = v.unwrap();
    println!(
        "{name:<20} {:>8.1} ms  {:>8} photos {:>6} sections",
        times[3],
        v.ids.len(),
        v.sections.len()
    );
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn month_day(doy: i64) -> (u32, u32) {
    let (_, m, d) = view::civil_from_days(doy + 365 * 3 + 1);
    (m, d)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (to(r) << 16) | (to(g) << 8) | to(b)
}
