//! Writing one photo's sidecar: read what is on disk, merge it with the catalog,
//! and replace the file atomically when anything differs.

use crate::sidecar::DirList;
use crate::xmpdb::{self, Keywords, STATE_READ, STATE_WRITTEN};
use anyhow::{Context, Result, bail};
use nr_catalog::Catalog;
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes one photo's sidecar; true when another app's edit changed the catalog.
pub(crate) fn write_one(
    writes: &AtomicU64,
    conn: &Connection,
    cat: &Mutex<Catalog>,
    kw: &mut Keywords,
    dirs: &mut HashMap<PathBuf, DirList>,
    id: u32,
) -> Result<bool> {
    let row: Option<(String, String, String, bool, bool)> = conn
        .query_row(
            "SELECT r.path, f.rel_path, p.file_name, p.missing, p.synthetic
             FROM photos p JOIN folders f ON f.id = p.folder_id JOIN roots r ON r.id = f.root_id
             WHERE p.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((root, rel, name, missing, synthetic)) = row else {
        return Ok(false);
    };
    if synthetic {
        conn.execute("UPDATE photos SET xmp_dirty = 0 WHERE id = ?1", [id])?;
        return Ok(false);
    }
    let dir = Path::new(&root).join(&rel);
    if missing || !dir.join(&name).is_file() {
        return Ok(false);
    }
    let list = dirs
        .entry(dir.clone())
        .or_insert_with(|| DirList::read(&dir));
    let target_name = list.target(&name);
    if !target_name.to_ascii_lowercase().ends_with(".xmp") {
        bail!("refusing to write {target_name}");
    }
    let target = dir.join(&target_name);
    let text = match list.find(&name) {
        Some(_) => Some(
            std::fs::read_to_string(&target)
                .with_context(|| format!("cannot read {target_name}"))?,
        ),
        None => None,
    };
    let theirs = match &text {
        Some(t) => Some(
            nr_xmp::read(t)
                .with_context(|| format!("{target_name} is not readable XMP; left as it is"))?,
        ),
        None => None,
    };
    let (base, _) = xmpdb::base(conn, id)?;
    let (_, mut ours) = xmpdb::ours(conn, kw, id, &base)?;
    let theirs_now = theirs.clone().unwrap_or_else(|| base.clone());
    let mut merged = nr_xmp::merge(&base, &ours, &theirs_now, true);
    let mut changed = false;
    if merged != ours {
        // Another app changed the sidecar: redo the merge under the catalog lock and apply it.
        let mut cat = cat.lock().unwrap_or_else(|e| e.into_inner());
        let (cur, now) = xmpdb::ours(&cat.conn, kw, id, &base)?;
        ours = now;
        merged = nr_xmp::merge(&base, &ours, &theirs_now, true);
        let applied = xmpdb::apply(&cat.conn, id, cur, &ours, &merged)?;
        if let (Some(m), Some(&row)) = (applied.marks, cat.index.row_of.get(&id)) {
            cat.index.marks[row as usize] = m;
        }
        if let Some(paths) = &applied.keywords {
            xmpdb::replace_keywords(&mut cat, id, paths)?;
        }
        changed = applied.marks.is_some() || applied.keywords.is_some();
    }
    if text.is_none() && merged.is_empty() {
        xmpdb::record(conn, id, None, &merged, 0, false)?;
        return Ok(changed);
    }
    if theirs.as_ref() == Some(&merged) {
        let mtime = file_mtime(&target);
        xmpdb::record(conn, id, mtime, &merged, STATE_READ, false)?;
        return Ok(changed);
    }
    let out = nr_xmp::update(text.as_deref(), &merged)?;
    atomic_write(&target, out.as_bytes()).with_context(|| format!("cannot write {target_name}"))?;
    writes.fetch_add(1, Ordering::Relaxed);
    let mtime = file_mtime(&target);
    list.add(&target_name, mtime.unwrap_or(0));
    xmpdb::record(conn, id, mtime, &merged, STATE_WRITTEN, false)?;
    Ok(changed)
}

fn file_mtime(p: &Path) -> Option<i64> {
    std::fs::metadata(p).ok().map(|m| crate::scan::mtime(&m))
}

/// Writes `data` to a hidden temporary file beside `path`, then renames it over `path`.
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let name = path.file_name().context("no file name")?.to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.nr-tmp"));
    let res = (|| -> Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}
