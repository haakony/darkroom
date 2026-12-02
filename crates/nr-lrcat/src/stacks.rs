//! Stacks with Lightroom's top, and the record of virtual copies.

use crate::importer::{Importer, Target};
use crate::summary::push_capped;
use anyhow::Result;
use nr_catalog::Catalog;
use rusqlite::{OptionalExtension, params};

impl Importer<'_> {
    pub fn stacks(&mut self, cat: &mut Catalog) -> Result<()> {
        let lr = self.lr;
        for st in &lr.stacks {
            self.summary.stacks.lr += 1;
            self.summary.stacks.collapsed += st.collapsed as u64;
            let mut ids: Vec<u32> = Vec::new();
            let mut pending = 0;
            for (image, _) in &st.members {
                match self.photo(*image) {
                    Some(Target::Photo(p)) if !ids.contains(&p) => ids.push(p),
                    Some(Target::Pending) => pending += 1,
                    _ => {}
                }
            }
            let kept = !self.dry && ids.len() >= 2 && self.stack_kept(cat, st.id)?;
            let s = &mut self.summary.stacks;
            if ids.len() + pending < 2 {
                s.skipped += 1;
                continue;
            }
            if self.dry {
                s.created += 1;
                continue;
            }
            // Members come sorted by position, so the first matched one is Lightroom's top.
            let top = ids[0];
            if kept {
                s.kept += 1;
                continue;
            }
            let id = cat.create_stack(&ids, Some(top))?;
            cat.conn.execute(
                "INSERT OR REPLACE INTO lrcat_map (catalog, kind, lr_id, nr_id, stamp)
                 VALUES (?1, 'stack', ?2, ?3, ?4)",
                params![lr.key, st.id.to_string(), id, top.to_string()],
            )?;
            s.created += 1;
        }
        Ok(())
    }

    /// Whether an earlier import made this stack and it still holds the top it was given.
    fn stack_kept(&self, cat: &Catalog, lr_id: i64) -> Result<bool> {
        let row: Option<(u32, String)> = cat
            .conn
            .query_row(
                "SELECT nr_id, stamp FROM lrcat_map
                 WHERE catalog = ?1 AND kind = 'stack' AND lr_id = ?2",
                params![self.lr.key, lr_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((id, stamp)) = row else {
            return Ok(false);
        };
        let ix = &cat.index;
        let top = stamp.parse::<u32>().ok().and_then(|t| ix.row_of.get(&t));
        Ok(top.is_some_and(|&r| ix.stacks.of(r) == Some(id)))
    }

    /// Virtual copies are listed, not imported: they exist to hold Adobe develop settings.
    pub fn virtual_copies(&mut self) {
        // TODO(virtual copies): once the catalog has copies, make one per image with `master`
        // set, under the master's target, carrying its marks, keywords and collections.
        let by_id = self.lr.image_by_id();
        let v = &mut self.summary.virtual_copies;
        for img in self.lr.images.iter().filter(|i| i.master.is_some()) {
            v.count += 1;
            let file = img
                .master
                .and_then(|m| by_id.get(&m))
                .map_or(img.file_name.as_str(), |m| m.file_name.as_str());
            let copy = img.copy_name.as_deref().unwrap_or("Copy");
            push_capped(&mut v.names, format!("{file} ({copy})"));
        }
    }
}
