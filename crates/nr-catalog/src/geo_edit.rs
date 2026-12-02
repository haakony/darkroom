//! Writing locations: manual placement (undoable as ops kind `gps`) and filling in
//! place names for photos whose location has none yet.

use crate::org::invalid;
use crate::places::{self, Place};
use crate::{Catalog, history};
use anyhow::Result;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// A photo's location after a change, as `POST /api/geo/place` and undo reply.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GpsChange {
    pub id: u32,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub place: Option<Place>,
}

pub type GpsChanged = Vec<GpsChange>;

type At = Option<(f64, f64)>;

#[derive(Serialize, Deserialize)]
struct GpsOp {
    at: At,
    before: Vec<(u32, At)>,
}

/// Checks a location and brings its longitude into -180..180.
pub fn check(lat: f64, lon: f64) -> Result<(f64, f64)> {
    if !(lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat)) {
        return Err(invalid(format!("no such place: lat {lat}, lon {lon}")));
    }
    Ok((lat, (lon + 180.0).rem_euclid(360.0) - 180.0))
}

impl Catalog {
    /// Moves photos to `at`, or removes their location when `at` is `None`.
    pub fn place_photos(&mut self, ids: &[u32], at: At) -> Result<GpsChanged> {
        let at = at.map(|(lat, lon)| check(lat, lon)).transpose()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut before = Vec::with_capacity(ids.len());
        for &id in ids {
            if self.index.row_of.contains_key(&id) {
                before.push((id, read_at(&tx, id)?));
            }
        }
        let list: Vec<(u32, At)> = before.iter().map(|&(id, _)| (id, at)).collect();
        let placed = write(&tx, &list)?;
        let op = GpsOp { at, before };
        history::log(&tx, "gps", &serde_json::to_string(&op)?)?;
        tx.commit()?;
        Ok(self.patch_gps(placed))
    }

    pub(crate) fn patch_gps(&mut self, placed: GpsChanged) -> GpsChanged {
        for c in &placed {
            if let Some(&row) = self.index.row_of.get(&c.id) {
                let at = c.lat.zip(c.lon);
                self.index.geo.set(row as usize, at, c.place.as_ref());
            }
        }
        self.on_photos_changed(&placed.iter().map(|c| c.id).collect::<Vec<_>>());
        placed
    }

    pub fn photo_place(&self, id: u32) -> Result<Option<Place>> {
        let sql =
            "SELECT place_city, place_admin1, place_country, place_cc FROM photos WHERE id = ?1";
        let place = self
            .conn
            .query_row(sql, [id], |r| crate::geo::place_from(r, 0))
            .optional()?;
        Ok(place.flatten())
    }
}

fn read_at(tx: &Transaction, id: u32) -> Result<At> {
    let (lat, lon): (Option<f64>, Option<f64>) = tx.query_row(
        "SELECT gps_lat, gps_lon FROM photos WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(lat.zip(lon))
}

/// The locations to write for undoing (`undo`) or redoing a logged `gps` change.
pub(crate) fn plan(payload: &str, undo: bool) -> Result<Vec<(u32, At)>> {
    let op: GpsOp = serde_json::from_str(payload)?;
    Ok(op
        .before
        .into_iter()
        .map(|(id, old)| (id, if undo { old } else { op.at }))
        .collect())
}

/// Writes locations and their place names; the caller patches the index.
pub(crate) fn write(tx: &Transaction, list: &[(u32, At)]) -> Result<GpsChanged> {
    let g = places::global();
    let mut out = Vec::with_capacity(list.len());
    for &(id, at) in list {
        tx.prepare_cached("UPDATE photos SET gps_lat = ?2, gps_lon = ?3 WHERE id = ?1")?
            .execute(params![id, at.map(|a| a.0), at.map(|a| a.1)])?;
        let place = at.and_then(|(lat, lon)| g.nearest(lat, lon));
        if at.is_some() {
            write_place(tx, id, place.as_ref())?;
        }
        out.push(GpsChange {
            id,
            lat: at.map(|a| a.0),
            lon: at.map(|a| a.1),
            place,
        });
    }
    Ok(out)
}

/// Stores a place name; a looked-up location with no city near stores an empty code.
fn write_place(tx: &Transaction, id: u32, p: Option<&Place>) -> Result<()> {
    tx.prepare_cached(
        "UPDATE photos SET place_city = ?2, place_admin1 = ?3, place_country = ?4, place_cc = ?5
         WHERE id = ?1",
    )?
    .execute(params![
        id,
        p.map(|p| &p.city),
        p.and_then(|p| p.admin1.as_ref()),
        p.map(|p| &p.country),
        p.map_or("", |p| &p.cc),
    ])?;
    Ok(())
}

/// Photos looked up per catalog lock while filling place names.
const FILL_CHUNK: usize = 2000;

/// Gives every located photo without a place name one, a chunk per catalog lock, and
/// loads their locations into the index. Returns how many photos it looked up.
pub fn fill_places(cat: &Mutex<Catalog>) -> Result<usize> {
    let g = places::global();
    let mut done = 0;
    loop {
        let mut cat = cat.lock().unwrap_or_else(|e| e.into_inner());
        let tx = cat
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let todo: Vec<(u32, f64, f64)> = tx
            .prepare_cached(
                "SELECT id, gps_lat, gps_lon FROM photos
                 WHERE gps_lat IS NOT NULL AND gps_lon IS NOT NULL AND place_cc IS NULL LIMIT ?1",
            )?
            .query_map([FILL_CHUNK as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut placed = Vec::with_capacity(todo.len());
        for &(id, lat, lon) in &todo {
            let place = g.nearest(lat, lon);
            write_place(&tx, id, place.as_ref())?;
            placed.push((id, (lat, lon), place));
        }
        tx.commit()?;
        for (id, at, place) in &placed {
            if let Some(&row) = cat.index.row_of.get(id) {
                cat.index.geo.set(row as usize, Some(*at), place.as_ref());
            }
        }
        done += todo.len();
        if todo.len() < FILL_CHUNK {
            return Ok(done);
        }
        // The mutex is not fair: pause so requests waiting for the catalog get it first.
        drop(cat);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}
