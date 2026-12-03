//! Edit documents per photo (JSON owned by `nr-image`), their per-photo history, edit
//! entries in the shared undo log, and virtual copies.

use crate::index::{Marks, NewRow};
use crate::{Catalog, now, org};
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

/// `[id, edit_ver]` for each photo whose edit changed.
pub type EditsChanged = Vec<(u32, u32)>;

/// Saves of one photo with the same label this close together become one undo step.
const COALESCE_SECS: i64 = 2;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub n: u32,
    pub time: i64,
    pub label: String,
}

/// An undo entry: per photo, its document before and after (`None` = no edit).
#[derive(Serialize, Deserialize)]
struct EditOp {
    label: String,
    photos: Vec<(u32, Option<String>, Option<String>)>,
}

fn current(tx: &Transaction, id: u32) -> Result<Option<String>> {
    Ok(tx
        .query_row("SELECT doc FROM edits WHERE photo_id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?)
}

/// Writes documents and bumps each photo's edit and thumbnail versions.
pub(crate) fn write(tx: &Transaction, list: &[(u32, Option<String>)]) -> Result<EditsChanged> {
    let mut out = Vec::with_capacity(list.len());
    for (id, doc) in list {
        match doc {
            Some(d) => tx.execute(
                "INSERT OR REPLACE INTO edits (photo_id, doc, time) VALUES (?1, ?2, ?3)",
                params![id, d, now()],
            )?,
            None => tx.execute("DELETE FROM edits WHERE photo_id = ?1", [id])?,
        };
        let ver: Option<u32> = tx
            .query_row(
                "UPDATE photos SET edit_ver = edit_ver + 1, thumb_ver = thumb_ver + 1
                 WHERE id = ?1 RETURNING edit_ver",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(v) = ver {
            out.push((*id, v));
        }
    }
    Ok(out)
}

/// The documents to write for undoing (`undo`) or redoing a logged edit.
pub(crate) fn plan(payload: &str, undo: bool) -> Result<Vec<(u32, Option<String>)>> {
    let op: EditOp = serde_json::from_str(payload)?;
    Ok(op
        .photos
        .into_iter()
        .map(|(id, before, after)| (id, if undo { before } else { after }))
        .collect())
}

impl Catalog {
    pub fn edit(&self, id: u32) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT doc FROM edits WHERE photo_id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Saves documents (`None` removes the edit), appends history and one undo entry.
    /// One photo re-saved with the same label within 2 s updates the last step instead.
    pub fn set_edits(
        &mut self,
        changes: &[(u32, Option<String>)],
        label: &str,
    ) -> Result<EditsChanged> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut photos = Vec::with_capacity(changes.len());
        for (id, doc) in changes {
            if !self.index.row_of.contains_key(id) {
                return Err(org::not_found("photo", *id));
            }
            let before = current(&tx, *id)?;
            if before != *doc {
                photos.push((*id, before, doc.clone()));
            }
        }
        if photos.is_empty() {
            return Ok(Vec::new());
        }
        let last: Option<(i64, i64, String)> = tx
            .query_row(
                "SELECT id, time, payload FROM ops WHERE kind = 'edit' AND undone = 0
                 AND id = (SELECT MAX(id) FROM ops)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let merge = last.and_then(|(op_id, time, payload)| {
            let op: EditOp = serde_json::from_str(&payload).ok()?;
            let same = photos.len() == 1
                && op.photos.len() == 1
                && op.photos[0].0 == photos[0].0
                && op.label == label
                && now() - time <= COALESCE_SECS;
            same.then_some((op_id, op))
        });
        let list: Vec<(u32, Option<String>)> = photos.iter().map(|p| (p.0, p.2.clone())).collect();
        let changed = write(&tx, &list)?;
        for (id, _, after) in &photos {
            let n: u32 = tx.query_row(
                "SELECT COALESCE(MAX(n), 0) FROM edit_history WHERE photo_id = ?1",
                [id],
                |r| r.get(0),
            )?;
            if merge.is_some() && n > 0 {
                tx.execute(
                    "UPDATE edit_history SET doc = ?3, time = ?4 WHERE photo_id = ?1 AND n = ?2",
                    params![id, n, after, now()],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO edit_history (photo_id, n, time, label, doc)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, n + 1, now(), label, after],
                )?;
            }
        }
        match merge {
            Some((op_id, mut op)) => {
                op.photos[0].2 = photos[0].2.clone();
                tx.execute(
                    "UPDATE ops SET payload = ?2, time = ?3 WHERE id = ?1",
                    params![op_id, serde_json::to_string(&op)?, now()],
                )?;
            }
            None => {
                let op = EditOp {
                    label: label.into(),
                    photos,
                };
                crate::history::log(&tx, "edit", &serde_json::to_string(&op)?)?;
            }
        }
        tx.commit()?;
        self.on_edits_changed(&changed);
        Ok(changed)
    }

    pub(crate) fn on_edits_changed(&self, changed: &EditsChanged) {
        let ids: Vec<u32> = changed.iter().map(|c| c.0).collect();
        if !ids.is_empty() {
            for hook in &self.edits_changed {
                hook(&ids);
            }
        }
    }

    pub fn edit_history(&self, id: u32) -> Result<Vec<HistoryEntry>> {
        let mut stmt = self
            .conn
            .prepare("SELECT n, time, label FROM edit_history WHERE photo_id = ?1 ORDER BY n")?;
        let rows = stmt.query_map([id], |r| {
            Ok(HistoryEntry {
                n: r.get(0)?,
                time: r.get(1)?,
                label: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The document saved at history step `n`; `None` when there is no such step.
    pub fn history_doc(&self, id: u32, n: u32) -> Result<Option<Option<String>>> {
        Ok(self
            .conn
            .query_row(
                "SELECT doc FROM edit_history WHERE photo_id = ?1 AND n = ?2",
                params![id, n],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// A new photo row on the same file as `id` (or its master) with its own marks and
    /// a copy of the current edit; returns the new id.
    pub fn virtual_copy(&mut self, id: u32) -> Result<u32> {
        if !self.index.row_of.contains_key(&id) {
            return Err(org::not_found("photo", id));
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO photos (folder_id, file_name, file_size, file_mtime, format, width,
                 height, orientation, capture_time, camera, lens, iso, aperture, shutter, focal,
                 gps_lat, gps_lon, avg_color, synthetic, added_time, aspect, missing, master_id,
                 place_city, place_admin1, place_country, place_cc)
             SELECT folder_id, file_name, file_size, file_mtime, format, width, height,
                 orientation, capture_time, camera, lens, iso, aperture, shutter, focal,
                 gps_lat, gps_lon, avg_color, synthetic, ?2, aspect, missing,
                 COALESCE(master_id, id), place_city, place_admin1, place_country, place_cc
             FROM photos WHERE id = ?1",
            params![id, now()],
        )?;
        let new = tx.last_insert_rowid() as u32;
        tx.execute(
            "INSERT INTO edits (photo_id, doc, time)
             SELECT ?2, doc, ?3 FROM edits WHERE photo_id = ?1",
            params![id, new, now()],
        )?;
        let row = tx.query_row(
            "SELECT capture_time, added_time, folder_id, avg_color, aspect, file_name, camera
             FROM photos WHERE id = ?1",
            [new],
            |r| {
                Ok(NewRow {
                    id: new,
                    time: r.get(0)?,
                    added: r.get(1)?,
                    folder: r.get(2)?,
                    marks: Marks::default(),
                    color: r.get(3)?,
                    aspect: r.get::<_, f64>(4)? as f32,
                    name: r.get(5)?,
                    camera: r.get(6)?,
                })
            },
        )?;
        let master: u32 =
            tx.query_row("SELECT master_id FROM photos WHERE id = ?1", [new], |r| {
                r.get(0)
            })?;
        tx.commit()?;
        self.index.append(vec![row]);
        self.index.people.add_copy(master, new);
        // The copy shares its master's location and place, so it shows on the map at once.
        let at: (Option<f64>, Option<f64>) = self.conn.query_row(
            "SELECT gps_lat, gps_lon FROM photos WHERE id = ?1",
            [new],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if let ((Some(lat), Some(lon)), Some(&row)) = (at, self.index.row_of.get(&new)) {
            let place = self.photo_place(new)?;
            self.index
                .geo
                .set(row as usize, Some((lat, lon)), place.as_ref());
        }
        Ok(new)
    }

    /// Removes a virtual copy (never a master); its edit, marks and history go with it.
    pub fn remove_virtual(&mut self, id: u32) -> Result<()> {
        let master: Option<Option<u32>> = self
            .conn
            .query_row("SELECT master_id FROM photos WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        match master {
            None => return Err(org::not_found("photo", id)),
            Some(None) => return Err(org::invalid("only virtual copies can be removed")),
            Some(Some(_)) => {}
        }
        self.conn
            .execute("DELETE FROM photos WHERE id = ?1", [id])?;
        self.reload_index()
    }
}
