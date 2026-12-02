//! Rows for Lightroom images whose files are not on disk, marked missing, so their marks,
//! keywords and albums arrive and a later relink or rescan brings the files back.

use crate::importer::Target;
use crate::read::LrImage;
use anyhow::Result;
use nr_catalog::Catalog;
use nr_index::Format;
use rusqlite::{OptionalExtension, params};
use std::path::{Path, PathBuf};

const GREY: u32 = 0x808080;

/// Lightroom's orientation codes that turn the image on its side.
fn sideways(code: Option<&str>) -> bool {
    matches!(code, Some("BC" | "DA" | "CB" | "AD"))
}

fn orientation(code: Option<&str>) -> u32 {
    match code {
        Some("BC") => 6,
        Some("CD") => 3,
        Some("DA") => 8,
        _ => 1,
    }
}

/// Adds a missing photo per image under the deepest root holding its path; `None` where
/// no root holds it. A dry run adds nothing and answers `Pending` for all.
pub fn add(
    cat: &mut Catalog,
    items: &[(&LrImage, PathBuf)],
    dry: bool,
) -> Result<Vec<Option<Target>>> {
    if dry || items.is_empty() {
        return Ok(vec![Some(Target::Pending); items.len()]);
    }
    let roots = nr_index::roots::all(cat)?;
    let now = nr_catalog::now();
    let tx = cat.conn.transaction()?;
    let mut out = Vec::with_capacity(items.len());
    for (img, path) in items {
        let owner = roots
            .iter()
            .filter(|(_, r)| path.starts_with(r))
            .max_by_key(|(_, r)| r.as_os_str().len());
        let (Some((root, rpath)), Some(format)) = (owner, Format::from_path(path)) else {
            out.push(None);
            continue;
        };
        let dir = path.parent().unwrap_or(Path::new(""));
        let rel = dir
            .strip_prefix(rpath)
            .map(nr_index::scan::rel_string)
            .unwrap_or_default();
        let folder = folder(&tx, *root, &rel)?;
        let (w, h) = (img.width.unwrap_or(0.0), img.height.unwrap_or(0.0));
        let mut aspect = if w > 0.0 && h > 0.0 { w / h } else { 1.5 };
        if sideways(img.orientation.as_deref()) {
            aspect = 1.0 / aspect;
        }
        let time = img.capture_time.as_deref().and_then(crate::time::capture);
        tx.execute(
            "INSERT OR IGNORE INTO photos (folder_id, file_name, file_size, file_mtime, format,
                 width, height, orientation, capture_time, avg_color, added_time, aspect, missing)
             VALUES (?1, ?2, 0, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1)",
            params![
                folder,
                img.file_name,
                format.as_str(),
                img.width.map(|v| v as i64),
                img.height.map(|v| v as i64),
                orientation(img.orientation.as_deref()),
                time,
                GREY,
                now,
                aspect,
            ],
        )?;
        let id: u32 = tx.query_row(
            "SELECT id FROM photos WHERE folder_id = ?1 AND file_name = ?2 AND master_id IS NULL",
            params![folder, img.file_name],
            |r| r.get(0),
        )?;
        out.push(Some(Target::Photo(id)));
    }
    tx.commit()?;
    cat.reload_index()?;
    Ok(out)
}

/// The folder row for `rel` under `root`, creating it and missing ancestors.
fn folder(tx: &rusqlite::Transaction, root: u32, rel: &str) -> Result<u32> {
    let found: Option<u32> = tx
        .query_row(
            "SELECT id FROM folders WHERE root_id = ?1 AND rel_path = ?2",
            params![root, rel],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    let parent = match rel.rsplit_once('/') {
        _ if rel.is_empty() => None,
        Some((up, _)) => Some(folder(tx, root, up)?),
        None => Some(folder(tx, root, "")?),
    };
    tx.execute(
        "INSERT INTO folders (root_id, parent_id, rel_path) VALUES (?1, ?2, ?3)",
        params![root, parent, rel],
    )?;
    Ok(tx.last_insert_rowid() as u32)
}
