//! GPS columns of the in-memory index, the place names per row for `Filter.text`,
//! and the `bbox` / `has_gps` filter conditions.

use crate::index::PhotoIndex;
use crate::org::RowLookup;
use crate::places::Place;
use crate::view::Filter;
use anyhow::Result;
use rusqlite::Connection;
use std::collections::HashMap;

#[derive(Default)]
pub struct GeoCols {
    /// Degrees; NaN when the photo has no location.
    pub lat: Vec<f32>,
    pub lon: Vec<f32>,
    /// Web Mercator position scaled to the full u32 range, for clustering.
    pub mx: Vec<u32>,
    pub my: Vec<u32>,
    /// Per row: index into `places`, 0 when the photo has no place name.
    place: Vec<u32>,
    /// Lower-cased "city, admin1, country" for text matching; entry 0 is empty.
    places: Vec<String>,
    place_ids: HashMap<String, u32>,
    /// Locations set since the catalog opened, so a reload can see it missed some.
    pub(crate) edits: u64,
}

/// Mercator latitude limit, where the square world map ends.
pub const MAX_LAT: f64 = 85.051_128_78;

pub fn mercator(lat: f64, lon: f64) -> (u32, u32) {
    let x = (lon + 180.0).rem_euclid(360.0) / 360.0;
    let s = lat.clamp(-MAX_LAT, MAX_LAT).to_radians().sin();
    let y = 0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * std::f64::consts::PI);
    let scale = |v: f64| (v * 4_294_967_296.0).clamp(0.0, u32::MAX as f64) as u32;
    (scale(x), scale(y))
}

/// Inverse of `mercator` for fractional positions in 0..1.
pub fn unmercator(x: f64, y: f64) -> (f64, f64) {
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y))
        .sinh()
        .atan()
        .to_degrees();
    (lat, x * 360.0 - 180.0)
}

impl GeoCols {
    /// Grows every column to `n` rows of photos without a location.
    pub fn grow(&mut self, n: usize) {
        if self.places.is_empty() {
            self.places.push(String::new());
        }
        self.lat.resize(n, f32::NAN);
        self.lon.resize(n, f32::NAN);
        self.mx.resize(n, 0);
        self.my.resize(n, 0);
        self.place.resize(n, 0);
    }

    pub fn edits(&self) -> u64 {
        self.edits
    }

    pub fn has(&self, row: usize) -> bool {
        !self.lat[row].is_nan()
    }

    /// Sets a row's location (or clears it) and its place name.
    pub fn set(&mut self, row: usize, at: Option<(f64, f64)>, place: Option<&Place>) {
        self.edits += 1;
        let Some((lat, lon)) = at else {
            (self.lat[row], self.lon[row], self.place[row]) = (f32::NAN, f32::NAN, 0);
            return;
        };
        let ix = self.intern(place);
        self.set_at(row, lat, lon, ix);
    }

    fn set_at(&mut self, row: usize, lat: f64, lon: f64, place: u32) {
        (self.lat[row], self.lon[row]) = (lat as f32, lon as f32);
        (self.mx[row], self.my[row]) = mercator(lat, lon);
        self.place[row] = place;
    }

    fn intern(&mut self, place: Option<&Place>) -> u32 {
        let Some(p) = place else { return 0 };
        let a = p.admin1.as_deref().unwrap_or("");
        let text = format!("{}, {a}, {}", p.city, p.country).to_lowercase();
        if let Some(&i) = self.place_ids.get(&text) {
            return i;
        }
        let i = self.places.len() as u32;
        self.places.push(text.clone());
        self.place_ids.insert(text, i);
        i
    }

    /// Sets `hit` for rows whose city, first-level division or country contains `needle`.
    pub fn text_hits(&self, needle: &str, hit: &mut [bool]) {
        let needle = needle.to_lowercase();
        let ok: Vec<bool> = self
            .places
            .iter()
            .enumerate()
            .map(|(i, p)| i != 0 && p.contains(&needle))
            .collect();
        if !ok.contains(&true) {
            return;
        }
        for (h, &p) in hit.iter_mut().zip(&self.place) {
            *h = *h || ok[p as usize];
        }
    }
}

