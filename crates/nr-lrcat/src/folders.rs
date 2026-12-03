//! Lightroom folders: the choices a person makes for them (look in another folder, or skip
//! it) and, after matching, a report of where each folder's images were found here.

use crate::importer::{Importer, Target};
use crate::paths;
use crate::read::{LrCatalog, LrImage};
use crate::summary::{LIST_CAP, push_capped};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

/// What to do with one Lightroom folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Its files are in this folder here.
    To(PathBuf),
    /// Leave its images out.
    Skip,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FolderOut {
    /// Lightroom's folder: its root's path and the path from the root, no trailing slash.
    pub lr: String,
    /// Images with their own file in it.
    pub images: u64,
    /// Of `images`: matched to a photo here (or, in a dry run, to be indexed).
    pub found: u64,
    pub rated: u64,
    /// Our folder holding most of the found photos, and how many it holds.
    pub to: Option<String>,
    pub to_count: u64,
    /// Up to four found photos, for thumbnails.
    pub sample: Vec<u32>,
    /// "auto", "chosen" or "skipped".
    pub how: &'static str,
}

/// Lightroom's folder of `img` as shown and compared: forward slashes, no trailing slash.
pub fn lr_folder(roots: &HashMap<i64, String>, img: &LrImage) -> Option<String> {
    let root = roots.get(&img.root)?;
    let joined = format!("{root}/{}", img.path_from_root.trim_matches(['/', '\\']));
    Some(paths::key(&joined, false))
}

/// Lightroom root paths by id, without their trailing slash.
pub fn root_paths(lr: &LrCatalog) -> HashMap<i64, String> {
    let trim = |p: &str| p.trim_end_matches(['/', '\\']).to_owned();
    lr.roots
        .iter()
        .map(|r| (r.id, trim(&r.absolute_path)))
        .collect()
}

impl Importer<'_> {
    /// Sets what to do with Lightroom's folder `lr` (as `FolderOut::lr` shows it).
    pub fn choose(&mut self, lr: &str, choice: Choice) {
        self.choices.insert(paths::key(lr, true), choice);
    }

    pub(crate) fn choice(&self, folder: Option<&str>) -> Option<&Choice> {
        self.choices.get(&paths::key(folder?, true))
    }

    /// Per Lightroom folder, where its images were found; folders with images not found
    /// come first. Runs after `match_files`.
    pub fn folders(&mut self) {
        let roots = root_paths(self.lr);
        let mut by: HashMap<String, (FolderOut, HashMap<u32, u64>)> = HashMap::new();
        for img in self.lr.images.iter().filter(|i| i.master.is_none()) {
            let Some(lr) = lr_folder(&roots, img) else {
                continue;
            };
            let how = match self.choice(Some(lr.as_str())) {
                Some(Choice::To(_)) => "chosen",
                Some(Choice::Skip) => "skipped",
                None => "auto",
            };
            let (f, dirs) = by.entry(lr.clone()).or_insert_with(|| {
                let f = FolderOut {
                    lr,
                    how,
                    ..Default::default()
                };
                (f, HashMap::new())
            });
            f.images += 1;
            f.rated += u64::from(img.rating > 0);
            match self.targets.get(&img.id) {
                Some(Target::Photo(id)) => {
                    f.found += 1;
                    if f.sample.len() < 4 {
                        f.sample.push(*id);
                    }
                    let dir = self.ours.as_ref().and_then(|o| o.photo_dir.get(id));
                    if let Some(&d) = dir {
                        *dirs.entry(d).or_default() += 1;
                    }
                }
                Some(Target::Pending) => f.found += 1,
                None => {}
            }
        }
        let names = self.ours.as_ref().map(|o| &o.dir_path);
        let mut out: Vec<FolderOut> = by
            .into_values()
            .map(|(mut f, dirs)| {
                if let Some((d, n)) = dirs.into_iter().max_by_key(|&(d, n)| (n, u32::MAX - d)) {
                    f.to = names.and_then(|m| m.get(&d)).cloned();
                    f.to_count = n;
                }
                f
            })
            .collect();
        // Nothing found first, then partly found, then complete; bigger folders first in each.
        out.sort_by(|a, b| {
            let key = |f: &FolderOut| {
                (
                    f.found > 0,
                    f.found >= f.images,
                    std::cmp::Reverse(f.images),
                )
            };
            key(a).cmp(&key(b)).then_with(|| a.lr.cmp(&b.lr))
        });
        self.summary.folders.clear();
        for f in out.into_iter().take(LIST_CAP) {
            push_capped(&mut self.summary.folders, f);
        }
    }
}
