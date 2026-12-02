//! Develop presets: a name and a (possibly partial) edit document kept as JSON.

use crate::{Catalog, now, org};
use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Preset {
    pub id: u32,
    pub name: String,
    pub doc: Value,
}

fn check_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(org::invalid("a preset needs a name"));
    }
    Ok(n.to_string())
}

fn check_doc(doc: &Value) -> Result<String> {
    if !doc.is_object() {
        return Err(org::invalid("a preset document is a JSON object"));
    }
    Ok(doc.to_string())
}

impl Catalog {
    pub fn presets(&self) -> Result<Vec<Preset>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, doc FROM presets ORDER BY name COLLATE NOCASE, id")?;
        let rows = stmt.query_map([], |r| {
            let doc: String = r.get(2)?;
            Ok(Preset {
                id: r.get(0)?,
                name: r.get(1)?,
                doc: serde_json::from_str(&doc).unwrap_or(Value::Null),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn preset(&self, id: u32) -> Result<Preset> {
        self.presets()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| org::not_found("preset", id))
    }

    pub fn create_preset(&mut self, name: &str, doc: &Value) -> Result<Preset> {
        let (name, json) = (check_name(name)?, check_doc(doc)?);
        self.conn.execute(
            "INSERT INTO presets (name, doc, created) VALUES (?1, ?2, ?3)",
            rusqlite::params![name, json, now()],
        )?;
        self.preset(self.conn.last_insert_rowid() as u32)
    }

    pub fn update_preset(
        &mut self,
        id: u32,
        name: Option<&str>,
        doc: Option<&Value>,
    ) -> Result<Preset> {
        let old = self.preset(id)?;
        let name = name.map(check_name).transpose()?.unwrap_or(old.name);
        let json = doc
            .map(check_doc)
            .transpose()?
            .unwrap_or(old.doc.to_string());
        self.conn.execute(
            "UPDATE presets SET name = ?2, doc = ?3 WHERE id = ?1",
            rusqlite::params![id, name, json],
        )?;
        self.preset(id)
    }

    pub fn delete_preset(&mut self, id: u32) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM presets WHERE id = ?1", [id])?
            == 0
        {
            return Err(org::not_found("preset", id));
        }
        Ok(())
    }
}
