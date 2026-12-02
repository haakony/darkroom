//! Stacks: each photo's stack per row, and each stack's top and size, so collapsing
//! stacks in a view is one pass over a flat array.

use crate::Catalog;
use crate::org::{GONE, RowLookup, invalid, not_found};
use crate::stack_auto::{bursts, pairs};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    /// Row of the top photo.
    pub top: u32,
    pub count: u32,
}

#[derive(Clone, Default)]
pub struct StackIndex {
    /// Stack id per row, 0 when unstacked; rows past the end are unstacked.
    pub of_row: Vec<u32>,
    pub stacks: HashMap<u32, Stack>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AutoBy {
    Burst,
    Pair,
}

impl StackIndex {
    pub fn load(conn: &Connection, rows: &RowLookup) -> Result<StackIndex> {
        let mut ix = StackIndex::default();
        let mut stmt =
            conn.prepare("SELECT id, stack_id FROM photos WHERE stack_id IS NOT NULL")?;
        let mut q = stmt.query([])?;
        while let Some(r) = q.next()? {
            if let Some(row) = rows.get(r.get(0)?) {
                ix.put(row, r.get(1)?, rows.rows);
            }
        }
        let mut stmt = conn.prepare("SELECT id, top_photo FROM stacks")?;
        let mut q = stmt.query([])?;
        while let Some(r) = q.next()? {
            let top = rows.get(r.get(1)?);
            if let (Some(s), Some(top)) = (ix.stacks.get_mut(&r.get(0)?), top) {
                s.top = top;
            }
        }
        Ok(ix)
    }

    fn put(&mut self, row: u32, stack: u32, n: usize) {
        let len = n.max(row as usize + 1);
        if self.of_row.len() < len {
            self.of_row.resize(len, 0);
        }
        self.of_row[row as usize] = stack;
        let s = self
            .stacks
            .entry(stack)
            .or_insert(Stack { top: row, count: 0 });
        s.count += 1;
    }

    pub(crate) fn remap(&self, map: &[u32], n: usize) -> StackIndex {
        let mut out = StackIndex::default();
        for (r, &s) in self.of_row.iter().enumerate() {
            if s != 0 && map[r] != GONE {
                out.put(map[r], s, n);
            }
        }
        for (id, s) in out.stacks.iter_mut() {
            let top = self.stacks.get(id).map_or(GONE, |o| map[o.top as usize]);
            if top != GONE {
                s.top = top;
            }
        }
        out
    }

    /// The stack holding `row`.
    pub fn of(&self, row: u32) -> Option<u32> {
        self.of_row.get(row as usize).copied().filter(|&s| s != 0)
    }

    /// Photos in the stack holding `row`, 0 when unstacked.
    pub fn size(&self, row: u32) -> u32 {
        self.of(row)
            .and_then(|s| self.stacks.get(&s))
            .map_or(0, |s| s.count)
    }

    /// Unstacked rows and stack tops.
    pub fn collapsed(&self, n: usize) -> Vec<bool> {
        let mut m = vec![true; n];
        for (b, &s) in m.iter_mut().zip(&self.of_row) {
            *b = s == 0;
        }
        for st in self.stacks.values() {
            if let Some(b) = m.get_mut(st.top as usize) {
                *b = true;
            }
        }
        m
    }
}

/// Removes photos from their stacks; stacks left with one photo dissolve.
fn detach(tx: &Transaction, photos: &[u32], touched: &mut HashSet<u32>) -> Result<()> {
    for &id in photos {
        let s: Option<u32> = tx
            .query_row("SELECT stack_id FROM photos WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        if let Some(s) = s {
            tx.execute("UPDATE photos SET stack_id = NULL WHERE id = ?1", [id])?;
            touched.insert(s);
        }
    }
    for &s in touched.iter() {
        let n: u32 = tx.query_row(
            "SELECT COUNT(*) FROM photos WHERE stack_id = ?1",
            [s],
            |r| r.get(0),
        )?;
        if n < 2 {
            tx.execute("UPDATE photos SET stack_id = NULL WHERE stack_id = ?1", [s])?;
            tx.execute("DELETE FROM stacks WHERE id = ?1", [s])?;
        } else {
            tx.execute(
                "UPDATE stacks SET top_photo = (SELECT MIN(id) FROM photos WHERE stack_id = ?1)
                 WHERE id = ?1 AND (SELECT stack_id FROM photos WHERE id = top_photo) IS NOT ?1",
                [s],
            )?;
        }
    }
    Ok(())
}

fn insert(tx: &Transaction, members: &[u32], top: u32, kind: &str) -> Result<u32> {
    tx.execute(
        "INSERT INTO stacks (top_photo, kind) VALUES (?1, ?2)",
        params![top, kind],
    )?;
    let id = tx.last_insert_rowid() as u32;
    let mut set = tx.prepare_cached("UPDATE photos SET stack_id = ?2 WHERE id = ?1")?;
    for m in members {
        set.execute(params![m, id])?;
    }
    Ok(id)
}

impl Catalog {
    /// Stacks `ids` (at least two photos), taking them out of other stacks; `top` defaults
    /// to the first photo.
    pub fn create_stack(&mut self, ids: &[u32], top: Option<u32>) -> Result<u32> {
        let mut seen = HashSet::new();
        let members: Vec<u32> = self
            .index
            .rows_of(ids)
            .into_iter()
            .map(|p| p.0)
            .filter(|&id| seen.insert(id))
            .collect();
        if members.len() < 2 {
            return Err(invalid("a stack needs at least two photos"));
        }
        let top = top.unwrap_or(members[0]);
        if !members.contains(&top) {
            return Err(invalid(format!("top photo {top} is not in the stack")));
        }
        let mut touched = HashSet::new();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        detach(&tx, &members, &mut touched)?;
        let id = insert(&tx, &members, top, "manual")?;
        tx.commit()?;
        touched.insert(id);
        self.refresh_stacks(&touched)?;
        Ok(id)
    }

