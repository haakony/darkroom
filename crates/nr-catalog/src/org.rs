//! Shared pieces of keywords, albums and stacks: errors the server maps to 4xx, loading
//! and carrying their in-memory state, and the view mask they contribute.

use crate::index::PhotoIndex;
use crate::view::{Filter, KeywordsMode};
use crate::{Catalog, PhotoInfo};
use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A request the catalog will not carry out; the server answers 400 or 404 with the text.
#[derive(Debug)]
pub enum Refused {
    Invalid(String),
    NotFound(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Refused::Invalid(m) | Refused::NotFound(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Refused {}

pub fn invalid(msg: impl Into<String>) -> anyhow::Error {
    Refused::Invalid(msg.into()).into()
}

pub fn not_found(what: &str, id: u32) -> anyhow::Error {
    Refused::NotFound(format!("no {what} with id {id}")).into()
}

/// A keyword named by id, or by a `/`-separated path created when missing.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum KeywordRef {
    Id(u32),
    Path(String),
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PhotoKeyword {
    pub id: u32,
    pub path: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PhotoStack {
    pub id: u32,
    pub top: u32,
    pub count: u32,
}

/// A `Catalog::photos_changed` subscriber; it runs with the catalog locked, so keep it short.
pub type PhotosHook = Box<dyn Fn(&[u32]) + Send>;

/// Marks a row that no longer exists after a remap.
pub(crate) const GONE: u32 = u32::MAX;

/// Photo id to row for bulk work: a flat array when ids are dense, else the index's map.
pub struct RowLookup<'a> {
    dense: Vec<u32>,
    map: &'a HashMap<u32, u32>,
    pub rows: usize,
}

impl<'a> RowLookup<'a> {
    pub fn new(ix: &'a PhotoIndex) -> RowLookup<'a> {
        let max = ix.ids.iter().copied().max().unwrap_or(0) as usize;
        let mut dense = Vec::new();
        if max <= ix.ids.len() * 4 + 4096 {
            dense = vec![GONE; max + 1];
            for (r, &id) in ix.ids.iter().enumerate() {
                dense[id as usize] = r as u32;
            }
        }
        RowLookup {
            dense,
            map: &ix.row_of,
            rows: ix.ids.len(),
        }
    }

    #[inline]
    pub fn get(&self, id: u32) -> Option<u32> {
        if self.dense.is_empty() {
            return self.map.get(&id).copied();
        }
        self.dense.get(id as usize).copied().filter(|&r| r != GONE)
    }
}

pub(crate) fn load(ix: &mut PhotoIndex, conn: &Connection) -> Result<()> {
    let rows = RowLookup::new(ix);
    let keywords = crate::keywords::KeywordIndex::load(conn, &rows)?;
    let albums = crate::albums::AlbumIndex::load(conn, &rows)?;
    let stacks = crate::stacks::StackIndex::load(conn, &rows)?;
    (ix.keywords, ix.albums, ix.stacks) = (keywords, albums, stacks);
    Ok(())
}

impl PhotoIndex {
    /// Moves keyword, album and stack state from `old` onto this index's rows.
    pub(crate) fn carry_org(&mut self, old: &PhotoIndex) {
        let rows = RowLookup::new(self);
        let map: Vec<u32> = old
            .ids
            .iter()
            .map(|&id| rows.get(id).unwrap_or(GONE))
            .collect();
        self.keywords = old.keywords.remap(&map);
        self.albums = old.albums.remap(&map);
        self.stacks = old.stacks.remap(&map, self.ids.len());
    }

    /// Rows of the given photo ids that are in the index, in the same order.
    pub(crate) fn rows_of(&self, ids: &[u32]) -> Vec<(u32, u32)> {
        ids.iter()
            .filter_map(|&id| Some((id, *self.row_of.get(&id)?)))
            .collect()
    }
}

/// Smart albums may name other albums; deeper nesting than this matches nothing.
pub(crate) const MAX_DEPTH: u8 = 8;

/// Rows passing the filter's keyword, album and stack conditions; `None` when it has none.
pub(crate) fn mask(ix: &PhotoIndex, f: &Filter, depth: u8) -> Option<Vec<bool>> {
    let n = ix.ids.len();
    let mut out: Option<Vec<bool>> = None;
    let mut and = |m: Vec<bool>| match &mut out {
        None => out = Some(m),
        Some(o) => o.iter_mut().zip(m).for_each(|(a, b)| *a &= b),
    };
    if let Some(k) = &f.keywords {
        and(ix.keywords.mask(k, f.keywords_mode == KeywordsMode::All, n));
    }
    if let Some(a) = f.album {
        and(ix.albums.mask(ix, a, depth));
    }
    if f.collapse_stacks && f.stack.is_none() {
        and(ix.stacks.collapsed(n));
    }
    out
}

/// Sets every listed row in a fresh mask of `n` rows.
pub(crate) fn rows_mask(n: usize, rows: impl IntoIterator<Item = u32>) -> Vec<bool> {
    let mut m = vec![false; n];
    for r in rows {
        if let Some(b) = m.get_mut(r as usize) {
            *b = true;
        }
    }
    m
}

impl Catalog {
    /// Runs every hook registered in `photos_changed`.
    pub fn on_photos_changed(&self, ids: &[u32]) {
        if ids.is_empty() {
            return;
        }
        for hook in &self.photos_changed {
            hook(ids);
        }
    }

    pub(crate) fn with_org(&self, mut info: PhotoInfo) -> Result<PhotoInfo> {
        let kws = self.photo_keywords(info.id)?;
        info.keywords = kws
            .into_iter()
            .map(|id| PhotoKeyword {
                id,
                path: self.index.keywords.path(id),
            })
            .collect();
        info.albums = self.photo_albums(info.id)?;
        info.stack = self.index.row_of.get(&info.id).and_then(|&r| {
            let s = self.index.stacks.of(r)?;
            let st = self.index.stacks.stacks.get(&s)?;
            Some(PhotoStack {
                id: s,
                top: self.index.ids[st.top as usize],
                count: st.count,
            })
        });
        Ok(info)
    }
}
