//! Bulk writes for importers (Lightroom catalogs): marks and album members set in one go,
//! outside the undo history, since an import is not one user action to step back through.

use crate::albums::AlbumKind;
use crate::index::Marks;
use crate::org::{invalid, not_found};
use crate::{Catalog, MarkChange, album_edit, marks};
use anyhow::Result;
use rusqlite::TransactionBehavior;

impl Catalog {
    /// Gives each photo its own mark change; not undoable. Returns the photos that changed.
    pub fn import_marks(&mut self, list: &[(u32, MarkChange)]) -> Result<Vec<(u32, u8)>> {
        let mut after: Vec<(u32, Marks)> = Vec::with_capacity(list.len());
        for (id, c) in list {
            let Some(&row) = self.index.row_of.get(id) else {
                continue;
            };
            let old = self.index.marks[row as usize];
            let new = Marks::new(
                c.rating.unwrap_or(old.rating()),
                c.flag.unwrap_or(old.flag()),
                c.label.unwrap_or(old.label()),
            );
            if new != old {
                after.push((*id, new));
            }
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        marks::write(&tx, &after)?;
        tx.commit()?;
        let changed = self.patch(&after);
        self.on_present_photos_changed(changed.iter().map(|c| c.0));
        Ok(changed)
    }

    /// Runs the `photos_changed` hooks for the photos whose files are present.
    pub fn on_present_photos_changed(&self, ids: impl IntoIterator<Item = u32>) {
        let ids: Vec<u32> = ids
            .into_iter()
            .filter(|id| !self.index.missing.contains(id))
            .collect();
        self.on_photos_changed(&ids);
    }

    /// Appends the photos that are not yet in a manual album, in the order given; not
    /// undoable. Returns how many were added.
    pub fn import_album_photos(&mut self, album: u32, ids: &[u32]) -> Result<usize> {
        let a = &self.index.albums;
        match a.albums.get(&album) {
            None => return Err(not_found("album", album)),
            Some(al) if al.kind != AlbumKind::Manual => {
                return Err(invalid("photos can only be added to manual albums"));
            }
            Some(_) => {}
        }
        let members = a.members.get(&album);
        let mut last = members.and_then(|m| m.last()).map_or(0.0, |m| m.0);
        let rows: std::collections::HashSet<u32> =
            members.map_or_else(Default::default, |m| m.iter().map(|x| x.1).collect());
        let mut seen = std::collections::HashSet::new();
        let mut list = Vec::new();
        for (id, row) in self.index.rows_of(ids) {
            if !rows.contains(&row) && seen.insert(id) {
                last += 1.0;
                list.push((id, Some(last)));
            }
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        album_edit::write(&tx, album, &list)?;
        tx.commit()?;
        self.apply_positions(album, &list);
        Ok(list.len())
    }
}