    /// Dissolves a stack; its photos stay.
    pub fn unstack(&mut self, id: u32) -> Result<()> {
        if !self.index.stacks.stacks.contains_key(&id) {
            return Err(not_found("stack", id));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE photos SET stack_id = NULL WHERE stack_id = ?1",
            [id],
        )?;
        tx.execute("DELETE FROM stacks WHERE id = ?1", [id])?;
        tx.commit()?;
        self.refresh_stacks(&HashSet::from([id]))
    }

    pub fn set_stack_top(&mut self, id: u32, photo: u32) -> Result<()> {
        let st = &self.index.stacks;
        if !st.stacks.contains_key(&id) {
            return Err(not_found("stack", id));
        }
        let row = self.index.row_of.get(&photo).copied();
        let Some(row) = row.filter(|&r| st.of(r) == Some(id)) else {
            return Err(invalid(format!("photo {photo} is not in stack {id}")));
        };
        self.conn.execute(
            "UPDATE stacks SET top_photo = ?2 WHERE id = ?1",
            params![id, photo],
        )?;
        if let Some(s) = self.index.stacks.stacks.get_mut(&id) {
            s.top = row;
        }
        Ok(())
    }

    /// Stacks the bursts or RAW+JPEG pairs among `ids`, leaving photos already stacked
    /// alone; returns the new stack ids.
    pub fn auto_stack(&mut self, ids: &[u32], by: AutoBy) -> Result<Vec<u32>> {
        let ix = &self.index;
        let rows: Vec<u32> = ix
            .rows_of(ids)
            .into_iter()
            .map(|p| p.1)
            .filter(|&r| ix.stacks.of(r).is_none())
            .collect();
        let groups = match by {
            AutoBy::Burst => bursts(ix, rows),
            AutoBy::Pair => pairs(ix, rows),
        };
        let kind = if by == AutoBy::Burst { "burst" } else { "pair" };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut made = Vec::with_capacity(groups.len());
        for (members, top) in &groups {
            let m: Vec<u32> = members.iter().map(|&r| ix.ids[r as usize]).collect();
            made.push(insert(&tx, &m, ix.ids[*top as usize], kind)?);
        }
        tx.commit()?;
        self.refresh_stacks(&made.iter().copied().collect())?;
        Ok(made)
    }

    /// Reloads the given stacks' members and tops from the database into the index.
    fn refresh_stacks(&mut self, stacks: &HashSet<u32>) -> Result<()> {
        let n = self.index.ids.len();
        let st = &mut self.index.stacks;
        for s in st.of_row.iter_mut().filter(|s| stacks.contains(s)) {
            *s = 0;
        }
        let mut members = self
            .conn
            .prepare_cached("SELECT id FROM photos WHERE stack_id = ?1")?;
        let mut tops = self
            .conn
            .prepare_cached("SELECT top_photo FROM stacks WHERE id = ?1")?;
        for id in stacks {
            st.stacks.remove(id);
            let ids = members
                .query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<u32>>>()?;
            for m in ids {
                if let Some(&row) = self.index.row_of.get(&m) {
                    st.put(row, *id, n);
                }
            }
            let top: Option<u32> = tops.query_row([id], |r| r.get(0)).optional()?;
            let top = top.and_then(|t| self.index.row_of.get(&t).copied());
            if let (Some(s), Some(t)) = (st.stacks.get_mut(id), top) {
                s.top = t;
            }
        }
        Ok(())
    }
}
