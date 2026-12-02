//! Edit documents, history, virtual copies and applying a document to many photos.

use super::{Reply, with_cat};
use crate::AppState;
use axum::{
    Json,
    extract::{Path, State},
};
use nr_catalog::{Catalog, org};
use nr_image::{EditDoc, doc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

type St = State<Arc<AppState>>;

/// The canonical JSON to store for a document, or `None` when it changes nothing.
fn stored(d: &EditDoc) -> Option<String> {
    (!d.is_identity()).then(|| d.to_value().to_string())
}

fn current(cat: &Catalog, id: u32) -> anyhow::Result<EditDoc> {
    match cat.edit(id)? {
        Some(s) => EditDoc::parse_str(&s),
        None => Ok(EditDoc::default()),
    }
}

fn bad(e: anyhow::Error) -> anyhow::Error {
    org::invalid(format!("{e:#}"))
}

pub async fn get_edit(State(st): St, Path(id): Path<u32>) -> Reply {
    with_cat(&st, move |cat| {
        if cat.photo(id)?.is_none() {
            return Err(org::not_found("photo", id));
        }
        Ok(match cat.edit(id)? {
            Some(s) => EditDoc::parse_str(&s)?.to_value(),
            None => Value::Null,
        })
    })
    .await
    .map(Json)
}

/// Saves `doc` (a bare document or `{doc, label?}`), labelled by what changed.
fn save(cat: &mut Catalog, id: u32, new: EditDoc, label: Option<String>) -> anyhow::Result<Value> {
    let old = current(cat, id)?;
    let label = label.unwrap_or_else(|| doc::label(&old, &new));
    let changed = cat.set_edits(&[(id, stored(&new))], &label)?;
    let info = cat.photo(id)?.ok_or_else(|| org::not_found("photo", id))?;
    Ok(
        json!({"edit_ver": info.edit_ver, "thumb_ver": info.thumb_ver,
        "changed": !changed.is_empty(), "label": label, "doc": new.to_value()}),
    )
}

pub async fn put_edit(State(st): St, Path(id): Path<u32>, Json(body): Json<Value>) -> Reply {
    let (doc_v, label) = match body.get("doc") {
        Some(d) => (
            d.clone(),
            body.get("label").and_then(Value::as_str).map(String::from),
        ),
        None => (body, None),
    };
    let new = EditDoc::parse(&doc_v).map_err(bad)?;
    with_cat(&st, move |cat| save(cat, id, new, label))
        .await
        .map(Json)
}

pub async fn history(State(st): St, Path(id): Path<u32>) -> Reply {
    with_cat(&st, move |cat| {
        if cat.photo(id)?.is_none() {
            return Err(org::not_found("photo", id));
        }
        Ok(serde_json::to_value(cat.edit_history(id)?)?)
    })
    .await
    .map(Json)
}

pub async fn restore(State(st): St, Path((id, n)): Path<(u32, u32)>) -> Reply {
    with_cat(&st, move |cat| {
        let entry = cat.edit_history(id)?.into_iter().find(|e| e.n == n);
        let (Some(entry), Some(saved)) = (entry, cat.history_doc(id, n)?) else {
            return Err(org::not_found("history step", n));
        };
        let new = match saved {
            Some(s) => EditDoc::parse_str(&s)?,
            None => EditDoc::default(),
        };
        save(cat, id, new, Some(format!("Restore: {}", entry.label)))
    })
    .await
    .map(Json)
}

/// Open views refetch after a copy appears or goes, like any other catalog change.
pub async fn virtual_copy(State(st): St, Path(id): Path<u32>) -> Reply {
    let out = with_cat(&st, move |cat| Ok(json!({"id": cat.virtual_copy(id)?}))).await?;
    let _ = st
        .events
        .send(json!({"type": "photos", "added": 1, "changed": 0}).to_string());
    Ok(Json(out))
}

pub async fn remove_virtual(State(st): St, Path(id): Path<u32>) -> Reply {
    with_cat(&st, move |cat| {
        cat.remove_virtual(id)?;
        Ok(json!({"ok": true}))
    })
    .await?;
    let _ = st
        .events
        .send(json!({"type": "photos", "added": 0, "changed": 1}).to_string());
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Merge,
    Replace,
}

#[derive(Deserialize)]
pub struct ApplyIn {
    ids: Vec<u32>,
    doc: Value,
    mode: Mode,
    #[serde(default)]
    label: Option<String>,
}

/// Pastes, syncs or applies a preset: saves every document now (one undo step), then
/// refreshes thumbnails in the background with `job` progress events.
pub async fn apply(State(st): St, Json(req): Json<ApplyIn>) -> Reply {
    if !req.doc.is_object() {
        return Err(org::invalid("doc must be a JSON object").into());
    }
    EditDoc::parse(&req.doc).map_err(bad)?;
    let dev = st.develop.clone();
    let job = dev.next_job();
    with_cat(&st, move |cat| {
        let mut changes = Vec::with_capacity(req.ids.len());
        for &id in &req.ids {
            if !cat.index.row_of.contains_key(&id) {
                continue;
            }
            let new = match req.mode {
                Mode::Replace => EditDoc::parse(&req.doc)?,
                Mode::Merge => {
                    EditDoc::parse(&doc::merge(&current(cat, id)?.to_value(), &req.doc))?
                }
            };
            changes.push((id, stored(&new)));
        }
        let label = req.label.unwrap_or_else(|| match req.mode {
            Mode::Merge => "Paste settings".into(),
            Mode::Replace => "Replace settings".into(),
        });
        *dev.pending_job.lock().unwrap() = Some(job);
        let changed = cat.set_edits(&changes, &label);
        dev.pending_job.lock().unwrap().take();
        let changed = changed?;
        if changed.is_empty() {
            dev.emit(json!({"type": "job", "kind": "apply", "job": job, "done": 0, "total": 0}));
        }
        Ok(json!({"job": job, "count": changed.len(), "changed": changed}))
    })
    .await
    .map(Json)
}
