//! Walks a root folder, or some folders of it, and compares what it finds with the
//! catalog by size and mtime. Sidecars seen on the way are listed per folder.

use crate::Format;
use crate::sidecar::DirList;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Folder relative to the root, '/'-separated, "" for the root itself.
    pub rel_dir: String,
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub format: Format,
}

/// A photo the catalog already has: id, size and mtime.
pub type Known = HashMap<(String, String), (u32, u64, i64)>;

#[derive(Debug, Default)]
pub struct Diff {
    pub new: Vec<Found>,
    pub changed: Vec<(u32, Found)>,
    /// Found where the catalog has it, unchanged.
    pub same: Vec<(u32, Found)>,
    pub removed: Vec<u32>,
}

/// The part of a root one pass covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Full,
    /// Relative folders, each with whether its subfolders are included.
    Dirs(BTreeMap<String, bool>),
}

impl Scope {
    pub fn covers(&self, rel_dir: &str) -> bool {
        match self {
            Scope::Full => true,
            Scope::Dirs(dirs) => dirs.iter().any(|(d, &rec)| {
                rel_dir == d || (rec && (d.is_empty() || rel_dir.starts_with(&format!("{d}/"))))
            }),
        }
    }

    /// Widens `self` to also cover `other`.
    pub fn add(&mut self, other: Scope) {
        match (&mut *self, other) {
            (Scope::Full, _) => {}
            (_, Scope::Full) => *self = Scope::Full,
            (Scope::Dirs(a), Scope::Dirs(b)) => {
                for (d, rec) in b {
                    let e = a.entry(d).or_insert(false);
                    *e |= rec;
                }
            }
        }
    }
}

pub struct Walked {
    pub photos: Vec<Found>,
    /// Photos and `.xmp` files per relative folder, for sidecar lookups.
    pub dirs: HashMap<String, DirList>,
}

fn is_xmp(name: &str) -> bool {
    name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".xmp")
}

/// Every supported photo under `root`, skipping hidden entries and the folders in
/// `skip` (other roots). `progress` is called with the running count.
pub fn walk(root: &Path, skip: &[PathBuf], progress: impl FnMut(usize)) -> Vec<Found> {
    walk_scope(root, &Scope::Full, skip, progress).photos
}

pub fn walk_scope(
    root: &Path,
    scope: &Scope,
    skip: &[PathBuf],
    mut progress: impl FnMut(usize),
) -> Walked {
    let starts: Vec<(PathBuf, usize)> = match scope {
        Scope::Full => vec![(root.to_owned(), usize::MAX)],
        Scope::Dirs(dirs) => dirs
            .iter()
            .filter(|(d, _)| !d.split('/').any(|c| c.starts_with('.')))
            .map(|(d, &rec)| (root.join(d), if rec { usize::MAX } else { 1 }))
            .collect(),
    };
    let mut out = Walked {
        photos: Vec::new(),
        dirs: HashMap::new(),
    };
    let mut seen = HashSet::new();
    for (start, depth) in starts {
        if !start.is_dir() {
            continue;
        }
        let it = walkdir::WalkDir::new(&start)
            .follow_links(false)
            .max_depth(depth)
            .into_iter()
            .filter_entry(|e| {
                let hidden = e.depth() > 0 && e.file_name().to_string_lossy().starts_with('.');
                !hidden && !(e.depth() > 0 && skip.iter().any(|s| s == e.path()))
            });
        for entry in it.filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str() else {
                continue;
            };
            let format = Format::from_path(entry.path());
            if format.is_none() && !is_xmp(name) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let rel_dir = entry
                .path()
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(rel_string)
                .unwrap_or_default();
            if !seen.insert((rel_dir.clone(), name.to_owned())) {
                continue;
            }
            let mtime = mtime(&meta);
            out.dirs
                .entry(rel_dir.clone())
                .or_default()
                .add(name, mtime);
            let Some(format) = format else { continue };
            out.photos.push(Found {
                rel_dir,
                name: name.to_owned(),
                size: meta.len(),
                mtime,
                format,
            });
            if out.photos.len().is_multiple_of(256) {
                progress(out.photos.len());
            }
        }
    }
    progress(out.photos.len());
    out
}

pub fn rel_string(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn mtime(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Splits what the walk found into new, changed and unchanged files, and catalog
/// ids whose file is gone.
pub fn diff(found: Vec<Found>, mut known: Known) -> Diff {
    let mut d = Diff::default();
    for f in found {
        match known.remove(&(f.rel_dir.clone(), f.name.clone())) {
            None => d.new.push(f),
            Some((id, size, mtime)) => {
                if size != f.size || mtime != f.mtime {
                    d.changed.push((id, f));
                } else {
                    d.same.push((id, f));
                }
            }
        }
    }
    d.removed = known.into_values().map(|(id, _, _)| id).collect();
    d.removed.sort_unstable();
    d
}
