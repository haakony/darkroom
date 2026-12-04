//! Export as originals: each photo's file copied byte for byte under the export name, with
//! its `.xmp` sidecar beside it so ratings and keywords travel along. Sources are only read.

use super::Develop;
use super::export::ExportIn;
use anyhow::Context;
use nr_image::export::{create_new, date, file_stem};
use nr_index::sidecar::{self, DirList};
use std::collections::HashSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Copies photo `id`'s file into `folder`. A virtual copy whose file was already copied in
/// this export is not copied again.
pub fn copy(
    dev: &Develop,
    id: u32,
    seq: usize,
    folder: &Path,
    req: &ExportIn,
    copied: &mut HashSet<PathBuf>,
) -> anyhow::Result<()> {
    let src = dev.images.source(id)?.context("no such photo")?;
    anyhow::ensure!(!src.synthetic, "synthetic photos have no file");
    if !copied.insert(src.path.clone()) {
        return Ok(());
    }
    let info = dev
        .cat
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .photo(id)?
        .context("no such photo")?;
    let file_name = src
        .path
        .file_name()
        .context("no file name")?
        .to_string_lossy();
    let (stem_name, ext) = file_name.rsplit_once('.').unwrap_or((&file_name, ""));
    let when = info.capture_time.unwrap_or_else(nr_catalog::now);
    let stem = file_stem(&req.name, stem_name, seq, req.ids.len(), &date(when));
    let (path, file) = create_new(folder, &stem, ext)?;
    if let Err(e) = write_copy(&src.path, file) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    if let Err(e) = copy_sidecar(&src.path, &file_name, &path) {
        tracing::warn!("sidecar of {} not copied: {e:#}", src.path.display());
    }
    Ok(())
}

fn write_copy(from: &Path, mut to: File) -> anyhow::Result<()> {
    let mut input = File::open(from).with_context(|| format!("cannot read {}", from.display()))?;
    std::io::copy(&mut input, &mut to)?;
    to.flush()?;
    if let Ok(t) = input.metadata().and_then(|m| m.modified()) {
        let _ = to.set_modified(t);
    }
    to.sync_all()?;
    Ok(())
}

/// The source's sidecar, named the same way beside the copy (`IMG.ARW.xmp` or `IMG.xmp`).
fn copy_sidecar(src: &Path, file_name: &str, copy: &Path) -> anyhow::Result<()> {
    let Some(dir) = src.parent() else {
        return Ok(());
    };
    let Some((found, _)) = DirList::read(dir).find(file_name) else {
        return Ok(());
    };
    let copy_name = copy.file_name().context("no file name")?.to_string_lossy();
    let exact = found.eq_ignore_ascii_case(&sidecar::exact(file_name));
    let name = if exact {
        sidecar::exact(&copy_name)
    } else {
        sidecar::stem(&copy_name).context("no stem")?
    };
    let target = copy.with_file_name(name);
    let out = File::options()
        .write(true)
        .create_new(true)
        .open(&target)
        .with_context(|| format!("cannot create {}", target.display()))?;
    write_copy(&dir.join(found), out).inspect_err(|_| {
        let _ = std::fs::remove_file(&target);
    })
}
