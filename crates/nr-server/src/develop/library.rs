//! Presets and LUTs: CRUD over the catalog, LUT import by path (stored by content hash).

use super::{Reply, blocking, with_cat};
use crate::AppState;
use axum::{
    Json,
    extract::{Path, State},
};
use nr_catalog::org;
use nr_image::EditDoc;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

type St = State<Arc<AppState>>;

const MAX_LUT_BYTES: u64 = 64 << 20;

pub async fn presets(State(st): St) -> Reply {
    with_cat(&st, |cat| Ok(serde_json::to_value(cat.presets()?)?))
        .await
        .map(Json)
}

#[derive(Deserialize)]
pub struct PresetIn {
    name: Option<String>,
    doc: Option<Value>,
}

fn check(doc: &Option<Value>) -> anyhow::Result<()> {
    if let Some(d) = doc {
        EditDoc::parse(d).map_err(|e| org::invalid(format!("{e:#}")))?;
    }
    Ok(())
}

pub async fn create_preset(State(st): St, Json(p): Json<PresetIn>) -> Reply {
    check(&p.doc)?;
    with_cat(&st, move |cat| {
        let name = p.name.unwrap_or_default();
        let doc = p.doc.unwrap_or_else(|| json!({}));
        Ok(serde_json::to_value(cat.create_preset(&name, &doc)?)?)
    })
    .await
    .map(Json)
}

pub async fn edit_preset(State(st): St, Path(id): Path<u32>, Json(p): Json<PresetIn>) -> Reply {
    check(&p.doc)?;
    with_cat(&st, move |cat| {
        let out = cat.update_preset(id, p.name.as_deref(), p.doc.as_ref())?;
        Ok(serde_json::to_value(out)?)
    })
    .await
    .map(Json)
}

pub async fn delete_preset(State(st): St, Path(id): Path<u32>) -> Reply {
    with_cat(&st, move |cat| {
        cat.delete_preset(id)?;
        Ok(json!({"ok": true}))
    })
    .await
    .map(Json)
}

pub async fn luts(State(st): St) -> Reply {
    with_cat(&st, |cat| Ok(serde_json::to_value(cat.luts()?)?))
        .await
        .map(Json)
}

/// 128-bit content hash (two FNV-1a passes with different offsets), hex.
fn hash(data: &[u8]) -> String {
    let fnv = |seed: u64| {
        data.iter().fold(seed, |h, &b| {
            (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01B3)
        })
    };
    format!(
        "{:016x}{:016x}",
        fnv(0xcbf2_9ce4_8422_2325),
        fnv(0x6c62_272e_07bb_0142)
    )
}

#[derive(Deserialize)]
pub struct LutIn {
    path: String,
}

/// Reads a `.cube` or HaldCLUT file (only read, never changed) into the catalog.
pub async fn import_lut(State(st): St, Json(req): Json<LutIn>) -> Reply {
    let parsed = blocking(move || {
        let path = std::path::PathBuf::from(req.path.trim());
        let meta = std::fs::metadata(&path)
            .map_err(|e| org::invalid(format!("cannot read {}: {e}", path.display())))?;
        if !meta.is_file() || meta.len() > MAX_LUT_BYTES {
            return Err(org::invalid("not a LUT file (or larger than 64 MB)"));
        }
        let bytes = std::fs::read(&path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lut = nr_image::cube::parse_file(&name, &bytes)
            .map_err(|e| org::invalid(format!("{e:#}")))?;
        let hald = !name.to_ascii_lowercase().ends_with(".cube");
        let kind = if hald { "hald" } else { lut.kind() };
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned());
        let title = lut
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .or(stem)
            .unwrap_or(name);
        Ok((
            title,
            kind.to_string(),
            lut.size() as u32,
            hash(&bytes),
            bytes,
        ))
    })
    .await?;
    with_cat(&st, move |cat| {
        let (title, kind, size, h, bytes) = parsed;
        let (info, new) = cat.add_lut(&title, &kind, size, &h, &bytes)?;
        let mut v = serde_json::to_value(info)?;
        v["new"] = json!(new);
        Ok(v)
    })
    .await
    .map(Json)
}

pub async fn delete_lut(State(st): St, Path(id): Path<u32>) -> Reply {
    let dev = st.develop.clone();
    with_cat(&st, move |cat| {
        cat.delete_lut(id)?;
        dev.forget_lut(id);
        Ok(json!({"ok": true}))
    })
    .await
    .map(Json)
}
