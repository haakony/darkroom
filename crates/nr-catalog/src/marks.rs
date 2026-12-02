use crate::index::{Marks, PhotoIndex};
use crate::{Catalog, MarkChange};
use anyhow::Result;
use rusqlite::{Transaction, TransactionBehavior, params};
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
        crate::history::log(&tx, "marks", &serde_json::to_string(&op)?)?;
        tx.commit()?;
        let changed = self.patch(&after);
        self.on_photos_changed(&changed.iter().map(|c| c.0).collect::<Vec<_>>());
        Ok(changed)
    }

    pub(crate) fn patch(&mut self, marks: &[(u32, Marks)]) -> Changed {
        for &(id, m) in marks {
            if let Some(&row) = self.index.row_of.get(&id) {
                self.index.marks[row as usize] = m;
            }
        }
        marks.iter().map(|&(id, m)| (id, m.0)).collect()
    }
}

/// The marks to write for undoing (`undo`) or redoing a logged marks change.
pub(crate) fn plan(ix: &PhotoIndex, payload: &str, undo: bool) -> Result<Vec<(u32, Marks)>> {
    let op: MarksOp = serde_json::from_str(payload)?;
    Ok(op
        .before
        .iter()
        .filter_map(|&(id, m)| {
            let row = *ix.row_of.get(&id)? as usize;
            Some((
                id,
                if undo {
                    Marks(m)
                } else {
                    apply(ix.marks[row], &op.change)
                },
            ))
        })
        .collect())
}

pub(crate) fn write(tx: &Transaction, marks: &[(u32, Marks)]) -> Result<()> {
    let mut stmt =
        tx.prepare_cached("UPDATE photos SET rating = ?2, flag = ?3, label = ?4 WHERE id = ?1")?;
    for &(id, m) in marks {
        stmt.execute(params![id, m.rating(), m.flag().to_db(), m.label()])?;
    }
    Ok(())
}