/// Fills the geo columns from the catalog for an index whose other columns are loaded.
pub fn load(ix: &mut PhotoIndex, conn: &Connection) -> Result<()> {
    let mut geo = GeoCols::default();
    geo.grow(ix.ids.len());
    let rows = RowLookup::new(ix);
    let mut stmt = conn.prepare(
        "SELECT id, gps_lat, gps_lon, place_city, place_admin1, place_country, place_cc
         FROM photos WHERE gps_lat IS NOT NULL AND gps_lon IS NOT NULL",
    )?;
    let mut q = stmt.query([])?;
    // Place index by the raw column text, so most rows need no allocation.
    let (mut seen, mut key) = (HashMap::<String, u32>::new(), String::new());
    while let Some(r) = q.next()? {
        let Some(row) = rows.get(r.get(0)?) else {
            continue;
        };
        key.clear();
        for c in 3..7 {
            key.push_str(r.get_ref(c)?.as_str_or_null()?.unwrap_or(""));
            key.push('\0');
        }
        let place = match seen.get(&key) {
            Some(&i) => i,
            None => {
                let i = geo.intern(place_from(r, 3)?.as_ref());
                seen.insert(key.clone(), i);
                i
            }
        };
        geo.set_at(row as usize, r.get(1)?, r.get(2)?, place);
    }
    ix.geo = geo;
    Ok(())
}

/// A place from four columns (city, admin1, country, cc) starting at `at`.
pub(crate) fn place_from(r: &rusqlite::Row, at: usize) -> rusqlite::Result<Option<Place>> {
    let cc: Option<String> = r.get(at + 3)?;
    Ok(match cc.filter(|c| !c.is_empty()) {
        None => None,
        Some(cc) => Some(Place {
            city: r.get::<_, Option<String>>(at)?.unwrap_or_default(),
            admin1: r.get(at + 1)?,
            country: r.get::<_, Option<String>>(at + 2)?.unwrap_or_default(),
            cc,
        }),
    })
}

/// A west, south, east, north box; `west > east` crosses the antimeridian.
#[derive(Clone, Copy, Debug)]
pub struct LonLatBox {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
    /// Every longitude (the box is 360 degrees wide or more).
    pub all_lon: bool,
}

impl LonLatBox {
    /// Normalises longitudes into -180..180, so a map showing several copies of the
    /// world, or a box past the antimeridian, still means the right longitudes.
    pub fn new([w, s, e, n]: [f64; 4]) -> LonLatBox {
        let norm = |v: f64| (v + 180.0).rem_euclid(360.0) - 180.0;
        let all_lon = !w.is_finite() || !e.is_finite() || e - w >= 360.0;
        LonLatBox {
            west: if all_lon { -180.0 } else { norm(w) },
            east: if all_lon { 180.0 } else { norm(e) },
            south: s.min(n),
            north: n.max(s),
            all_lon,
        }
    }

    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let lon_ok = self.all_lon
            || if self.west <= self.east {
                (self.west..=self.east).contains(&lon)
            } else {
                lon >= self.west || lon <= self.east
            };
        lon_ok && (self.south..=self.north).contains(&lat)
    }
}

/// The filter's location conditions, if it has any.
pub(crate) struct GeoTest {
    has: Option<bool>,
    bbox: Option<LonLatBox>,
}

impl GeoTest {
    pub fn new(f: &Filter) -> Option<GeoTest> {
        let bbox = f.bbox.map(LonLatBox::new);
        (f.has_gps.is_some() || bbox.is_some()).then_some(GeoTest {
            has: f.has_gps,
            bbox,
        })
    }

    pub fn pass(&self, g: &GeoCols, row: usize) -> bool {
        let has = g.has(row);
        self.has.is_none_or(|h| h == has)
            && self
                .bbox
                .is_none_or(|b| has && b.contains(g.lat[row] as f64, g.lon[row] as f64))
    }
}
