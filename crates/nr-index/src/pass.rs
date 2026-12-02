//! One indexing pass over a root or some of its folders: new and changed files,
//! files gone missing or moved, and sidecars other apps changed.

use crate::batch::{Writer, Written};
use crate::events::{Event, Phase, Throttle};
use crate::indexer::{BATCH, Ctx, Progress, job, read_metas, reload_index, thumbs_phase};
use crate::meta::Meta;
use crate::scan::{self, Found, Known, Scope, Walked};
use crate::xmpdb::{self, Applied, Keywords};
use anyhow::Result;
use std::path::PathBuf;
use std::time::Duration;

pub(crate) fn index_pass(ctx: &Ctx, root: u32, scope: &Scope) -> Result<()> {
    let full = *scope == Scope::Full;
    let emit = |e| (ctx.events)(e);
    let mut w = Writer::open(&ctx.db, root)?;
    let root_path = PathBuf::from(&w.root_path);
    if !root_path.is_dir() {
        let ids = w.photo_ids()?;
        let state = w.file_state()?;
        let gone: Vec<u32> = ids.iter().copied().filter(|id| !state[id].0).collect();
        set_missing(ctx, &mut w, &gone, true)?;
        if !gone.is_empty() {
            emit(Event::Photos {
                added: 0,
                changed: gone.len() as u64,
            });
        }
        ctx.indexed(root);
        if full {
            emit(job(root, Phase::Done, ids.len() as u64, ids.len() as u64));
        }
        return Ok(());
    }
    if full && let Some(wt) = &ctx.watcher {
        wt.watch(root, &root_path);
    }
    let skip: Vec<PathBuf> = {
        let cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
        crate::roots::all(&cat)?
    }
    .into_iter()
    .map(|(_, p)| p)
    .filter(|p| p != &root_path && p.starts_with(&root_path))
    .collect();

    let mut th = Throttle::new(Duration::from_millis(100));
    let walked = scan::walk_scope(&root_path, scope, &skip, |n| {
        if full && th.ready(false) {
            emit(job(root, Phase::Scan, n as u64, n as u64));
        }
    });
    let n = walked.photos.len() as u64;
    if full {
        emit(job(root, Phase::Scan, n, n));
    }
    let known: Known = w
        .known()?
        .into_iter()
        .filter(|((rel, _), _)| scope.covers(rel))
        .collect();
    let state = w.file_state()?;
    let diff = scan::diff(walked.photos.clone(), known);
    let is_missing = |id: &u32| state.get(id).is_some_and(|s| s.0);

    let total = (diff.new.len() + diff.changed.len()) as u64;
    let mut progress = Progress::new(ctx, root, total, !full);
    let gone: Vec<u32> = diff
        .removed
        .iter()
        .copied()
        .filter(|id| !is_missing(id))
        .collect();
    set_missing(ctx, &mut w, &gone, true)?;
    let back: Vec<u32> = diff
        .same
        .iter()
        .chain(&diff.changed)
        .map(|(id, _)| *id)
        .filter(is_missing)
        .collect();
    set_missing(ctx, &mut w, &back, false)?;
    progress.step(0, 0, (gone.len() + back.len()) as u64);

    let mut sync = Sync::new(ctx, &walked);
    let mut check: Vec<(u32, Found)> = diff.same.iter().chain(&diff.changed).cloned().collect();
    let mut touched: Vec<u32> = Vec::new();
    let mut candidates = w.missing_candidates()?;
    for chunk in diff.new.chunks(BATCH) {
        let metas = read_metas(ctx, &root_path, chunk.iter());
        let (mut fresh, mut moved) = (Vec::new(), Vec::new());
        for (f, m) in chunk.iter().cloned().zip(metas) {
            let key = (f.name.clone(), f.size, m.capture_time.unwrap_or(f.mtime));
            match candidates.remove(&key) {
                Some(id) => moved.push((id, f)),
                None => fresh.push((f, m)),
            }
        }
        let mut written = w.write(&fresh, &[])?;
        let placed = w.reattach(&moved, &mut written)?;
        let mut keywords = Vec::new();
        for (row, (f, _)) in written.rows.iter_mut().zip(&fresh) {
            let applied = sync.new_photo(&w, row.id, f)?;
            if let Some(m) = applied.marks {
                row.marks = m;
            }
            if let Some(k) = applied.keywords {
                keywords.push((row.id, k));
            }
        }
        touched.extend(written.rows.iter().map(|r| r.id));
        touched.extend(placed.iter().map(|p| p.0));
        apply_written(ctx, &w, written, &placed);
        nr_catalog::geo_edit::fill_places(&ctx.cat)?;
        let mut cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
        for (id, paths) in keywords {
            xmpdb::replace_keywords(&mut cat, id, &paths)?;
        }
        drop(cat);
        check.extend(moved);
        progress.step(chunk.len() as u64, fresh.len() as u64, placed.len() as u64);
    }
    let mut reload = false;
    for chunk in diff.changed.chunks(BATCH) {
        let metas = read_metas(ctx, &root_path, chunk.iter().map(|(_, f)| f));
        let changed: Vec<(u32, Found, Meta)> = chunk
            .iter()
            .cloned()
            .zip(metas)
            .map(|((id, f), m)| (id, f, m))
            .collect();
        w.write(&[], &changed)?;
        touched.extend(chunk.iter().map(|(id, _)| *id));
        reload = true;
        progress.step(chunk.len() as u64, 0, chunk.len() as u64);
    }
    let synced = sync.known_photos(&w, &check, &state)?;
    progress.step(0, 0, synced);
    if reload {
        reload_index(ctx)?;
        nr_catalog::geo_edit::fill_places(&ctx.cat)?;
    }
    progress.flush();
    ctx.indexed(root);

    let ids = if full { w.photo_ids()? } else { touched };
    thumbs_phase(ctx, root, &ids, !full)?;
    if full {
        let n = ids.len() as u64;
        emit(job(root, Phase::Done, n, n));
    }
    Ok(())
}

