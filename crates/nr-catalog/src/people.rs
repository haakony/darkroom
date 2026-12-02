//! Faces and people (M6): face boxes with SFace embeddings found by the background pass,
//! grouped into unnamed groups, then named, merged, moved and rejected by the user.

mod cluster;
mod grouping;
mod list;
mod ops;
mod store;
mod undo;

pub use cluster::{JOIN, SUGGEST};
pub use grouping::{BATCH, ClusterStats};
pub use list::{FaceOut, PersonOut, Suggestion};
pub use ops::{PeopleChanged, RejectReason};
pub use store::NewFace;
pub(crate) use undo::apply as apply_op;

use crate::index::PhotoIndex;
use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashMap;

/// A named person on a photo, for `PhotoInfo.people`.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PhotoPerson {
    pub id: u32,
    pub name: String,
}

/// Which photos each person or group appears on, so `Filter.person` is a lookup.
#[derive(Clone, Debug, Default)]
pub struct PeopleIndex {
    /// Person id to the sorted ids of master photos with one of their faces.
    photos: HashMap<u32, Vec<u32>>,
    /// Master photo id to its virtual copies, which show the same people.
    copies: HashMap<u32, Vec<u32>>,
}

impl PeopleIndex {
    pub fn load(conn: &Connection) -> Result<PeopleIndex> {
        let mut ix = PeopleIndex::default();
        let mut stmt = conn.prepare(
            "SELECT person_id, photo_id FROM faces
             WHERE person_id IS NOT NULL AND state != 'rejected'",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            ix.photos.entry(r.get(0)?).or_default().push(r.get(1)?);
        }
        ix.photos.values_mut().for_each(|v| {
            v.sort_unstable();
            v.dedup();
        });
        let mut stmt =
            conn.prepare("SELECT master_id, id FROM photos WHERE master_id IS NOT NULL")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            ix.copies.entry(r.get(0)?).or_default().push(r.get(1)?);
        }
        Ok(ix)
    }

    /// Re-reads the photos of the given people from the catalog.
    pub fn reload(&mut self, conn: &Connection, people: &[u32]) -> Result<()> {
        let mut stmt = conn.prepare_cached(
            "SELECT DISTINCT photo_id FROM faces
             WHERE person_id = ?1 AND state != 'rejected' ORDER BY photo_id",
        )?;
        for &p in people {
            let ids: Vec<u32> = stmt
                .query_map([p], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            match ids.is_empty() {
                true => self.photos.remove(&p),
                false => self.photos.insert(p, ids),
            };
        }
        Ok(())
    }

    pub fn add_copy(&mut self, master: u32, copy: u32) {
        self.copies.entry(master).or_default().push(copy);
    }

    /// Photos (with their virtual copies) showing `person`.
    pub fn photos_of(&self, person: u32) -> impl Iterator<Item = u32> + '_ {
        let masters = self.photos.get(&person).map_or(&[][..], |v| v.as_slice());
        masters.iter().flat_map(move |&id| {
            let copies = self.copies.get(&id).map_or(&[][..], |v| v.as_slice());
            std::iter::once(id).chain(copies.iter().copied())
        })
    }

    /// One flag per row of `ix`: whether the photo shows `person`.
    pub fn mask(&self, ix: &PhotoIndex, person: u32) -> Vec<bool> {
        let rows = self
            .photos_of(person)
            .filter_map(|id| ix.row_of.get(&id).copied());
        crate::org::rows_mask(ix.ids.len(), rows)
    }
}

pub(crate) fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub(crate) fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
