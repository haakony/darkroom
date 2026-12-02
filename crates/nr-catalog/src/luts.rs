//! LUTs kept in the catalog by content hash (the source file may move or vanish); the
//! built-in looks are rows 1-6 with no data, generated in code by `nr-image`.

use crate::{Catalog, now, org};
use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct LutInfo {
    pub id: u32,
    pub name: String,
    /// `"builtin"`, `"1d"`, `"3d"`, `"1d+3d"` or `"hald"`.
    pub kind: String,
    pub size: u32,
}

/// A stored LUT: its kind and file bytes (`None` for built-ins).
pub struct LutData {
    pub kind: String,
    pub data: Option<Vec<u8>>,
}

impl Catalog {
    pub fn luts(&self) -> Result<Vec<LutInfo>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, kind, size FROM luts ORDER BY kind != 'builtin', id")?;
        let rows = stmt.query_map([], |r| {
            Ok(LutInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                size: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores a LUT unless one with the same hash exists; returns it and whether it is new.
    pub fn add_lut(
        &mut self,
        name: &str,
        kind: &str,
        size: u32,
        hash: &str,
        data: &[u8],
    ) -> Result<(LutInfo, bool)> {
        let existing: Option<u32> = self
            .conn
            .query_row("SELECT id FROM luts WHERE hash = ?1", [hash], |r| r.get(0))
            .optional()?;
        let (id, new) = match existing {
            Some(id) => (id, false),
            None => {
                self.conn.execute(
                    "INSERT INTO luts (name, kind, size, hash, data, added)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![name, kind, size, hash, data, now()],
                )?;
                (self.conn.last_insert_rowid() as u32, true)
            }
        };
        let info = self.luts()?.into_iter().find(|l| l.id == id);
        Ok((info.ok_or_else(|| org::not_found("LUT", id))?, new))
    }

    pub fn lut_data(&self, id: u32) -> Result<Option<LutData>> {
        Ok(self
            .conn
            .query_row("SELECT kind, data FROM luts WHERE id = ?1", [id], |r| {
                Ok(LutData {
                    kind: r.get(0)?,
                    data: r.get(1)?,
                })
            })
            .optional()?)
    }

    /// Deletes an imported LUT; edits naming it render without it from then on.
    pub fn delete_lut(&mut self, id: u32) -> Result<()> {
        match self.lut_data(id)? {
            None => Err(org::not_found("LUT", id)),
            Some(d) if d.kind == "builtin" => Err(org::invalid("built-in looks cannot be deleted")),
            Some(_) => {
                self.conn.execute("DELETE FROM luts WHERE id = ?1", [id])?;
                Ok(())
            }
        }
    }
}
