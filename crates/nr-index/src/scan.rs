//! Walks a root folder and compares what it finds with the catalog by size and mtime.

use crate::Format;
use std::collections::HashMap;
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
    pub removed: Vec<u32>,
}

/// Every supported photo under `root`, skipping hidden entries and the folders in
/// `skip` (other roots). `progress` is called with the running count.
pub fn walk(root: &Path, skip: &[PathBuf], mut progress: impl FnMut(usize)) -> Vec<Found> {
    let mut out = Vec::new();
    let it = walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let hidden = e.depth() > 0 && e.file_name().to_string_lossy().starts_with('.');
            !hidden && !(e.depth() > 0 && skip.iter().any(|s| s == e.path()))
        });
    for entry in it.filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(format) = Format::from_path(entry.path()) else {
            continue;
        };
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Some(name) = entry.file_name().to_str() else {
            continue;
        };
        let rel_dir = entry
            .path()
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(rel_string)
            .unwrap_or_default();
        out.push(Found {
            rel_dir,
            name: name.to_owned(),
            size: meta.len(),
            mtime: mtime(&meta),
            format,
        });
        if out.len() % 256 == 0 {
            progress(out.len());
        }
    }
    progress(out.len());
    out
}

fn rel_string(p: &Path) -> String {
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

/// Splits what the walk found into new and changed files, and catalog ids whose
/// file is gone.
pub fn diff(found: Vec<Found>, mut known: Known) -> Diff {
    let mut d = Diff::default();
    for f in found {
        match known.remove(&(f.rel_dir.clone(), f.name.clone())) {
            None => d.new.push(f),
            Some((id, size, mtime)) => {
                if size != f.size || mtime != f.mtime {
                    d.changed.push((id, f));
                }
            }
        }
    }
    d.removed = known.into_values().map(|(id, _, _)| id).collect();
    d.removed.sort_unstable();
    d
}
