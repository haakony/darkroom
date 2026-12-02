//! Catalog writes for one root, through the indexer's own SQLite connection so
//! views and marks never wait behind the indexer's transactions for long.

use crate::meta::Meta;
use crate::scan::{Found, Known};
use anyhow::{Context, Result};
use nr_catalog::index::{Marks, NewRow};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::HashMap;
use std::path::Path;

pub struct Writer {
    conn: Connection,
    pub root_id: u32,
    pub root_path: String,
    folders: HashMap<String, u32>,
}

/// What a batch added, for patching the in-memory index.
#[derive(Default)]
pub struct Written {
    pub rows: Vec<NewRow>,
    /// New folders: id, parent, relative path.
    pub folders: Vec<(u32, Option<u32>, String)>,
}

const DEFAULT_COLOR: u32 = 0x808080;

impl Writer {
    pub fn open(db: &Path, root_id: u32) -> Result<Writer> {
        let conn = Connection::open(db)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        let root_path: String = conn
            .query_row("SELECT path FROM roots WHERE id = ?1", [root_id], |r| {
                r.get(0)
            })
            .optional()?
            .context("no such root")?;
        let mut folders = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT rel_path, id FROM folders WHERE root_id = ?1")?;
            for row in stmt.query_map([root_id], |r| Ok((r.get(0)?, r.get(1)?)))? {
                let (rel, id): (String, u32) = row?;
                folders.insert(rel, id);
            }
        }
        Ok(Writer {
            conn,
            root_id,
            root_path,
            folders,
        })
    }

    pub fn known(&self) -> Result<Known> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, f.rel_path, p.file_name, p.file_size, p.file_mtime
             FROM photos p JOIN folders f ON f.id = p.folder_id
             WHERE f.root_id = ?1 AND p.master_id IS NULL",
        )?;
        let rows = stmt.query_map([self.root_id], |r| {
            let size: i64 = r.get(3)?;
            Ok(((r.get(1)?, r.get(2)?), (r.get(0)?, size as u64, r.get(4)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Ids of the root's photos that have files on disk (not synthetic ones).
    pub fn photo_ids(&self) -> Result<Vec<u32>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id FROM photos p JOIN folders f ON f.id = p.folder_id
             WHERE f.root_id = ?1 AND p.synthetic = 0 ORDER BY p.capture_time DESC",
        )?;
        let rows = stmt.query_map([self.root_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn write(
        &mut self,
        new: &[(Found, Meta)],
        changed: &[(u32, Found, Meta)],
    ) -> Result<Written> {
        let now = nr_catalog::now();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut out = Written::default();
        for (f, m) in new {
            let folder = ensure_folder(&tx, &mut self.folders, self.root_id, &f.rel_dir, &mut out)?;
            let time = m.capture_time.unwrap_or(f.mtime);
            tx.prepare_cached(
                "INSERT INTO photos (folder_id, file_name, file_size, file_mtime, format, width,
                     height, orientation, capture_time, camera, lens, iso, aperture, shutter, focal,
                     gps_lat, gps_lon, avg_color, added_time, aspect)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20)",
            )?
            .execute(params![
                folder,
                f.name,
                f.size as i64,
                f.mtime,
                f.format.as_str(),
                m.width,
                m.height,
                m.orientation,
                time,
                m.camera,
                m.lens,
                m.iso,
                m.aperture,
                m.shutter,
                m.focal,
                m.gps_lat,
                m.gps_lon,
                DEFAULT_COLOR,
                now,
                m.aspect() as f64,
            ])?;
            out.rows.push(NewRow {
                id: tx.last_insert_rowid() as u32,
                time: Some(time),
                added: now,
                folder,
                marks: Marks::default(),
                color: DEFAULT_COLOR,
                aspect: m.aspect(),
                name: f.name.clone(),
                camera: m.camera.clone(),
            });
        }
        for (id, f, m) in changed {
            tx.prepare_cached(
                "UPDATE photos SET file_size = ?2, file_mtime = ?3, format = ?4, width = ?5,
                     height = ?6, orientation = ?7, capture_time = ?8, camera = ?9, lens = ?10,
                     iso = ?11, aperture = ?12, shutter = ?13, focal = ?14, gps_lat = ?15,
                     gps_lon = ?16, aspect = ?17, thumb_ver = thumb_ver + 1
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                f.size as i64,
                f.mtime,
                f.format.as_str(),
                m.width,
                m.height,
                m.orientation,
                m.capture_time.unwrap_or(f.mtime),
                m.camera,
                m.lens,
                m.iso,
                m.aperture,
                m.shutter,
                m.focal,
                m.gps_lat,
                m.gps_lon,
                m.aspect() as f64,
            ])?;
        }
        tx.commit()?;
        Ok(out)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Per photo of the root: whether its file is missing, and the sidecar mtime last synced.
    pub fn file_state(&self) -> Result<HashMap<u32, (bool, Option<i64>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.missing, p.xmp_mtime FROM photos p
             JOIN folders f ON f.id = p.folder_id WHERE f.root_id = ?1",
        )?;
        let rows = stmt.query_map([self.root_id], |r| {
            Ok((r.get(0)?, (r.get::<_, i64>(1)? != 0, r.get(2)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Flags photos and their virtual copies (which share the file); returns every id flagged.
    pub fn set_missing(&mut self, ids: &[u32], missing: bool) -> Result<Vec<u32>> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut out = ids.to_vec();
        for id in ids {
            tx.prepare_cached("UPDATE photos SET missing = ?2 WHERE id = ?1 OR master_id = ?1")?
                .execute(params![id, missing as i64])?;
            let mut copies = tx.prepare_cached("SELECT id FROM photos WHERE master_id = ?1")?;
            for c in copies.query_map([id], |r| r.get(0))? {
                out.push(c?);
            }
        }
        tx.commit()?;
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// Missing photos anywhere in the catalog by (file name, size, capture time).
    pub fn missing_candidates(&self) -> Result<HashMap<(String, u64, i64), u32>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, file_name, file_size, capture_time, file_mtime FROM photos
             WHERE missing = 1 AND synthetic = 0 AND master_id IS NULL ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let time: Option<i64> = r.get(3)?;
            let key = (
                r.get(1)?,
                r.get::<_, i64>(2)? as u64,
                time.unwrap_or(r.get(4)?),
            );
            Ok((key, r.get(0)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Points missing photos at files found elsewhere, keeping everything else on the row.
    /// Returns each photo's new folder; new folders are listed in `out`.
    pub fn reattach(
        &mut self,
        moved: &[(u32, Found)],
        out: &mut Written,
    ) -> Result<Vec<(u32, u32)>> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut placed = Vec::new();
        for (id, f) in moved {
            let folder = ensure_folder(&tx, &mut self.folders, self.root_id, &f.rel_dir, out)?;
            tx.prepare_cached(
                "UPDATE photos SET folder_id = ?2, file_mtime = ?3, missing = 0 WHERE id = ?1",
            )?
            .execute(params![id, folder, f.mtime])?;
            tx.prepare_cached(
                "UPDATE photos SET folder_id = ?2, file_mtime = ?3, missing = 0
                 WHERE master_id = ?1",
            )?
            .execute(params![id, folder, f.mtime])?;
            placed.push((*id, folder));
        }
        tx.commit()?;
        Ok(placed)
    }
}

/// The folder row for `rel`, creating it and any missing ancestors.
pub(crate) fn ensure_folder(
    tx: &Transaction,
    known: &mut HashMap<String, u32>,
    root: u32,
    rel: &str,
    out: &mut Written,
) -> Result<u32> {
    if let Some(&id) = known.get(rel) {
        return Ok(id);
    }
    let parent = if rel.is_empty() {
        None
    } else {
        let up = rel.rsplit_once('/').map_or("", |(p, _)| p);
        Some(ensure_folder(tx, known, root, up, out)?)
    };
    tx.prepare_cached("INSERT INTO folders (root_id, parent_id, rel_path) VALUES (?1, ?2, ?3)")?
        .execute(params![root, parent, rel])?;
    let id = tx.last_insert_rowid() as u32;
    known.insert(rel.to_owned(), id);
    out.folders.push((id, parent, rel.to_owned()));
    Ok(id)
}
