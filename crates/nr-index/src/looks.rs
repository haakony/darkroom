//! Writes what thumbnailing learns about a photo (average colour, true aspect) back
//! to the catalog in batches, so thumbnail workers never wait on the database.

use crate::events::{Event, EventSink};
use anyhow::Result;
use nr_catalog::Catalog;
use rusqlite::{Connection, params};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Look {
    pub id: u32,
    pub color: u32,
    pub aspect: f32,
    /// The aspect differs from the catalog's, so views must refetch to re-lay out.
    pub reshaped: bool,
}

pub fn spawn(db: &Path, cat: Arc<Mutex<Catalog>>, events: EventSink) -> Result<Sender<Look>> {
    let conn = Connection::open(db)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("nr-looks".into())
        .spawn(move || run(conn, rx, cat, events))?;
    Ok(tx)
}

fn run(mut conn: Connection, rx: Receiver<Look>, cat: Arc<Mutex<Catalog>>, events: EventSink) {
    let mut open = true;
    while open {
        let mut batch = Vec::new();
        match rx.recv() {
            Ok(l) => batch.push(l),
            Err(_) => return,
        }
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(l) => batch.push(l),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    open = false;
                    break;
                }
            }
            if batch.len() >= 2000 {
                break;
            }
        }
        if let Err(e) = write(&mut conn, &batch) {
            tracing::warn!("saving thumbnail colours failed: {e:#}");
            continue;
        }
        let mut c = cat.lock().unwrap_or_else(|e| e.into_inner());
        for l in &batch {
            c.index.set_look(l.id, l.color, l.aspect);
        }
        drop(c);
        let reshaped = batch.iter().filter(|l| l.reshaped).count() as u64;
        if reshaped > 0 {
            events(Event::Photos {
                added: 0,
                changed: reshaped,
            });
        }
    }
}

fn write(conn: &mut Connection, batch: &[Look]) -> Result<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    {
        let mut stmt =
            tx.prepare_cached("UPDATE photos SET avg_color = ?2, aspect = ?3 WHERE id = ?1")?;
        for l in batch {
            stmt.execute(params![l.id, l.color, l.aspect as f64])?;
        }
    }
    tx.commit()?;
    Ok(())
}