fn set_missing(ctx: &Ctx, w: &mut Writer, ids: &[u32], missing: bool) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let ids = w.set_missing(ids, missing)?;
    let mut cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
    for id in &ids {
        if missing {
            cat.index.missing.insert(*id);
        } else {
            cat.index.missing.remove(id);
        }
    }
    Ok(())
}

/// Patches the in-memory index with new rows, new folders and moved photos.
fn apply_written(ctx: &Ctx, w: &Writer, written: Written, placed: &[(u32, u32)]) {
    let mut cat = ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
    for (id, parent, rel) in &written.folders {
        cat.index.add_folder(*id, *parent, &w.root_path, rel);
    }
    cat.index.append(written.rows);
    for &(id, folder) in placed {
        if let Some(&row) = cat.index.row_of.get(&id) {
            cat.index.folder[row as usize] = folder;
        }
        cat.index.missing.remove(&id);
    }
}

/// Reads sidecars found during a pass into the catalog.
struct Sync<'a> {
    ctx: &'a Ctx,
    walked: &'a Walked,
    kw: Option<Keywords>,
    dirty: Vec<u32>,
}

impl<'a> Sync<'a> {
    fn new(ctx: &'a Ctx, walked: &'a Walked) -> Sync<'a> {
        Sync {
            ctx,
            walked,
            kw: None,
            dirty: Vec::new(),
        }
    }

    fn sidecar(&self, f: &Found) -> Option<(String, i64)> {
        self.walked.dirs.get(&f.rel_dir)?.find(&f.name)
    }

    /// Reads and merges one sidecar into the catalog.
    fn read(&mut self, w: &Writer, id: u32, f: &Found, name: &str, mtime: i64) -> Result<Applied> {
        let path = PathBuf::from(&w.root_path).join(&f.rel_dir).join(name);
        let theirs = match std::fs::read_to_string(&path)
            .map_err(anyhow::Error::from)
            .and_then(|t| nr_xmp::read(&t))
        {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("unreadable sidecar {}: {e:#}", path.display());
                return Ok(Applied::default());
            }
        };
        let kw = match &mut self.kw {
            Some(k) => k,
            None => self.kw.insert(Keywords::load(w.conn())?),
        };
        let (applied, dirty) = xmpdb::sync_read(w.conn(), kw, id, &theirs, mtime)?;
        if dirty {
            self.dirty.push(id);
        }
        Ok(applied)
    }

    fn new_photo(&mut self, w: &Writer, id: u32, f: &Found) -> Result<Applied> {
        match self.sidecar(f) {
            Some((name, mtime)) => self.read(w, id, f, &name, mtime),
            None => Ok(Applied::default()),
        }
    }

    /// Re-reads sidecars whose mtime differs from the one last synced; returns how
    /// many photos changed, and queues writes for sidecars that lag the catalog.
    fn known_photos(
        &mut self,
        w: &Writer,
        photos: &[(u32, Found)],
        state: &std::collections::HashMap<u32, (bool, Option<i64>)>,
    ) -> Result<u64> {
        let mut changed = 0;
        for (id, f) in photos {
            let Some((name, mtime)) = self.sidecar(f) else {
                continue;
            };
            if state.get(id).and_then(|s| s.1) == Some(mtime) {
                continue;
            }
            let applied = self.read(w, *id, f, &name, mtime)?;
            let mut cat = self.ctx.cat.lock().unwrap_or_else(|e| e.into_inner());
            if let (Some(m), Some(&row)) = (applied.marks, cat.index.row_of.get(id)) {
                cat.index.marks[row as usize] = m;
            }
            if let Some(paths) = &applied.keywords {
                xmpdb::replace_keywords(&mut cat, *id, paths)?;
            }
            changed += (applied.marks.is_some() || applied.keywords.is_some()) as u64;
        }
        if let Some(q) = &self.ctx.xmp {
            q.push(&std::mem::take(&mut self.dirty));
        }
        Ok(changed)
    }
}
