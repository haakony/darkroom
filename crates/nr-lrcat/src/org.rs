//! Keywords, collections and stacks, carried over through the catalog's own calls.

use crate::importer::{Importer, Target};
use crate::read::CollectionKind;
use crate::smart::{SmartCtx, translate};
use crate::summary::{Skipped, push_capped};
use anyhow::Result;
use nr_catalog::Catalog;
use nr_catalog::albums::AlbumKind;
use rusqlite::{OptionalExtension, params};
use std::collections::{BTreeSet, HashMap};

/// Our id for something an earlier import of this catalog made, with the stamp it had.
fn mapped(cat: &Catalog, key: &str, kind: &str, lr: i64) -> Result<Option<(u32, String)>> {
    Ok(cat
        .conn
        .query_row(
            "SELECT nr_id, stamp FROM lrcat_map WHERE catalog = ?1 AND kind = ?2 AND lr_id = ?3",
            params![key, kind, lr.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

fn remember(cat: &Catalog, key: &str, kind: &str, lr: i64, id: u32, stamp: &str) -> Result<()> {
    cat.conn.execute(
        "INSERT OR REPLACE INTO lrcat_map (catalog, kind, lr_id, nr_id, stamp)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![key, kind, lr.to_string(), id, stamp],
    )?;
    Ok(())
}

/// How many sets a collection sits inside.
fn depth<'a>(lr: &'a crate::read::LrCatalog, mut c: &'a crate::read::LrCollection) -> usize {
    let mut d = 0;
    while let Some(p) = c
        .parent
        .and_then(|p| lr.collections.iter().find(|x| x.id == p))
    {
        (c, d) = (p, d + 1);
        if d > lr.collections.len() {
            break;
        }
    }
    d
}

/// A keyword's names from the top level down.
fn segments(cat: &Catalog, id: u32) -> Vec<String> {
    let nodes = &cat.index.keywords.nodes;
    let mut out = Vec::new();
    let mut at = Some(id);
    while let Some(k) = at.and_then(|i| nodes.get(&i)) {
        out.push(k.name.clone());
        at = k.parent;
        if out.len() > nodes.len() {
            break;
        }
    }
    out.reverse();
    out
}

impl Importer<'_> {
    /// Lightroom keyword paths, added to each photo's own keywords (never removing any).
    pub fn keywords(&mut self, cat: &mut Catalog) -> Result<()> {
        let lr = self.lr;
        let by_id: HashMap<i64, &crate::read::LrKeyword> =
            lr.keywords.iter().map(|k| (k.id, k)).collect();
        let path = |mut id: i64| {
            let mut names = Vec::new();
            while let Some(k) = by_id.get(&id) {
                names.push(k.name.as_str());
                match k.parent {
                    Some(p) if names.len() <= by_id.len() => id = p,
                    _ => break,
                }
            }
            names.reverse();
            names
        };
        self.summary.keywords.lr = lr.keywords.len() as u64;
        let mut ours: HashMap<i64, Option<u32>> = HashMap::new();
        for k in &lr.keywords {
            let names = path(k.id);
            let mut parent = None;
            let mut found = true;
            for n in &names {
                parent = cat.index.keywords.find(parent, n);
                if parent.is_none() {
                    found = false;
                    break;
                }
            }
            let s = &mut self.summary.keywords;
            if found {
                s.existing += 1;
            } else {
                s.created += 1;
            }
            let id = match (self.dry, found) {
                (true, _) => parent,
                (false, _) => Some(cat.ensure_keyword(&names)?),
            };
            ours.insert(k.id, id);
        }
        let mut per_photo: HashMap<u32, BTreeSet<u32>> = HashMap::new();
        let mut pending = BTreeSet::new();
        for (image, kw) in &lr.image_keywords {
            match (self.photo(*image), ours.get(kw)) {
                (Some(Target::Photo(p)), Some(Some(k))) => {
                    for &also in self.also.get(image).into_iter().flatten() {
                        per_photo.entry(also).or_default().insert(*k);
                    }
                    per_photo.entry(p).or_default().insert(*k);
                }
                // Dry run: a keyword still to be made, or a photo still to be indexed.
                (Some(Target::Photo(p)), Some(None)) => {
                    per_photo.entry(p).or_default();
                    pending.insert(i64::from(p));
                }
                (Some(Target::Pending), Some(_)) => {
                    pending.insert(-image);
                }
                _ => {}
            }
        }
        let mut photos = pending.iter().filter(|&&p| p < 0).count() as u64;
        let mut changed = Vec::new();
        for (p, add) in per_photo {
            let mut set: BTreeSet<u32> = cat.photo_keywords(p)?.into_iter().collect();
            let before = set.len();
            set.extend(add);
            if set.len() == before && !pending.contains(&i64::from(p)) {
                continue;
            }
            photos += 1;
            if !self.dry {
                let paths: Vec<Vec<String>> = set.iter().map(|&k| segments(cat, k)).collect();
                cat.replace_photo_keywords(p, &paths)?;
                changed.push(p);
            }
        }
        self.summary.keywords.photos = photos;
        cat.on_present_photos_changed(changed);
        Ok(())
    }

    /// Collection sets, collections and translatable smart collections, parents first.
    pub fn albums(&mut self, cat: &mut Catalog) -> Result<()> {
        let lr = self.lr;
        let mut order: Vec<_> = lr.collections.iter().collect();
        order.sort_by_key(|c| (depth(lr, c), c.id));
        let mut keywords: Vec<(u32, String)> = cat
            .index
            .keywords
            .nodes
            .iter()
            .map(|(&id, k)| (id, k.name.clone()))
            .collect();
        if self.dry {
            // Keywords the import would create, so rules naming them count as translatable.
            keywords.extend(lr.keywords.iter().map(|k| (0, k.name.clone())));
        }
        let folders = self.ours.as_ref().map_or(vec![], |o| o.folders.clone());
        let ctx = SmartCtx {
            keywords: &keywords,
            folders: &folders,
            fold_case: self.fold,
        };
        let mut made: HashMap<i64, u32> = HashMap::new();
        for c in order {
            let (kind, name) = match c.kind {
                CollectionKind::Set => (AlbumKind::Set, "set"),
                CollectionKind::Manual => (AlbumKind::Manual, "manual"),
                CollectionKind::Smart => (AlbumKind::Smart, "smart"),
            };
            let spec = match c.kind {
                CollectionKind::Smart => match translate(c.rules.as_deref().unwrap_or(""), &ctx) {
                    Ok(s) => Some(s),
                    Err(reason) => {
                        let name = c.name.clone();
                        push_capped(&mut self.summary.smart_skipped, Skipped { name, reason });
                        continue;
                    }
                },
                _ => None,
            };
            let a = &mut self.summary.albums;
            match c.kind {
                CollectionKind::Set => a.sets += 1,
                CollectionKind::Manual => a.manual += 1,
                CollectionKind::Smart => a.smart += 1,
            }
            let parent = c.parent.and_then(|p| made.get(&p).copied());
            let old = mapped(cat, &lr.key, "album", c.id)?.filter(|(id, stamp)| {
                cat.index
                    .albums
                    .albums
                    .get(id)
                    .is_some_and(|al| al.kind == kind && al.created.to_string() == *stamp)
            });
            let id = match (old, self.dry) {
                (Some((id, _)), _) => {
                    a.reused += 1;
                    if !self.dry && spec.is_some() {
                        cat.edit_album(id, None, None, spec)?;
                    }
                    Some(id)
                }
                (None, true) => {
                    a.created += 1;
                    None
                }
                (None, false) => {
                    a.created += 1;
                    let id = cat.create_album(&c.name, kind, parent, spec)?;
                    let stamp = cat.index.albums.albums[&id].created.to_string();
                    remember(cat, &lr.key, "album", c.id, id, &stamp)?;
                    Some(id)
                }
            };
            if let Some(id) = id {
                made.insert(c.id, id);
            }
            if name == "manual" {
                self.members(cat, c.id, id)?;
            }
        }
        Ok(())
    }

    /// Adds a collection's photos to its album in Lightroom's order.
    fn members(&mut self, cat: &mut Catalog, coll: i64, album: Option<u32>) -> Result<()> {
        let mut ids = Vec::new();
        let mut pending = 0;
        for (c, image, _) in &self.lr.collection_images {
            if *c != coll {
                continue;
            }
            match self.photo(*image) {
                Some(Target::Photo(p)) => ids.push(p),
                Some(Target::Pending) => pending += 1,
                None if self
                    .lr
                    .images
                    .iter()
                    .any(|i| i.id == *image && i.master.is_some()) =>
                {
                    self.summary.virtual_copies.in_collections += 1;
                }
                None => {}
            }
        }
        let added = match album {
            Some(a) if !self.dry => cat.import_album_photos(a, &ids)?,
            Some(a) => {
                let members = cat.index.albums.members.get(&a);
                let rows: Vec<u32> = members.map_or(vec![], |m| m.iter().map(|x| x.1).collect());
                ids.iter()
                    .filter(|id| cat.index.row_of.get(id).is_none_or(|r| !rows.contains(r)))
                    .count()
            }
            None => ids.len(),
        };
        self.summary.albums.photos_added += (added + pending) as u64;
        Ok(())
    }
}
