//! Pointing roots and photos at new locations, and forgetting missing photos.

use crate::Format;
use crate::batch::{Written, ensure_folder};
use crate::images::Images;
use crate::roots::{self, BadPath};
use crate::scan::rel_string;
use anyhow::Result;
use nr_catalog::Catalog;
use rusqlite::{OptionalExtension, params};
use std::collections::HashMap;
use std::path::PathBuf;

/// Points root `id` at `path` (a disk mounted elsewhere, a changed drive letter).
/// The caller rescans the root, which brings its photos back from missing.
pub fn relink_root(cat: &mut Catalog, id: u32, path: &str) -> Result<Result<PathBuf, BadPath>> {
    let p = match roots::canonical(path) {
        Ok(p) => p,
        Err(e) => return Ok(Err(e)),
    };
    let all = roots::all(cat)?;
    if !all.iter().any(|(r, _)| *r == id) {
        return Ok(Err(BadPath(format!("no library folder {id}"))));
    }
    if all.iter().any(|(r, rp)| *r != id && *rp == p) {
        return Ok(Err(BadPath(format!(
            "already a library folder: {}",
            p.display()
        ))));
    }
    cat.conn.execute(
        "UPDATE roots SET path = ?2 WHERE id = ?1",
        params![id, p.to_string_lossy()],
    )?;
    cat.reload_index()?;
    Ok(Ok(p))
}

/// Points one photo at the file `path`, inside a library folder. Returns the root
/// and the folder (relative) to rescan for its sidecar.
pub fn relink_photo(
    cat: &mut Catalog,
    id: u32,
    path: &str,
) -> Result<Result<(u32, String), BadPath>> {
    let bad = |m: String| Ok(Err(BadPath(m)));
    let trimmed = path.trim();
    let Ok(p) = std::fs::canonicalize(trimmed).map(roots::plain) else {
        return bad(format!("file not found: {trimmed}"));
    };
    let (Ok(meta), Some(format)) = (std::fs::metadata(&p), Format::from_path(&p)) else {
        return bad(format!("not a supported photo: {trimmed}"));
    };
    if !meta.is_file() {
        return bad(format!("not a file: {trimmed}"));
    }
    let exists: Option<u32> = cat
        .conn
        .query_row("SELECT id FROM photos WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    if exists.is_none() {
        return bad(format!("no photo {id}"));
    }
    let root = roots::all(cat)?
        .into_iter()
        .filter(|(_, r)| p.starts_with(r))
        .max_by_key(|(_, r)| r.as_os_str().len());
    let Some((root_id, root_path)) = root else {
        return bad("the file is not inside a library folder; add its folder first".into());
    };
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let rel = p
        .parent()
        .and_then(|d| d.strip_prefix(&root_path).ok())
        .map(rel_string)
        .unwrap_or_default();
    let tx = cat.conn.transaction()?;
    let mut known: HashMap<String, u32> = HashMap::new();
    {
        let mut stmt = tx.prepare("SELECT rel_path, id FROM folders WHERE root_id = ?1")?;
        for row in stmt.query_map([root_id], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (k, v) = row?;
            known.insert(k, v);
        }
    }
    let mut out = Written::default();
    let folder = ensure_folder(&tx, &mut known, root_id, &rel, &mut out)?;
    let other: Option<u32> = tx
        .query_row(
            "SELECT id FROM photos WHERE folder_id = ?1 AND file_name = ?2 AND id != ?3
             AND master_id IS NULL",
            params![folder, name, id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(o) = other {
        return bad(format!("that file is already in the catalog as photo {o}"));
    }
    // Virtual copies of the photo follow it to the new file.
    tx.execute(
        "UPDATE photos SET folder_id = ?2, file_name = ?3, file_size = ?4, file_mtime = ?5,
             format = ?6, missing = 0, thumb_ver = thumb_ver + 1
         WHERE id = ?1 OR master_id = ?1",
        params![
            id,
            folder,
            name,
            meta.len() as i64,
            crate::scan::mtime(&meta),
            format.as_str()
        ],
    )?;
    tx.commit()?;
    cat.reload_index()?;
    Ok(Ok((root_id, rel)))
}

/// Removes the rows of the given photos that are missing; present photos are kept.
pub fn forget_missing(cat: &mut Catalog, images: &Images, ids: &[u32]) -> Result<Vec<u32>> {
    let tx = cat.conn.transaction()?;
    tx.pragma_update(None, "defer_foreign_keys", true)?;
    let mut gone = Vec::new();
    for &id in ids {
        let missing: Option<i64> = tx
            .query_row("SELECT missing FROM photos WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        if missing != Some(1) {
            continue;
        }
        // A stack whose top is forgotten gets another top, or goes when it has none.
        tx.execute(
            "UPDATE stacks SET top_photo = (SELECT p.id FROM photos p
                 WHERE p.stack_id = stacks.id AND p.id != ?1 ORDER BY p.id LIMIT 1)
             WHERE top_photo = ?1 AND EXISTS (SELECT 1 FROM photos p
                 WHERE p.stack_id = stacks.id AND p.id != ?1)",
            [id],
        )?;
        let mut copies = tx.prepare_cached("SELECT id FROM photos WHERE master_id = ?1")?;
        let copies: Vec<u32> = copies
            .query_map([id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        // Keys are checked at commit, so the row and its one-photo stack go together.
        tx.execute("DELETE FROM photos WHERE id = ?1", [id])?;
        tx.execute("DELETE FROM stacks WHERE top_photo = ?1", [id])?;
        gone.push(id);
        gone.extend(copies);
    }
    tx.commit()?;
    images.thumbs.remove(&gone)?;
    cat.reload_index()?;
    Ok(gone)
}
