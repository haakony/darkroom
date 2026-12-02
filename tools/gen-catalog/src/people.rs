//! Synthetic faces for scale tests: a quarter of the photos show one or two of a few
//! thousand people, each person's embeddings scattered around their own direction.

use anyhow::Result;
use nr_catalog::Catalog;
use nr_catalog::view::{Filter, ViewSpec};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rusqlite::params;
use std::time::Instant;

const PEOPLE: usize = 3000;
const DIM: usize = 128;

fn unit(v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.into_iter().map(|x| x / n).collect()
}

fn gauss(rng: &mut StdRng) -> f32 {
    let (u, v): (f32, f32) = (rng.random_range(1e-6..1.0), rng.random_range(0.0..1.0));
    (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
}

/// A face of `base`'s person: same-person pairs land near cosine 0.6, as SFace's do.
fn near(rng: &mut StdRng, base: &[f32]) -> Vec<f32> {
    unit(base.iter().map(|b| b + 0.072 * gauss(rng)).collect())
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn bases(rng: &mut StdRng) -> Vec<Vec<f32>> {
    (0..PEOPLE)
        .map(|_| unit((0..DIM).map(|_| gauss(rng)).collect()))
        .collect()
}

/// Person index for a face: a few people are on many photos, most on a handful.
fn pick(rng: &mut StdRng) -> usize {
    let u: f64 = rng.random_range(0.0..1.0);
    ((PEOPLE as f64).powf(u) - 1.0) as usize
}

pub fn make(cat: &mut Catalog) -> Result<()> {
    let t = Instant::now();
    let mut rng = StdRng::seed_from_u64(11);
    let bases = bases(&mut rng);
    let ids = cat.index.ids.clone();
    let tx = cat.conn.transaction()?;
    for p in 0..PEOPLE {
        let name = (p < 50).then(|| format!("Person {p}"));
        tx.execute(
            "INSERT INTO people (id, name, created) VALUES (?1, ?2, 0)",
            params![p as u32 + 1, name],
        )?;
    }
    let mut sums = vec![vec![0f32; DIM]; PEOPLE];
    let mut ins = tx.prepare(
        "INSERT INTO faces (photo_id, x, y, w, h, score, landmarks, embedding, person_id, state)
         VALUES (?1, ?2, 0.3, 0.1, 0.15, 0.9, ?3, ?4, ?5, ?6)",
    )?;
    let mut done =
        tx.prepare("INSERT INTO faces_done (photo_id, stamp, found) VALUES (?1, '', ?2)")?;
    let lm = blob(&[0.5; 10]);
    let mut n = 0;
    for &id in &ids {
        let k = if rng.random_range(0..4) == 0 {
            rng.random_range(1..3)
        } else {
            0
        };
        for i in 0..k {
            let p = pick(&mut rng);
            let e = near(&mut rng, &bases[p]);
            sums[p].iter_mut().zip(&e).for_each(|(s, x)| *s += x);
            let state = if p < 50 { "confirmed" } else { "auto" };
            ins.execute(params![
                id,
                0.2 + 0.4 * i as f32,
                lm,
                blob(&e),
                p as u32 + 1,
                state
            ])?;
            n += 1;
        }
        done.execute(params![id, k])?;
    }
    drop((ins, done));
    for (p, s) in sums.iter().enumerate() {
        tx.execute(
            "UPDATE people SET sum = ?2, cover_face = (SELECT MIN(id) FROM faces WHERE person_id = ?1),
                 count = (SELECT COUNT(*) FROM faces WHERE person_id = ?1),
                 confirmed = (SELECT COUNT(*) FROM faces WHERE person_id = ?1 AND state = 'confirmed')
             WHERE id = ?1",
            params![p as u32 + 1, blob(s)],
        )?;
    }
    tx.execute(
        "DELETE FROM people WHERE id NOT IN (SELECT person_id FROM faces)",
        [],
    )?;
    tx.commit()?;
    cat.reload_index()?;
    println!(
        "made {n} faces of {PEOPLE} people in {:.1}s",
        t.elapsed().as_secs_f64()
    );
    Ok(())
}

pub fn bench(cat: &mut Catalog, time: impl Fn(&Catalog, &str, &ViewSpec)) -> Result<()> {
    let biggest: Option<u32> = cat
        .conn
        .query_row(
            "SELECT person_id FROM faces GROUP BY person_id ORDER BY COUNT(*) DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();
    let Some(big) = biggest else {
        println!("(no faces: run `gen-catalog people <dir>` for people timings)");
        return Ok(());
    };
    let t = Instant::now();
    let ix = nr_catalog::people::PeopleIndex::load(&cat.conn)?;
    println!("people index load:   {:>8.1} ms", super::ms(t));
    drop(ix);
    let person = |p| ViewSpec {
        filter: Filter {
            person: Some(p),
            ..Default::default()
        },
        ..Default::default()
    };
    time(cat, "person, biggest", &person(big));
    time(cat, "person, a small one", &person(2000));
    let both = ViewSpec {
        filter: Filter {
            person: Some(big),
            rating_min: Some(3),
            ..Default::default()
        },
        ..Default::default()
    };
    time(cat, "person + rating >= 3", &both);
    let t = Instant::now();
    let list = cat.people(2)?;
    println!(
        "people list:         {:>8.1} ms ({} entries)",
        super::ms(t),
        list.len()
    );
    let photo = cat.index.ids[cat.index.ids.len() / 2];
    let t = Instant::now();
    let info = cat.photo(photo)?.map(|p| p.people.len());
    println!(
        "photo info:          {:>8.1} ms ({info:?} people)",
        super::ms(t)
    );
    // A batch of new faces of known people, as the pass would add them.
    let mut rng = StdRng::seed_from_u64(12);
    let bases = bases(&mut StdRng::seed_from_u64(11));
    let lm = blob(&[0.5; 10]);
    for i in 0..512u32 {
        let p = pick(&mut rng);
        let e = near(&mut rng, &bases[p]);
        cat.conn.execute(
            "INSERT INTO faces (photo_id, x, y, w, h, score, landmarks, embedding)
             VALUES (?1, 0.8, 0.3, 0.1, 0.15, 0.9, ?2, ?3)",
            params![cat.index.ids[i as usize * 7], lm, blob(&e)],
        )?;
    }
    let t = Instant::now();
    let s = cat.cluster_faces()?;
    println!("group one batch:     {:>8.1} ms ({s:?})", super::ms(t));
    let unnamed = list
        .iter()
        .find(|p| p.name.is_none())
        .map(|p| (p.id, p.count));
    if let Some((id, count)) = unnamed {
        let t = Instant::now();
        cat.rename_person(id, "Benchmark name")?;
        println!(
            "name a group:        {:>8.1} ms ({count} faces)",
            super::ms(t)
        );
        let t = Instant::now();
        cat.undo()?;
        println!("undo the naming:     {:>8.1} ms", super::ms(t));
    }
    Ok(())
}
