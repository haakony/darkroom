//! The import, step by step, so a caller can index between adding roots and matching files
//! and can take the catalog lock per step rather than for the whole import.

use crate::folders::Choice;
use crate::labels;
use crate::paths::{self, Ours};
use crate::read::{LrCatalog, LrImage};
use crate::summary::{Count, RootOut, Summary, Unmapped, push_capped};
use anyhow::Result;
use nr_catalog::index::Flag;
use nr_catalog::{Catalog, MarkChange};
use nr_index::Format;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

/// What a Lightroom image became here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Photo(u32),
    /// Dry run: would be indexed or kept as missing; no id yet.
    Pending,
}

pub struct Importer<'a> {
    pub lr: &'a LrCatalog,
    pub dry: bool,
    pub fold: bool,
    /// Keep images found nowhere as missing photos (the default) rather than leave them out.
    pub keep_missing: bool,
    pub summary: Summary,
    /// Per Lightroom root: where it is, whether on disk, and our root.
    pub(crate) roots: HashMap<i64, (PathBuf, bool, Option<u32>)>,
    /// Per Lightroom master image.
    pub(crate) targets: HashMap<i64, Target>,
    /// What to do with Lightroom folders, by folded folder key (see `choose`).
    pub(crate) choices: HashMap<String, Choice>,
    /// Further copies of the same shot matched by name and time; they get its marks too.
    pub(crate) also: HashMap<i64, Vec<u32>>,
    pub(crate) ours: Option<Ours>,
}

