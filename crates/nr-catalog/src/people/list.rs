//! Read-only listings: people and groups with counts, covers and suggestions, a person's
//! faces, a photo's faces and named people.

use super::{PhotoPerson, dot, floats};
use crate::Catalog;
use anyhow::Result;
use rusqlite::OptionalExtension;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FaceOut {
    pub id: u32,
    pub photo: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
    pub person: Option<u32>,
    /// "auto" (placed by grouping), "confirmed" (placed by the user) or "rejected".
    pub state: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Suggestion {
    pub id: u32,
    pub name: String,
    pub score: f32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PersonOut {
    pub id: u32,
    pub name: Option<String>,
    pub count: u32,
    pub cover: Option<u32>,
    /// For an unnamed group: the named person it most resembles, if any.
    pub suggest: Option<Suggestion>,
}

pub(crate) const FACE_COLS: &str = "id, photo_id, x, y, w, h, score, person_id, state";

pub(crate) fn face_row(r: &rusqlite::Row) -> rusqlite::Result<FaceOut> {
    Ok(FaceOut {
        id: r.get(0)?,
        photo: r.get(1)?,
        x: r.get(2)?,
        y: r.get(3)?,
        w: r.get(4)?,
        h: r.get(5)?,
        score: r.get(6)?,
        person: r.get(7)?,
        state: r.get(8)?,
    })
}

impl Catalog {
    pub fn face(&self, id: u32) -> Result<Option<FaceOut>> {
        let sql = format!("SELECT {FACE_COLS} FROM faces WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], face_row).optional()?)
    }

    /// Faces on a photo (a virtual copy shows its master's), rejected ones left out.
    pub fn photo_faces(&self, photo: u32) -> Result<Vec<FaceOut>> {
        let sql = format!(
            "SELECT {FACE_COLS} FROM faces WHERE state != 'rejected' AND photo_id =
                 (SELECT COALESCE(master_id, id) FROM photos WHERE id = ?1) ORDER BY x"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        Ok(stmt
            .query_map([photo], face_row)?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// A person's faces, confirmed then best first; `None` when there is no such person.
    pub fn person_faces(&self, person: u32) -> Result<Option<Vec<FaceOut>>> {
        let found = self
            .conn
            .query_row("SELECT 1 FROM people WHERE id = ?1", [person], |_| Ok(()))
            .optional()?;
        if found.is_none() {
            return Ok(None);
        }
        let sql = format!(
            "SELECT {FACE_COLS} FROM faces WHERE person_id = ?1 AND state != 'rejected'
             ORDER BY state = 'confirmed' DESC, w * h * score DESC, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([person], face_row)?;
        Ok(Some(rows.collect::<rusqlite::Result<_>>()?))
    }

    /// Named people by name, then unnamed groups of at least `min` faces, largest first.
    pub fn people(&self, min: u32) -> Result<Vec<PersonOut>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, cover_face, sum, count FROM people WHERE count > 0
             ORDER BY name IS NULL, name COLLATE NOCASE, count DESC, id",
        )?;
        let mut sums: HashMap<u32, (Vec<f32>, u32)> = HashMap::new();
        let mut out = Vec::new();
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let p = PersonOut {
                id: r.get(0)?,
                name: r.get(1)?,
                cover: r.get(2)?,
                count: r.get(4)?,
                suggest: None,
            };
            if let Some(b) = r.get_ref(3)?.as_blob_or_null()? {
                sums.insert(p.id, (floats(b), p.count));
            }
            if p.name.is_some() || p.count >= min {
                out.push(p);
            }
        }
        let named: Vec<(u32, String)> = out
            .iter()
            .filter_map(|p| Some((p.id, p.name.clone()?)))
            .collect();
        for p in out.iter_mut().filter(|p| p.name.is_none()) {
            p.suggest = suggest(&sums, p.id, &named);
        }
        Ok(out)
    }

    /// Named people with a face on the photo (a virtual copy shows its master's).
    pub fn photo_people(&self, photo: u32) -> Result<Vec<PhotoPerson>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT DISTINCT p.id, p.name FROM faces f JOIN people p ON p.id = f.person_id
             WHERE f.state != 'rejected' AND p.name IS NOT NULL AND f.photo_id =
                 (SELECT COALESCE(master_id, id) FROM photos WHERE id = ?1)
             ORDER BY p.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([photo], |r| {
            Ok(PhotoPerson {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// The named person whose faces resemble group `id`'s most, by average linkage.
fn suggest(
    sums: &HashMap<u32, (Vec<f32>, u32)>,
    id: u32,
    named: &[(u32, String)],
) -> Option<Suggestion> {
    let (gs, gn) = sums.get(&id)?;
    named
        .iter()
        .filter_map(|(pid, name)| {
            let (ps, pn) = sums.get(pid)?;
            let score = dot(gs, ps) / (*gn as f32 * *pn as f32);
            (score >= super::SUGGEST).then(|| Suggestion {
                id: *pid,
                name: name.clone(),
                score,
            })
        })
        .max_by(|a, b| a.score.total_cmp(&b.score))
}
