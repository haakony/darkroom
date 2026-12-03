//! Matching Lightroom's file paths to our photos.

use crate::read::{LrCatalog, LrImage, LrRoot};
use anyhow::Result;
use nr_catalog::Catalog;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Paths compare without case on Windows and macOS, whose disks usually ignore it.
pub fn fold_case() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

/// A path as a comparable key: forward slashes, no trailing slash, folded case if asked.
pub fn key(path: &str, fold: bool) -> String {
    let mut k = path.replace('\\', "/");
    while k.len() > 1 && k.ends_with('/') {
        k.pop();
    }
    if fold { k.to_lowercase() } else { k }
}

/// Where a Lightroom root folder is on this machine: its absolute path, else the path
/// relative to the catalog (a catalog moved together with its photos).
pub fn locate(root: &LrRoot, catalog: &Path) -> (PathBuf, bool) {
    let abs = PathBuf::from(root.absolute_path.trim_end_matches(['/', '\\']));
    if abs.is_dir() {
        return (canonical(&abs), true);
    }
    if let (Some(rel), Some(dir)) = (&root.relative_from_catalog, catalog.parent()) {
        let p = dir.join(rel.trim_end_matches(['/', '\\']));
        if !rel.is_empty() && p.is_dir() {
            return (canonical(&p), true);
        }
    }
    (abs, false)
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).map_or_else(|_| p.to_owned(), nr_index::roots::plain)
}

/// Each image's absolute path, given where its root folder was found.
pub fn image_path(img: &LrImage, roots: &HashMap<i64, PathBuf>) -> Option<PathBuf> {
    let root = roots.get(&img.root)?;
    let rel = img.path_from_root.trim_matches(['/', '\\']);
    let dir = if rel.is_empty() {
        root.clone()
    } else {
        root.join(rel)
    };
    Some(dir.join(&img.file_name))
}

/// Our photos by path key, and our folders with their keys.
pub struct Ours {
    pub photos: HashMap<String, u32>,
    pub folders: Vec<(u32, String)>,
    /// Present photos by lower-case file name and capture time, with their path keys, for
    /// files Lightroom knew at another path (another computer, a renamed share).
    pub shots: HashMap<(String, i64), Vec<(u32, String)>>,
    /// Each photo's folder id, and each folder's path as shown.
    pub photo_dir: HashMap<u32, u32>,
    pub dir_path: HashMap<u32, String>,
}

pub fn ours(cat: &Catalog, fold: bool) -> Result<Ours> {
    let (mut folders, mut dir_path, mut photo_dir) = (Vec::new(), HashMap::new(), HashMap::new());
    let mut dirs: HashMap<u32, PathBuf> = HashMap::new();
    let mut stmt = cat.conn.prepare(
        "SELECT f.id, r.path, f.rel_path FROM folders f JOIN roots r ON r.id = f.root_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, u32>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (id, root, rel) = row?;
        let p = if rel.is_empty() {
            PathBuf::from(root)
        } else {
            Path::new(&root).join(rel)
        };
        folders.push((id, key(&p.to_string_lossy(), fold)));
        dir_path.insert(id, p.to_string_lossy().into_owned());
        dirs.insert(id, p);
    }
    let (mut photos, mut shots) = (HashMap::new(), HashMap::<_, Vec<_>>::new());
    let mut stmt = cat.conn.prepare(
        "SELECT id, folder_id, file_name, capture_time, missing FROM photos
         WHERE synthetic = 0 AND master_id IS NULL ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, u32>(0)?,
            r.get::<_, u32>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, bool>(4)?,
        ))
    })?;
    for row in rows {
        let (id, folder, name, time, missing) = row?;
        let Some(d) = dirs.get(&folder) else { continue };
        photo_dir.insert(id, folder);
        let k = key(&d.join(&name).to_string_lossy(), fold);
        if let (Some(t), false) = (time, missing) {
            shots
                .entry((name.to_lowercase(), t))
                .or_default()
                .push((id, k.clone()));
        }
        photos.insert(k, id);
    }
    Ok(Ours {
        photos,
        folders,
        shots,
        photo_dir,
        dir_path,
    })
}

/// Our present photos with the image's file name and capture time; first the one whose
/// folders end most like Lightroom's `path` (D:/Pics/2019/a.jpg and /mnt/Pics/2019/a.jpg).
pub fn same_shot(ours: &Ours, img: &LrImage, path: &Path) -> Option<Vec<u32>> {
    let t = img.capture_time.as_deref().and_then(crate::time::capture)?;
    let found = ours.shots.get(&(img.file_name.to_lowercase(), t))?;
    let theirs = key(&path.to_string_lossy(), true);
    let alike = |k: &str| {
        let k = k.to_lowercase();
        let pairs = k.rsplit('/').zip(theirs.rsplit('/'));
        pairs.take_while(|(a, b)| a == b).count()
    };
    let mut ranked: Vec<_> = found.iter().map(|(id, k)| (alike(k), *id)).collect();
    ranked.sort_by_key(|&(n, id)| (std::cmp::Reverse(n), id));
    Some(ranked.into_iter().map(|(_, id)| id).collect())
}

/// Where each Lightroom root folder is, and whether it is on disk.
pub fn roots(lr: &LrCatalog) -> HashMap<i64, (PathBuf, bool)> {
    lr.roots
        .iter()
        .map(|r| (r.id, locate(r, &lr.path)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::key;

    #[test]
    fn keys_ignore_slash_style_and_maybe_case() {
        assert_eq!(key("C:\\Photos\\2019\\", false), "C:/Photos/2019");
        assert_eq!(key("/Users/Me/IMG_1.CR2", true), "/users/me/img_1.cr2");
        assert_eq!(key("/Users/Me/IMG_1.CR2", false), "/Users/Me/IMG_1.CR2");
        assert_eq!(key("/", false), "/");
    }
}