impl<'a> Importer<'a> {
    pub fn new(lr: &'a LrCatalog, dry: bool) -> Importer<'a> {
        let summary = Summary {
            dry_run: dry,
            catalog: lr.path.to_string_lossy().into_owned(),
            version: lr.version.clone(),
            other_collections: lr.other_collections.clone(),
            ..Default::default()
        };
        Importer {
            lr,
            dry,
            fold: paths::fold_case(),
            keep_missing: true,
            summary,
            roots: HashMap::new(),
            targets: HashMap::new(),
            choices: HashMap::new(),
            also: HashMap::new(),
            ours: None,
        }
    }

    /// Finds each Lightroom root on disk and among our roots; adds the others found on disk
    /// unless this is a dry run. Returns our roots that are on disk, to index before
    /// `match_files`, which adds a root not on disk only if missing photos need it.
    pub fn roots(&mut self, cat: &mut Catalog) -> Result<Vec<u32>> {
        let ours = nr_index::roots::all(cat)?;
        let mut index = Vec::new();
        for r in &self.lr.roots {
            let (path, on_disk) = paths::locate(r, &self.lr.path);
            let found = ours.iter().find(|(_, p)| path.starts_with(p)).map(|o| o.0);
            let (id, status) = match (found, self.dry) {
                (Some(id), _) => (Some(id), "reused"),
                (None, false) if on_disk => (Some(nr_index::roots::add(cat, &path)?.0), "added"),
                (None, _) => (None, "new"),
            };
            if let (Some(id), true) = (id, on_disk)
                && !index.contains(&id)
            {
                index.push(id);
            }
            self.roots.insert(r.id, (path.clone(), on_disk, id));
            self.summary.roots.push(RootOut {
                lr_path: r.absolute_path.clone(),
                path: path.to_string_lossy().into_owned(),
                on_disk,
                id,
                status,
            });
        }
        // A chosen folder outside every root becomes a root, indexed before matching.
        for c in self.choices.values() {
            let Choice::To(dir) = c else { continue };
            let known = nr_index::roots::all(cat)?
                .iter()
                .any(|(_, p)| dir.starts_with(p));
            if known || self.dry || !dir.is_dir() {
                continue;
            }
            let id = nr_index::roots::add(cat, dir)?.0;
            if !index.contains(&id) {
                index.push(id);
            }
        }
        Ok(index)
    }

    /// Matches every master image to our photos by path, then by file name and capture
    /// time, keeping files found nowhere as missing photos.
    pub fn match_files(&mut self, cat: &mut Catalog) -> Result<()> {
        let mut ours = paths::ours(cat, self.fold)?;
        let located: HashMap<i64, PathBuf> =
            self.roots.iter().map(|(&k, v)| (k, v.0.clone())).collect();
        let s = &mut self.summary.files;
        s.images = self.lr.images.len() as u64;
        let mut absent = Vec::new();
        let lr_roots = crate::folders::root_paths(self.lr);
        for img in self.lr.images.iter().filter(|i| i.master.is_none()) {
            s.masters += 1;
            let folder = crate::folders::lr_folder(&lr_roots, img);
            let path = match self
                .choices
                .get(&paths::key(folder.as_deref().unwrap_or(""), true))
            {
                Some(Choice::Skip) => {
                    s.skipped += 1;
                    continue;
                }
                Some(Choice::To(dir)) => Some(dir.join(&img.file_name)),
                None => paths::image_path(img, &located),
            };
            let Some(path) = path else {
                continue;
            };
            let shown = path.to_string_lossy().into_owned();
            if let Some(&id) = ours.photos.get(&paths::key(&shown, self.fold)) {
                s.matched += 1;
                self.targets.insert(img.id, Target::Photo(id));
                continue;
            }
            let reason = if Format::from_path(&path).is_none() {
                s.unsupported += 1;
                "unsupported"
            } else if path.is_file() && self.dry {
                s.to_index += 1;
                self.targets.insert(img.id, Target::Pending);
                continue;
            } else if path.is_file() {
                s.not_indexed += 1;
                "not indexed"
            } else {
                absent.push((img, path));
                continue;
            };
            push_capped(
                &mut s.unmapped,
                Unmapped {
                    path: shown,
                    reason,
                },
            );
        }
        let absent = self.elsewhere(&ours, absent);
        let absent = self.need_roots(cat, absent)?;
        let made = crate::placeholder::add(cat, &absent, self.dry)?;
        for ((img, path), id) in absent.iter().zip(made) {
            let reason = match id {
                Some(t) => {
                    self.summary.files.missing += 1;
                    self.targets.insert(img.id, t);
                    "missing"
                }
                None => "no folder",
            };
            let path = path.to_string_lossy().into_owned();
            push_capped(&mut self.summary.files.unmapped, Unmapped { path, reason });
        }
        if !self.dry && self.summary.files.missing > 0 {
            ours = paths::ours(cat, self.fold)?;
        }
        self.ours = Some(ours);
        Ok(())
    }

    /// Ratings, flags and labels; Lightroom's unrated, unflagged and unlabelled leave ours as is.
    pub fn marks(&mut self, cat: &mut Catalog) -> Result<()> {
        let mut list = Vec::new();
        let mut unknown: BTreeMap<String, u64> = BTreeMap::new();
        let m = &mut self.summary.marks;
        for img in &self.lr.images {
            let Some(&t) = self.targets.get(&img.id) else {
                continue;
            };
            let mut c = MarkChange::default();
            if img.rating > 0 {
                c.rating = Some(img.rating);
                m.rated += 1;
            }
            match img.pick {
                1 => (c.flag, m.picked) = (Some(Flag::Pick), m.picked + 1),
                -1 => (c.flag, m.rejected) = (Some(Flag::Reject), m.rejected + 1),
                _ => {}
            }
            match labels::label(&img.label) {
                Some(0) => {}
                Some(l) => (c.label, m.labelled) = (Some(l), m.labelled + 1),
                None => *unknown.entry(img.label.trim().to_owned()).or_default() += 1,
            }
            if let Target::Photo(id) = t {
                for &also in self.also.get(&img.id).into_iter().flatten() {
                    list.push((also, c.clone()));
                }
                list.push((id, c));
            }
        }
        self.summary.unknown_labels = unknown
            .into_iter()
            .map(|(text, count)| Count { text, count })
            .collect();
        if !self.dry {
            self.summary.marks.changed = cat.import_marks(&list)?.len() as u64;
        }
        Ok(())
    }

    /// Every step after indexing, in order.
    pub fn finish(&mut self, cat: &mut Catalog) -> Result<()> {
        self.match_files(cat)?;
        self.folders();
        self.marks(cat)?;
        self.keywords(cat)?;
        self.albums(cat)?;
        self.stacks(cat)?;
        self.virtual_copies();
        Ok(())
    }

    /// Images not at Lightroom's path, matched by file name and capture time to our present
    /// photos; returns the rest.
    fn elsewhere<'i>(
        &mut self,
        ours: &Ours,
        absent: Vec<(&'i LrImage, PathBuf)>,
    ) -> Vec<(&'i LrImage, PathBuf)> {
        let mut left = Vec::new();
        for (img, path) in absent {
            let Some(ids) = paths::same_shot(ours, img, &path) else {
                left.push((img, path));
                continue;
            };
            let s = &mut self.summary.files;
            (s.matched, s.elsewhere) = (s.matched + 1, s.elsewhere + 1);
            s.copies += ids.len() as u64 - 1;
            self.targets.insert(img.id, Target::Photo(ids[0]));
            if ids.len() > 1 {
                self.also.insert(img.id, ids[1..].to_vec());
            }
        }
        left
    }

    /// Adds the roots not on disk that still-unmatched images need, unless they are left
    /// out; roots that no longer need adding read "unused".
    fn need_roots<'i>(
        &mut self,
        cat: &mut Catalog,
        absent: Vec<(&'i LrImage, PathBuf)>,
    ) -> Result<Vec<(&'i LrImage, PathBuf)>> {
        if !self.keep_missing {
            for (_, path) in &absent {
                self.summary.files.left_out += 1;
                let path = path.to_string_lossy().into_owned();
                let u = Unmapped {
                    path,
                    reason: "not found",
                };
                push_capped(&mut self.summary.files.unmapped, u);
            }
        }
        let absent = if self.keep_missing {
            absent
        } else {
            Vec::new()
        };
        let needed: HashSet<i64> = absent.iter().map(|(img, _)| img.root).collect();
        for (lr, out) in self.lr.roots.iter().zip(self.summary.roots.iter_mut()) {
            let Some(entry) = self.roots.get_mut(&lr.id) else {
                continue;
            };
            if entry.1 || entry.2.is_some() {
                continue;
            }
            if !needed.contains(&lr.id) {
                out.status = "unused";
            } else if !self.dry {
                let id = nr_index::roots::add(cat, &entry.0)?.0;
                (entry.2, out.id, out.status) = (Some(id), Some(id), "added");
            }
        }
        Ok(absent)
    }

    pub(crate) fn photo(&self, image: i64) -> Option<Target> {
        self.targets.get(&image).copied()
    }
}
