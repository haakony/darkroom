use crate::index::Marks;
use crate::{Catalog, MarkChange, now};
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct MarksOp {
    change: MarkChange,
    before: Vec<(u32, u8)>,
}

/// Photo ids with their packed marks after a change, so views can patch in place.
pub type Changed = Vec<(u32, u8)>;

fn apply(old: Marks, c: &MarkChange) -> Marks {
    Marks::new(
        c.rating.unwrap_or(old.rating()),
        c.flag.unwrap_or(old.flag()),
        c.label.unwrap_or(old.label()),
    )
}

impl Catalog {
    /// Applies `change` to every photo in `ids`, logs the old values for undo,
    /// and drops anything that was waiting to be redone.
    pub fn set_marks(&mut self, ids: &[u32], change: &MarkChange) -> Result<Changed> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM ops WHERE undone = 1", [])?;
        let mut before = Vec::with_capacity(ids.len());
        let mut after = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some(&row) = self.index.row_of.get(&id) else {
                continue;
            };
            let old = self.index.marks[row as usize];
            before.push((id, old.0));
            after.push((id, apply(old, change)));
        }
        write(&tx, &after)?;
        let op = MarksOp {
            change: change.clone(),
            before,
        };
        tx.execute(
            "INSERT INTO ops (time, kind, payload) VALUES (?1, 'marks', ?2)",
            params![now(), serde_json::to_string(&op)?],
        )?;
        tx.commit()?;
        let changed = self.patch(&after);
        self.marks_hook(&changed);
        Ok(changed)
    }

    /// Reverts the newest change that has not been undone; `None` when there is none.
    pub fn undo(&mut self) -> Result<Option<Changed>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let last: Option<(i64, String)> = tx
            .query_row(
                "SELECT id, payload FROM ops WHERE kind = 'marks' AND undone = 0
                 ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((op_id, payload)) = last else {
            return Ok(None);
        };
        let op: MarksOp = serde_json::from_str(&payload)?;
        let restore: Vec<(u32, Marks)> = op.before.iter().map(|&(id, m)| (id, Marks(m))).collect();
        write(&tx, &restore)?;
        tx.execute("UPDATE ops SET undone = 1 WHERE id = ?1", [op_id])?;
        tx.commit()?;
        let changed = self.patch(&restore);
        self.marks_hook(&changed);
        Ok(Some(changed))
    }

    /// Re-applies the oldest undone change; `None` when nothing is waiting.
    pub fn redo(&mut self) -> Result<Option<Changed>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let next: Option<(i64, String)> = tx
            .query_row(
                "SELECT id, payload FROM ops WHERE kind = 'marks' AND undone = 1
                 ORDER BY id ASC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((op_id, payload)) = next else {
            return Ok(None);
        };
        let op: MarksOp = serde_json::from_str(&payload)?;
        let after: Vec<(u32, Marks)> = op
            .before
            .iter()
            .filter_map(|&(id, _)| {
                let row = *self.index.row_of.get(&id)? as usize;
                Some((id, apply(self.index.marks[row], &op.change)))
            })
            .collect();
        write(&tx, &after)?;
        tx.execute("UPDATE ops SET undone = 0 WHERE id = ?1", [op_id])?;
        tx.commit()?;
        let changed = self.patch(&after);
        self.marks_hook(&changed);
        Ok(Some(changed))
    }

    fn marks_hook(&self, changed: &Changed) {
        let ids: Vec<u32> = changed.iter().map(|&(id, _)| id).collect();
        self.on_photos_changed(&ids);
    }

    fn patch(&mut self, marks: &[(u32, Marks)]) -> Changed {
        for &(id, m) in marks {
            if let Some(&row) = self.index.row_of.get(&id) {
                self.index.marks[row as usize] = m;
            }
        }
        marks.iter().map(|&(id, m)| (id, m.0)).collect()
    }
}

fn write(tx: &Transaction, marks: &[(u32, Marks)]) -> Result<()> {
    let mut stmt =
        tx.prepare_cached("UPDATE photos SET rating = ?2, flag = ?3, label = ?4 WHERE id = ?1")?;
    for &(id, m) in marks {
        stmt.execute(params![id, m.rating(), m.flag().to_db(), m.label()])?;
    }
    Ok(())
}
