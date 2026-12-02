//! Albums in memory: sets that hold albums, manual albums with an order, and smart albums
//! whose spec is a view `Filter`, so the view can filter and sort by them without SQL.

use crate::index::PhotoIndex;
use crate::org::{GONE, MAX_DEPTH, RowLookup, rows_mask};
use crate::view::Filter;
use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlbumKind {
    Set,
    Manual,
    Smart,
}

impl AlbumKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AlbumKind::Set => "set",
            AlbumKind::Manual => "manual",
            AlbumKind::Smart => "smart",
        }
    }

    fn from_db(s: &str) -> AlbumKind {
        match s {
            "set" => AlbumKind::Set,
            "smart" => AlbumKind::Smart,
            _ => AlbumKind::Manual,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Album {
    pub parent: Option<u32>,
    pub name: String,
    pub kind: AlbumKind,
    /// A smart album's spec as stored, and parsed.
    pub spec: Option<serde_json::Value>,
    pub filter: Filter,
    pub created: i64,
}

#[derive(Clone, Default)]
pub struct AlbumIndex {
    pub albums: HashMap<u32, Album>,
    /// Per manual album: (position, row), sorted by position.
    pub members: HashMap<u32, Vec<(f64, u32)>>,
}

impl AlbumIndex {
    pub fn load(conn: &Connection, rows: &RowLookup) -> Result<AlbumIndex> {
        let mut ix = AlbumIndex::default();
        let mut stmt =
            conn.prepare("SELECT id, parent_id, name, kind, spec, created FROM albums")?;
        let mut q = stmt.query([])?;
        while let Some(r) = q.next()? {
            let spec: Option<serde_json::Value> = r
                .get::<_, Option<String>>(4)?
                .and_then(|s| serde_json::from_str(&s).ok());
            let a = Album {
                parent: r.get(1)?,
                name: r.get(2)?,
                kind: AlbumKind::from_db(r.get_ref(3)?.as_str()?),
                filter: parse_spec(spec.as_ref()),
                spec,
                created: r.get(5)?,
            };
            ix.albums.insert(r.get(0)?, a);
        }
        let mut stmt = conn.prepare(
            "SELECT album_id, photo_id, position FROM album_photos ORDER BY album_id, position",
        )?;
        let mut q = stmt.query([])?;
        while let Some(r) = q.next()? {
            if let Some(row) = rows.get(r.get(1)?) {
                ix.members
                    .entry(r.get(0)?)
                    .or_default()
                    .push((r.get(2)?, row));
            }
        }
        Ok(ix)
    }

    pub(crate) fn remap(&self, map: &[u32]) -> AlbumIndex {
        let members = self
            .members
            .iter()
            .map(|(&a, list)| {
                let l = list
                    .iter()
                    .map(|&(p, r)| (p, map[r as usize]))
                    .filter(|&(_, r)| r != GONE)
                    .collect();
                (a, l)
            })
            .collect();
        AlbumIndex {
            albums: self.albums.clone(),
            members,
        }
    }

    /// `id` and every album below it, parents before children.
    pub fn subtree(&self, id: u32) -> Vec<u32> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            let p = out[i];
            out.extend(
                self.albums
                    .iter()
                    .filter(|(c, a)| a.parent == Some(p) && !out.contains(c))
                    .map(|(&c, _)| c)
                    .collect::<Vec<_>>(),
            );
            i += 1;
        }
        out
    }

    /// Rows in album `id`: a manual album's photos, a smart album's matches, or for a set
    /// everything in the albums below it.
    pub fn mask(&self, ix: &PhotoIndex, id: u32, depth: u8) -> Vec<bool> {
        let n = ix.ids.len();
        let Some(a) = self.albums.get(&id).filter(|_| depth < MAX_DEPTH) else {
            return vec![false; n];
        };
        match a.kind {
            AlbumKind::Manual => rows_mask(n, self.rows(id)),
            AlbumKind::Smart => crate::view::matching(ix, &a.filter, depth + 1),
            AlbumKind::Set => {
                let mut out = vec![false; n];
                for (&c, _) in self.albums.iter().filter(|(_, c)| c.parent == Some(id)) {
                    let m = self.mask(ix, c, depth);
                    out.iter_mut().zip(m).for_each(|(o, b)| *o |= b);
                }
                out
            }
        }
    }

    /// A manual album's rows in album order.
    pub fn rows(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        self.members.get(&id).into_iter().flatten().map(|&(_, r)| r)
    }

    /// Photos in album `id`, counted live for smart albums and sets.
    pub fn count(&self, ix: &PhotoIndex, id: u32) -> usize {
        match self.albums.get(&id).map(|a| a.kind) {
            Some(AlbumKind::Manual) => self.members.get(&id).map_or(0, Vec::len),
            Some(_) => self.mask(ix, id, 0).iter().filter(|&&b| b).count(),
            None => 0,
        }
    }

    pub fn position(&self, album: u32, row: u32) -> Option<f64> {
        let list = self.members.get(&album)?;
        list.iter().find(|m| m.1 == row).map(|m| m.0)
    }

    /// Moves, adds (`Some` position) or removes (`None`) rows of a manual album.
    pub(crate) fn set_positions(&mut self, album: u32, rows: &[(u32, Option<f64>)]) {
        let touched: std::collections::HashSet<u32> = rows.iter().map(|r| r.0).collect();
        let list = self.members.entry(album).or_default();
        list.retain(|m| !touched.contains(&m.1));
        list.extend(rows.iter().filter_map(|&(r, p)| Some((p?, r))));
        list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    }
}

/// A smart album's filter; a spec that no longer parses matches like an empty filter.
pub fn parse_spec(spec: Option<&serde_json::Value>) -> Filter {
    spec.and_then(|s| serde_json::from_value(s.clone()).ok())
        .unwrap_or_default()
}

impl crate::Catalog {
    pub(crate) fn apply_positions(&mut self, album: u32, list: &[(u32, Option<f64>)]) {
        let rows: Vec<(u32, Option<f64>)> = list
            .iter()
            .filter_map(|&(id, p)| Some((*self.index.row_of.get(&id)?, p)))
            .collect();
        self.index.albums.set_positions(album, &rows);
    }

    /// Manual albums holding a photo, sorted.
    pub fn photo_albums(&self, id: u32) -> Result<Vec<u32>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT album_id FROM album_photos WHERE photo_id = ?1")?;
        let mut v = stmt
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<u32>>>()?;
        v.sort_unstable();
        Ok(v)
    }

    /// `[photo, [manual album ids]]` for each of `ids`.
    pub(crate) fn albums_of(&self, ids: &[u32]) -> Result<Vec<(u32, Vec<u32>)>> {
        ids.iter()
            .map(|&id| Ok((id, self.photo_albums(id)?)))
            .collect()
    }
}
