//! Thumbnails as blobs in a few SQLite files, sharded by photo id so parallel
//! writers rarely wait on each other and the catalog folder holds no loose files.

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

pub const SHARDS: u32 = 16;

/// A stored thumbnail: the `thumb_ver` it was made for, and its JPEG bytes, or
/// `None` when the source could not be decoded (so it is not retried every scan).
pub type Stored = (u32, Option<Vec<u8>>);

pub struct ThumbStore {
    shards: Vec<Mutex<Connection>>,
}

impl ThumbStore {
    pub fn open(dir: &Path) -> Result<ThumbStore> {
        std::fs::create_dir_all(dir)?;
        let shards = (0..SHARDS)
            .map(|i| {
                let conn = Connection::open(dir.join(format!("thumbs-{i:02}.db")))?;
                conn.busy_timeout(std::time::Duration::from_secs(10))?;
                conn.execute_batch(
                    "PRAGMA journal_mode = WAL;
                     PRAGMA synchronous = NORMAL;
                     CREATE TABLE IF NOT EXISTS thumbs (
                         id   INTEGER PRIMARY KEY,
                         ver  INTEGER NOT NULL,
                         data BLOB
                     );",
                )?;
                Ok(Mutex::new(conn))
            })
            .collect::<Result<_>>()?;
        Ok(ThumbStore { shards })
    }

    fn shard(&self, id: u32) -> std::sync::MutexGuard<'_, Connection> {
        self.shards[(id % SHARDS) as usize]
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, id: u32) -> Result<Option<Stored>> {
        Ok(self
            .shard(id)
            .prepare_cached("SELECT ver, data FROM thumbs WHERE id = ?1")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    pub fn put(&self, id: u32, ver: u32, data: Option<&[u8]>) -> Result<()> {
        self.shard(id)
            .prepare_cached("INSERT OR REPLACE INTO thumbs (id, ver, data) VALUES (?1, ?2, ?3)")?
            .execute(params![id, ver, data])?;
        Ok(())
    }

    pub fn remove(&self, ids: &[u32]) -> Result<()> {
        for &id in ids {
            self.shard(id)
                .prepare_cached("DELETE FROM thumbs WHERE id = ?1")?
                .execute([id])?;
        }
        Ok(())
    }

    /// The version stored for every photo that has a thumbnail or a recorded failure.
    pub fn versions(&self) -> Result<HashMap<u32, u32>> {
        let mut out = HashMap::new();
        for s in &self.shards {
            let conn = s.lock().unwrap_or_else(|e| e.into_inner());
            let mut stmt = conn.prepare("SELECT id, ver FROM thumbs")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            for row in rows {
                let (id, ver) = row?;
                out.insert(id, ver);
            }
        }
        Ok(out)
    }
}
