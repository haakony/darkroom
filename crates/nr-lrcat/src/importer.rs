//! The import, step by step, so a caller can index between adding roots and matching files
//! and can take the catalog lock per step rather than for the whole import.

use crate::labels;
use crate::paths::{self, Ours};
use crate::read::LrCatalog;
use crate::summary::{Count, RootOut, Summary, Unmapped, push_capped};
use anyhow::Result;
use nr_catalog::index::Flag;
use nr_catalog::{Catalog, MarkChange};
use nr_index::Format;
use std::collections::{BTreeMap, HashMap};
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
    pub summary: Summary,
    /// Per Lightroom root: where it is, whether on disk, and our root.
    pub(crate) roots: HashMap<i64, (PathBuf, bool, Option<u32>)>,
    /// Per Lightroom master image.
    pub(crate) targets: HashMap<i64, Target>,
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
            summary,
            roots: HashMap::new(),
            targets: HashMap::new(),
            ours: None,
        }
    }

    /// Finds each Lightroom root on disk and among our roots; adds the others unless this
    /// is a dry run. Returns our roots that are on disk, to index before `match_files`.
    pub fn roots(&mut self, cat: &mut Catalog) -> Result<Vec<u32>> {
        let ours = nr_index::roots::all(cat)?;
        let mut index = Vec::new();
        for r in &self.lr.roots {
            let (path, on_disk) = paths::locate(r, &self.lr.path);
            let found = ours.iter().find(|(_, p)| path.starts_with(p)).map(|o| o.0);
            let (id, status) = match (found, self.dry) {
                (Some(id), _) => (Some(id), "reused"),
                (None, true) => (None, "new"),
                (None, false) => (Some(nr_index::roots::add(cat, &path)?.0), "added"),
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
        Ok(index)
    }

    /// Matches every master image to our photos by path, keeping files that are not on
    /// disk as missing photos.
    pub fn match_files(&mut self, cat: &mut Catalog) -> Result<()> {
        let mut ours = paths::ours(cat, self.fold)?;
        let located: HashMap<i64, PathBuf> =
            self.roots.iter().map(|(&k, v)| (k, v.0.clone())).collect();
        let s = &mut self.summary.files;
        s.images = self.lr.images.len() as u64;
        let mut absent = Vec::new();
        for img in self.lr.images.iter().filter(|i| i.master.is_none()) {
            s.masters += 1;
            let Some(path) = paths::image_path(img, &located) else {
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
        self.marks(cat)?;
        self.keywords(cat)?;
        self.albums(cat)?;
        self.stacks(cat)?;
        self.virtual_copies();
        Ok(())
    }

    pub(crate) fn photo(&self, image: i64) -> Option<Target> {
        self.targets.get(&image).copied()
    }
}
