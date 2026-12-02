//! Runs grouping against the catalog: loads the unnamed groups (sums and counts, not
//! their faces), places a batch of loose faces, and writes the result back.

use super::cluster::{Group, Loose, assign, merge, root};
use super::{floats, store::refresh};
use crate::Catalog;
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Loose faces grouped per call, so the catalog lock is held briefly.
pub const BATCH: usize = 256;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ClusterStats {
    /// Loose faces placed in a group (new or existing).
    pub assigned: u32,
    pub created: u32,
    pub merged: u32,
    /// More loose faces are waiting for another call.
    pub more: bool,
}

/// Unnamed groups with member counts, whether the user placed a face, and rejections.
fn load_groups(tx: &Transaction) -> Result<Vec<Group>> {
    let mut groups: Vec<Group> = Vec::new();
    let mut at: HashMap<u32, usize> = HashMap::new();
    let mut stmt = tx.prepare(
        "SELECT id, sum, count, confirmed > 0 FROM people
         WHERE name IS NULL AND sum IS NOT NULL AND count > 0",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        at.insert(r.get(0)?, groups.len());
        groups.push(Group {
            id: Some(r.get(0)?),
            sum: floats(r.get_ref(1)?.as_blob()?),
            n: r.get(2)?,
            pinned: r.get(3)?,
            ..Default::default()
        });
    }
    let mut stmt = tx.prepare(
        "SELECT person_id, not_person FROM faces
         WHERE not_person IS NOT NULL AND person_id IS NOT NULL",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        if let Some(&i) = at.get(&r.get::<_, u32>(0)?) {
            groups[i].banned.insert(r.get(1)?);
        }
    }
    Ok(groups)
}

fn load_loose(tx: &Transaction) -> Result<Vec<Loose>> {
    let mut stmt = tx.prepare(
        "SELECT id, photo_id, embedding, not_person FROM faces
         WHERE person_id IS NULL AND state = 'auto' ORDER BY id LIMIT ?1",
    )?;
    let mut loose: Vec<Loose> = stmt
        .query_map([BATCH as i64 + 1], |r| {
            Ok(Loose {
                id: r.get(0)?,
                photo: r.get(1)?,
                emb: floats(r.get_ref(2)?.as_blob()?),
                not_person: r.get(3)?,
                taken: HashSet::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut taken = tx.prepare_cached(
        "SELECT person_id FROM faces WHERE photo_id = ?1 AND person_id IS NOT NULL",
    )?;
    for f in &mut loose {
        f.taken = taken
            .query_map([f.photo], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(loose)
}

/// Whether two groups share a photo, counting faces placed in this run and stored ones.
fn overlap(tx: &Transaction, a: &Group, b: &Group) -> bool {
    let has = |person: u32, photo: u32| -> bool {
        let sql = "SELECT 1 FROM faces WHERE person_id = ?1 AND photo_id = ?2";
        let hit = tx.query_row(sql, params![person, photo], |_| Ok(()));
        hit.optional().map_or(true, |h| h.is_some())
    };
    let stored = |x: u32, y: u32| -> bool {
        let sql = "SELECT 1 FROM faces a JOIN faces b ON b.photo_id = a.photo_id
                   WHERE a.person_id = ?1 AND b.person_id = ?2 LIMIT 1";
        let hit = tx.query_row(sql, params![x, y], |_| Ok(()));
        hit.optional().map_or(true, |h| h.is_some())
    };
    !a.photos.is_disjoint(&b.photos)
        || a.id.is_some_and(|x| b.photos.iter().any(|&p| has(x, p)))
        || b.id.is_some_and(|y| a.photos.iter().any(|&p| has(y, p)))
        || matches!((a.id, b.id), (Some(x), Some(y)) if stored(x, y))
}

impl Catalog {
    /// Groups up to `BATCH` loose faces; call again while `more` is set.
    pub fn cluster_faces(&mut self) -> Result<ClusterStats> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let loose = load_loose(&tx)?;
        let more = loose.len() > BATCH;
        let loose = &loose[..loose.len().min(BATCH)];
        if loose.is_empty() {
            return Ok(ClusterStats::default());
        }
        let mut groups = load_groups(&tx)?;
        let placed = assign(&mut groups, loose);
        let merged = merge(&mut groups, |a, b| overlap(&tx, a, b));
        let mut stats = ClusterStats {
            assigned: loose.len() as u32,
            merged,
            more,
            ..Default::default()
        };
        for g in groups
            .iter_mut()
            .filter(|g| g.id.is_none() && g.into.is_none())
        {
            tx.execute(
                "INSERT INTO people (name, created) VALUES (NULL, ?1)",
                [crate::now()],
            )?;
            g.id = Some(tx.last_insert_rowid() as u32);
            stats.created += 1;
        }
        let mut touched = BTreeSet::new();
        for (i, g) in groups.iter().enumerate() {
            let to = groups[root(&groups, i)].id.expect("live groups have ids");
            if let Some(from) = g.id.filter(|&f| f != to) {
                tx.execute(
                    "UPDATE faces SET person_id = ?2 WHERE person_id = ?1",
                    params![from, to],
                )?;
                touched.insert(from);
            }
            if g.touched {
                touched.insert(to);
            }
        }
        let mut set = tx.prepare("UPDATE faces SET person_id = ?2 WHERE id = ?1")?;
        for (f, &g) in loose.iter().zip(&placed) {
            set.execute(params![f.id, groups[root(&groups, g)].id])?;
        }
        drop(set);
        refresh(&tx, &touched)?;
        tx.commit()?;
        let touched: Vec<u32> = touched.into_iter().collect();
        self.index.people.reload(&self.conn, &touched)?;
        Ok(stats)
    }
}
