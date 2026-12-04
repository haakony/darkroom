//! `POST /api/export`: renders photos at full quality (or copies the originals) into one
//! chosen folder, never overwriting, with `export` progress events.

use super::{Develop, Reply};
use crate::AppState;
use anyhow::Context;
use axum::{Json, extract::State};
use nr_catalog::org;
use nr_image::export::{Metadata, create_new, date, exif_block, file_stem};
use nr_image::output::{OutFormat, encode};
use nr_image::render::Params;
use nr_image::{EditDoc, tone::Base};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Deserialize, Clone)]
pub struct ExportIn {
    pub ids: Vec<u32>,
    pub format: ExportFormat,
    #[serde(default = "quality")]
    pub quality: u8,
    #[serde(default)]
    pub long_edge: Option<u32>,
    pub folder: String,
    #[serde(default = "name")]
    pub name: String,
    #[serde(default = "metadata")]
    pub metadata: Metadata,
}

/// A rendered format, or the original file as it is.
#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Jpeg,
    Tiff,
    Png,
    Original,
}

impl ExportFormat {
    fn rendered(self) -> Option<OutFormat> {
        match self {
            ExportFormat::Jpeg => Some(OutFormat::Jpeg),
            ExportFormat::Tiff => Some(OutFormat::Tiff),
            ExportFormat::Png => Some(OutFormat::Png),
            ExportFormat::Original => None,
        }
    }
}

fn quality() -> u8 {
    90
}
fn name() -> String {
    "{name}".into()
}
fn metadata() -> Metadata {
    Metadata::All
}

pub async fn export(State(st): State<Arc<AppState>>, Json(req): Json<ExportIn>) -> Reply {
    let folder = PathBuf::from(req.folder.trim());
    if !folder.is_absolute() {
        return Err(org::invalid("the export folder must be an absolute path").into());
    }
    if req.ids.is_empty() {
        return Err(org::invalid("nothing to export").into());
    }
    let dev = st.develop.clone();
    let job = dev.next_job();
    std::thread::Builder::new()
        .name(format!("nr-export-{job}"))
        .spawn(move || run(&dev, job, &folder, &req))?;
    Ok(Json(json!({"job": job})))
}

fn run(dev: &Develop, job: u32, folder: &Path, req: &ExportIn) {
    let total = req.ids.len();
    let mut failed = 0;
    let emit = |done: usize, failed: usize| {
        dev.emit(
            json!({"type": "export", "job": job, "done": done, "total": total,
            "failed": failed}),
        );
    };
    emit(0, 0);
    if let Err(e) = std::fs::create_dir_all(folder) {
        tracing::warn!("export folder {}: {e}", folder.display());
        emit(total, total);
        return;
    }
    let mut copied = HashSet::new();
    for (i, &id) in req.ids.iter().enumerate() {
        let done = match req.format.rendered() {
            Some(format) => one(dev, id, i + 1, folder, req, format).map(drop),
            None => super::original::copy(dev, id, i + 1, folder, req, &mut copied),
        };
        if let Err(e) = done {
            tracing::warn!("export of photo {id} failed: {e:#}");
            failed += 1;
        }
        emit(i + 1, failed);
    }
}

/// Renders one photo from a full-resolution decode and writes it under a free name.
fn one(
    dev: &Develop,
    id: u32,
    seq: usize,
    folder: &Path,
    req: &ExportIn,
    format_out: OutFormat,
) -> anyhow::Result<PathBuf> {
    let src = dev.images.source(id)?.context("no such photo")?;
    anyhow::ensure!(!src.synthetic, "synthetic photos have no file");
    let format = src.format.context("unknown format")?;
    let doc = EditDoc::parse_str(src.edit.as_deref().unwrap_or("null"))?;
    let info = dev
        .cat
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .photo(id)?
        .context("no such photo")?;
    let lin = nr_image::linear::load_linear(
        &src.path,
        format,
        src.orientation,
        u32::MAX,
        dev.raw.as_ref(),
    )?;
    let lut = doc.lut.and_then(|l| dev.lut(l.id));
    let p = Params {
        doc: &doc,
        lut: lut.as_deref(),
        base: Base::for_origin(lin.origin),
        edge: req.long_edge.filter(|&e| e > 0),
    };
    let out = nr_image::render(&lin.img, lin.full, &p);
    drop(lin);
    let exif = exif_block(&src.path, req.metadata);
    let bytes = encode(&out, format_out, req.quality, exif)?;
    let stem_name = src
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let when = info.capture_time.unwrap_or_else(nr_catalog::now);
    let stem = file_stem(&req.name, &stem_name, seq, req.ids.len(), &date(when));
    let (path, mut file) = create_new(folder, &stem, format_out.ext())?;
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    if let Err(e) = written {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(e.into());
    }
    Ok(path)
}
