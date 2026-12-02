//! The keyword tree and, per keyword, the rows of the photos tagged with it, so a keyword
//! filter is a union of sorted row lists rather than a SQL join.

use crate::org::{GONE, RowLookup, rows_mask};
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct Keyword {
    pub parent: Option<u32>,
    pub name: String,
}

#[derive(Clone, Default)]
pub struct KeywordIndex {
    pub nodes: HashMap<u32, Keyword>,
    /// Per keyword: rows of the photos tagged with it directly, sorted, no repeats.
    pub rows: HashMap<u32, Vec<u32>>,
}

/// One photo's keyword set before and after a change.
pub(crate) type SetChange = (u32, Vec<u32>, Vec<u32>);

impl KeywordIndex {
    pub fn load(conn: &Connection, rows: &RowLookup) -> Result<KeywordIndex> {
        let mut ix = KeywordIndex::default();
        let mut stmt = conn.prepare("SELECT id, parent_id, name FROM keywords")?;
        let mut q = stmt.query([])?;
        while let Some(r) = q.next()? {
            let k = Keyword {
                parent: r.get(1)?,
                name: r.get(2)?,
            };
            ix.nodes.insert(r.get(0)?, k);
        }
        let mut stmt = conn.prepare(
            "SELECT keyword_id, photo_id FROM photo_keywords INDEXED BY photo_keywords_kw
             ORDER BY keyword_id",
        )?;
        let mut q = stmt.query([])?;
        let (mut at, mut list) = (None, Vec::new());
        while let Some(r) = q.next()? {
            let k: u32 = r.get(0)?;
            if at != Some(k) {
                if let Some(a) = at {
                    ix.rows.insert(a, std::mem::take(&mut list));
                }
                at = Some(k);
            }
            if let Some(row) = rows.get(r.get(1)?) {
                list.push(row);
            }
        }
        if let Some(a) = at {
            ix.rows.insert(a, list);
        }
        for list in ix.rows.values_mut() {
            list.sort_unstable();
            list.dedup();
        }
        Ok(ix)
    }

    pub(crate) fn remap(&self, map: &[u32]) -> KeywordIndex {
        let rows = self
            .rows
            .iter()
            .map(|(&k, list)| {
                let mut l: Vec<u32> = list
                    .iter()
                    .map(|&r| map[r as usize])
                    .filter(|&r| r != GONE)
                    .collect();
                l.sort_unstable();
                (k, l)
            })
            .collect();
        KeywordIndex {
            nodes: self.nodes.clone(),
            rows,
        }
    }

    pub fn count(&self, id: u32) -> usize {
        self.rows.get(&id).map_or(0, Vec::len)
    }

    /// Keyword ids under each parent (`None` = top level).
    pub fn children(&self) -> HashMap<Option<u32>, Vec<u32>> {
        let mut out: HashMap<Option<u32>, Vec<u32>> = HashMap::new();
        for (&id, k) in &self.nodes {
            out.entry(k.parent).or_default().push(id);
        }
        out
    }

    /// `ids` and every keyword below them.
    pub fn subtree(&self, ids: &[u32]) -> HashSet<u32> {
        let kids = self.children();
        let mut out: HashSet<u32> = ids.iter().copied().collect();
        let mut todo: Vec<u32> = ids.to_vec();
        while let Some(k) = todo.pop() {
            for &c in kids.get(&Some(k)).into_iter().flatten() {
                if out.insert(c) {
                    todo.push(c);
                }
            }
        }
        out
    }

    /// `places/Norway/Lofoten` for a keyword; empty for an unknown id.
    pub fn path(&self, id: u32) -> String {
        let mut parts = Vec::new();
        let mut at = Some(id);
        while let Some(k) = at.and_then(|i| self.nodes.get(&i)) {
            parts.push(k.name.as_str());
            at = k.parent;
            if parts.len() > self.nodes.len() {
                break;
            }
        }
        parts.reverse();
        parts.join("/")
    }

    /// The child of `parent` called `name`: exact match first, then ignoring case.
    pub fn find(&self, parent: Option<u32>, name: &str) -> Option<u32> {
        let mut loose = None;
        for (&id, k) in &self.nodes {
            if k.parent == parent {
                if k.name == name {
                    return Some(id);
                }
                if loose.is_none() && k.name.to_lowercase() == name.to_lowercase() {
                    loose = Some(id);
                }
            }
        }
        loose
    }

    /// Rows tagged with any keyword in `set`.
    fn union(&self, set: &HashSet<u32>, n: usize) -> Vec<bool> {
        rows_mask(
            n,
            set.iter()
                .flat_map(|k| self.rows.get(k).into_iter().flatten().copied()),
        )
    }

    /// Rows matching `ids` (each counting its descendants): any of them, or all when `all`.
    pub fn mask(&self, ids: &[u32], all: bool, n: usize) -> Vec<bool> {
        if !all || ids.len() <= 1 {
            return self.union(&self.subtree(ids), n);
        }
        let mut out = vec![true; n];
        for &k in ids {
            let m = self.union(&self.subtree(&[k]), n);
            out.iter_mut().zip(m).for_each(|(a, b)| *a &= b);
        }
        out
    }

    /// Adds to `hit` the rows tagged with a keyword whose name, or an ancestor's, contains
    /// `needle` ignoring case.
    pub fn text_hits(&self, needle: &str, hit: &mut [bool]) {
        let needle = needle.to_lowercase();
        let named: Vec<u32> = self
            .nodes
            .iter()
            .filter(|(_, k)| k.name.to_lowercase().contains(&needle))
            .map(|(&id, _)| id)
            .collect();
        if named.is_empty() {
            return;
        }
        for k in self.subtree(&named) {
            for &r in self.rows.get(&k).into_iter().flatten() {
                if let Some(h) = hit.get_mut(r as usize) {
                    *h = true;
                }
            }
        }
    }

    /// Applies per-photo set changes (`row_of` maps photo ids to rows).
    pub(crate) fn apply(&mut self, changes: &[SetChange], row_of: &HashMap<u32, u32>) {
        let mut add: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut del: HashMap<u32, HashSet<u32>> = HashMap::new();
        for (id, before, after) in changes {
            let Some(&row) = row_of.get(id) else { continue };
            for k in after.iter().filter(|k| !before.contains(k)) {
                add.entry(*k).or_default().push(row);
            }
            for k in before.iter().filter(|k| !after.contains(k)) {
                del.entry(*k).or_default().insert(row);
            }
        }
        for (k, gone) in del {
            if let Some(list) = self.rows.get_mut(&k) {
                list.retain(|r| !gone.contains(r));
            }
        }
        for (k, new) in add {
            let list = self.rows.entry(k).or_default();
            list.extend(new);
            list.sort_unstable();
            list.dedup();
        }
    }
}

/// Splits `places/Norway/Lofoten` into trimmed names; `None` if a level is empty.
pub fn parse_path(path: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = path.split('/').map(str::trim).collect();
    (!parts.iter().any(|p| p.is_empty())).then_some(parts)
}
