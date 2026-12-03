//! Root folders: the top-level folders the user added, referenced in place.

use anyhow::Result;
use nr_catalog::Catalog;
use rusqlite::params;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RootInfo {
    pub id: u32,
    pub path: String,
    pub photos: u64,
    /// The folder is there now (a disk not plugged in or a moved folder is not).
    pub online: bool,
}

/// A path the user gave that cannot be a root; the message is shown as is.
#[derive(Debug)]
pub struct BadPath(pub String);

impl std::fmt::Display for BadPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadPath {}

/// The absolute, symlink-free form of a folder path, without Windows' `\\?\` prefix.
pub fn canonical(path: &str) -> Result<PathBuf, BadPath> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(BadPath("no path given".into()));
    }
    let p = std::fs::canonicalize(trimmed)
        .map_err(|_| BadPath(format!("folder not found: {trimmed}")))?;
    if !p.is_dir() {
        return Err(BadPath(format!("not a folder: {trimmed}")));
    }
    Ok(plain(p))
}

/// `p` without Windows' `\\?\` verbatim prefix.
pub fn plain(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.starts_with(r"UNC\") => PathBuf::from(format!(r"\\{}", &rest[4..])),
        Some(rest) => PathBuf::from(rest),
        None => p,
    }
}

/// Every root's id and path.
pub fn all(cat: &Catalog) -> Result<Vec<(u32, PathBuf)>> {
    let mut stmt = cat.conn.prepare("SELECT id, path FROM roots ORDER BY id")?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Adds `path` as a root and returns `(id, is_new)`; a path inside an existing
/// root returns that root instead.
pub fn add(cat: &mut Catalog, path: &Path) -> Result<(u32, bool)> {
    for (id, root) in all(cat)? {
        if path.starts_with(&root) {
            return Ok((id, false));
        }
    }
    let path_str = path.to_string_lossy().into_owned();
    let tx = cat.conn.transaction()?;
    tx.execute("INSERT INTO roots (path) VALUES (?1)", [&path_str])?;
    let id = tx.last_insert_rowid() as u32;
    tx.execute(
        "INSERT INTO folders (root_id, parent_id, rel_path) VALUES (?1, NULL, '')",
        params![id],
    )?;
    let folder = tx.last_insert_rowid() as u32;
    tx.commit()?;
    cat.index.add_folder(folder, None, &path_str, "");
    Ok((id, true))
}

/// Roots with their photo counts, counted from the in-memory index.
pub fn list(cat: &Catalog) -> Result<Vec<RootInfo>> {
    let mut per_folder: HashMap<u32, u64> = HashMap::new();
    for &f in &cat.index.folder {
        *per_folder.entry(f).or_default() += 1;
    }
    let mut per_root: HashMap<u32, u64> = HashMap::new();
    let mut stmt = cat.conn.prepare("SELECT id, root_id FROM folders")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u32>(1)?)))?;
    for row in rows {
        let (folder, root) = row?;
        *per_root.entry(root).or_default() += per_folder.get(&folder).copied().unwrap_or(0);
    }
    Ok(all(cat)?
        .into_iter()
        .map(|(id, path)| RootInfo {
            id,
            online: path.is_dir(),
            path: path.to_string_lossy().into_owned(),
            photos: per_root.get(&id).copied().unwrap_or(0),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_whose_folder_is_gone_is_offline() {
        let dir = tempfile::tempdir().unwrap();
        let mut cat = Catalog::open(&dir.path().join("cat")).unwrap();
        let photos = dir.path().join("photos");
        std::fs::create_dir(&photos).unwrap();
        let (id, _) = add(&mut cat, &canonical(photos.to_str().unwrap()).unwrap()).unwrap();
        let listed = list(&cat).unwrap();
        assert_eq!((listed[0].id, listed[0].online), (id, true));
        std::fs::remove_dir(&photos).unwrap();
        assert!(!list(&cat).unwrap()[0].online);
    }
}
