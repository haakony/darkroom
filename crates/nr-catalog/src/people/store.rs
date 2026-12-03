//! Face rows: what the pass saves per photo (keeping the user's choices when a changed
//! file is scanned again), and the per-person sums and covers.

use super::list::{FACE_COLS, FaceOut, face_row};
use super::{blob, floats};
use crate::Catalog;
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::{BTreeSet, HashMap};

/// A face found by the pass; box and landmarks are 0..1 of the unedited upright photo.
#[derive(Clone, Debug, PartialEq)]
pub struct NewFace {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
    pub landmarks: [f32; 10],
    pub embedding: Vec<f32>,
}

/// Faces matching an old face this well keep its id, person and state on a re-scan.
const SAME_BOX: f32 = 0.5;

fn iou(a: &FaceOut, b: &NewFace) -> f32 {
    let ix = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let iy = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if ix <= 0.0 || iy <= 0.0 {
        return 0.0;
    }
    ix * iy / (a.w * a.h + b.w * b.h - ix * iy)
}

/// Recomputes each person's embedding sum, counts and cover; deletes those left without faces.
pub(crate) fn refresh(tx: &Transaction, people: &BTreeSet<u32>) -> Result<()> {
    let mut members = tx.prepare_cached(
        "SELECT id, embedding, w * h * score, state = 'confirmed' FROM faces
         WHERE person_id = ?1 AND state != 'rejected'",
    )?;
    for &p in people {
        let mut sum = vec![0f32; 128];
        let (mut best, mut best_q, mut ids, mut confirmed) = (None, f64::MIN, Vec::new(), 0);
        let mut rows = members.query([p])?;
        while let Some(r) = rows.next()? {
            let id: u32 = r.get(0)?;
            let e = floats(r.get_ref(1)?.as_blob()?);
            sum.iter_mut().zip(&e).for_each(|(s, x)| *s += x);
            let q: f64 = r.get(2)?;
            if q > best_q {
                (best, best_q) = (Some(id), q);
            }
            ids.push(id);
            confirmed += r.get::<_, i64>(3)?;
        }
        if ids.is_empty() {
            tx.execute("DELETE FROM people WHERE id = ?1", [p])?;
            continue;
        }
        let cover: Option<u32> = tx
            .query_row("SELECT cover_face FROM people WHERE id = ?1", [p], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        let cover = cover.filter(|c| ids.contains(c)).or(best);
        tx.execute(
            "UPDATE people SET sum = ?2, cover_face = ?3, count = ?4, confirmed = ?5 WHERE id = ?1",
            params![p, blob(&sum), cover, ids.len() as i64, confirmed],
        )?;
    }
    Ok(())
}

impl Catalog {
    /// Master photos whose faces were never looked for, or whose file changed since:
    /// `(id, stamp)`, newest first. Virtual copies, missing and synthetic photos are skipped.
    pub fn faces_todo(&self) -> Result<Vec<(u32, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.file_size || ':' || p.file_mtime AS stamp FROM photos p
             LEFT JOIN faces_done d ON d.photo_id = p.id
             WHERE p.master_id IS NULL AND p.missing = 0 AND p.synthetic = 0
               AND (d.stamp IS NULL OR d.stamp != p.file_size || ':' || p.file_mtime)
             ORDER BY p.id DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Photos scanned so far and faces found (not counting rejected ones).
    pub fn faces_counts(&self) -> Result<(u64, u64)> {
        let (a, b): (i64, i64) = self.conn.query_row(
            "SELECT (SELECT COUNT(*) FROM faces_done),
                    (SELECT COUNT(*) FROM faces WHERE state != 'rejected')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((a as u64, b as u64))
    }

    /// Stores what the pass found on `photo` for the file version `stamp`; false when the
    /// photo is gone. Old faces overlapping a new one keep their id, person and state.
    pub fn save_faces(&mut self, photo: u32, stamp: &str, found: &[NewFace]) -> Result<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists = tx
            .query_row("SELECT 1 FROM photos WHERE id = ?1", [photo], |_| Ok(()))
            .optional()?;
        if exists.is_none() {
            return Ok(false);
        }
        let old: Vec<FaceOut> = tx
            .prepare(&format!(
                "SELECT {FACE_COLS} FROM faces WHERE photo_id = ?1"
            ))?
            .query_map([photo], face_row)?
            .collect::<rusqlite::Result<_>>()?;
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for (i, o) in old.iter().enumerate() {
            for (j, n) in found.iter().enumerate() {
                let v = iou(o, n);
                if v >= SAME_BOX {
                    pairs.push((v, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (mut old_to, mut new_from) = (HashMap::new(), HashMap::new());
        for (_, i, j) in pairs {
            if !old_to.contains_key(&i) && !new_from.contains_key(&j) {
                old_to.insert(i, j);
                new_from.insert(j, i);
            }
        }
        let mut touched = BTreeSet::new();
        for (i, o) in old.iter().enumerate() {
            if !old_to.contains_key(&i) {
                tx.execute("DELETE FROM faces WHERE id = ?1", [o.id])?;
            }
            touched.extend(o.person);
        }
        for (j, n) in found.iter().enumerate() {
            let (lm, emb) = (blob(&n.landmarks), blob(&n.embedding));
            match new_from.get(&j) {
                Some(&i) => tx.execute(
                    "UPDATE faces SET x = ?1, y = ?2, w = ?3, h = ?4, score = ?5, landmarks = ?6,
                         embedding = ?7 WHERE id = ?8",
                    params![n.x, n.y, n.w, n.h, n.score, lm, emb, old[i].id],
                )?,
                None => tx.execute(
                    "INSERT INTO faces (x, y, w, h, score, landmarks, embedding, photo_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![n.x, n.y, n.w, n.h, n.score, lm, emb, photo],
                )?,
            };
        }
        tx.execute(
            "INSERT INTO faces_done (photo_id, stamp, found) VALUES (?1, ?2, ?3)
             ON CONFLICT (photo_id) DO UPDATE SET stamp = ?2, found = ?3",
            params![photo, stamp, found.len() as i64],
        )?;
        refresh(&tx, &touched)?;
        tx.commit()?;
        let touched: Vec<u32> = touched.into_iter().collect();
        self.index.people.reload(&self.conn, &touched)?;
        Ok(true)
    }
}
