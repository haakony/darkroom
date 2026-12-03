//! One undo history for marks, keywords, album membership, locations, edits and people (`ops`).

use crate::geo_edit::{self, GpsChanged};
use crate::index::Marks;
use crate::keyword_edit::{KeywordsChanged, KeywordsOp, write_sets};
use crate::keywords::SetChange;
use crate::{Catalog, album_edit, edits, marks, now};
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;

/// What an undo or redo changed, serialised as the `changed` value of its own endpoint.
#[derive(Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Undone {
    /// `[id, packed marks]`, as `POST /api/marks`.
    Marks(marks::Changed),
    /// `[id, [keyword ids]]`, as `POST /api/photos/keywords`.
    Keywords(KeywordsChanged),
    /// `[id, [album ids]]`, as `POST /api/albums/{id}/photos`.
    Album(KeywordsChanged),
    /// `{id, lat, lon, place}`, as `POST /api/geo/place`.
    Gps(GpsChanged),
    /// `[id, edit_ver]` of photos whose edit document changed.
    Edit(edits::EditsChanged),
    /// `{person, people, photos}`, as the people routes.
    People(crate::people::PeopleChanged),
}

impl Undone {
    pub fn kind(&self) -> &'static str {
        match self {
            Undone::Marks(_) => "marks",
            Undone::Keywords(_) => "keywords",
            Undone::Album(_) => "album",
            Undone::Gps(_) => "gps",
            Undone::Edit(_) => "edit",
            Undone::People(_) => "people",
        }
    }
}

/// Logs a new undoable change and drops anything that was waiting to be redone.
pub(crate) fn log(tx: &Transaction, kind: &str, payload: &str) -> Result<()> {
    tx.execute("DELETE FROM ops WHERE undone = 1", [])?;
    tx.execute(
        "INSERT INTO ops (time, kind, payload) VALUES (?1, ?2, ?3)",
        params![now(), kind, payload],
    )?;
    Ok(())
}

enum Plan {
    Marks(Vec<(u32, Marks)>),
    Keywords(Vec<SetChange>, KeywordsChanged),
    Album(u32, Vec<(u32, Option<f64>)>),
    Gps(GpsChanged),
    Edit(edits::EditsChanged),
    People(crate::people::PeopleChanged),
}

impl Catalog {
    /// Reverts the newest change that has not been undone; `None` when there is none.
    pub fn undo(&mut self) -> Result<Option<Undone>> {
        self.step(true)
    }

    /// Re-applies the oldest undone change; `None` when nothing is waiting.
    pub fn redo(&mut self) -> Result<Option<Undone>> {
        self.step(false)
    }

    fn step(&mut self, undo: bool) -> Result<Option<Undone>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sql = if undo {
            "SELECT id, kind, payload FROM ops WHERE kind IN ('marks', 'keywords', 'album', 'gps', 'edit', 'people')
             AND undone = 0 ORDER BY id DESC LIMIT 1"
        } else {
            "SELECT id, kind, payload FROM ops WHERE kind IN ('marks', 'keywords', 'album', 'gps', 'edit', 'people')
             AND undone = 1 ORDER BY id ASC LIMIT 1"
        };
        let op: Option<(i64, String, String)> = tx
            .query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((op_id, kind, payload)) = op else {
            return Ok(None);
        };
        let ix = &self.index;
        let plan = match kind.as_str() {
            "marks" => {
                let list = marks::plan(ix, &payload, undo)?;
                marks::write(&tx, &list)?;
                Plan::Marks(list)
            }
            "keywords" => {
                let op: KeywordsOp = serde_json::from_str(&payload)?;
                let targets: KeywordsChanged = op
                    .photos
                    .into_iter()
                    .filter(|c| ix.row_of.contains_key(&c.0))
                    .map(|(id, before, after)| {
                        let mut set = if undo { before } else { after };
                        set.retain(|k| ix.keywords.nodes.contains_key(k));
                        (id, set)
                    })
                    .collect();
                Plan::Keywords(write_sets(&tx, &targets)?, targets)
            }
            "gps" => {
                let mut list = geo_edit::plan(&payload, undo)?;
                list.retain(|c| ix.row_of.contains_key(&c.0));
                Plan::Gps(geo_edit::write(&tx, &list)?)
            }
            "edit" => Plan::Edit(edits::write(&tx, &edits::plan(&payload, undo)?)?),
            "people" => Plan::People(crate::people::apply_op(&tx, &payload, undo)?),
            _ => {
                let (album, list) = album_edit::plan(ix, &payload, undo)?;
                album_edit::write(&tx, album, &list)?;
                Plan::Album(album, list)
            }
        };
        tx.execute(
            "UPDATE ops SET undone = ?2 WHERE id = ?1",
            params![op_id, undo],
        )?;
        tx.commit()?;
        Ok(Some(match plan {
            Plan::Marks(list) => {
                let changed = self.patch(&list);
                self.on_photos_changed(&changed.iter().map(|c| c.0).collect::<Vec<_>>());
                Undone::Marks(changed)
            }
            Plan::Keywords(changes, targets) => {
                self.index.keywords.apply(&changes, &self.index.row_of);
                self.on_photos_changed(&changes.iter().map(|c| c.0).collect::<Vec<_>>());
                Undone::Keywords(targets)
            }
            Plan::Album(album, list) => {
                self.apply_positions(album, &list);
                let ids: Vec<u32> = list.iter().map(|p| p.0).collect();
                Undone::Album(self.albums_of(&ids)?)
            }
            Plan::Gps(placed) => Undone::Gps(self.patch_gps(placed)),
            Plan::Edit(changed) => {
                self.on_edits_changed(&changed);
                Undone::Edit(changed)
            }
            Plan::People(changed) => {
                self.index.people.reload(&self.conn, &changed.people)?;
                Undone::People(changed)
            }
        }))
    }
}
