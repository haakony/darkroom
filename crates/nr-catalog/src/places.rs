//! Offline place names: the GeoNames cities table in `assets/geonames`, searched for
//! the nearest city with a k-d tree over points on the unit sphere.

use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

const ASSET: &[u8] = include_bytes!("../../../assets/geonames/cities5000.tsv.gz");

/// Photos farther than this from every city in the table get no place.
pub const MAX_KM: f64 = 200.0;
const EARTH_KM: f64 = 6371.0;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Place {
    pub city: String,
    pub admin1: Option<String>,
    pub country: String,
    /// ISO 3166-1 alpha-2 country code.
    pub cc: String,
}

struct City {
    p: [f32; 3],
    name: Box<str>,
    country: u16,
    admin: u16,
}

#[derive(Default)]
pub struct Gazetteer {
    /// Ordered as an implicit k-d tree: each range's middle element splits it.
    cities: Vec<City>,
    countries: Vec<(String, String)>,
    admins: Vec<String>,
}

/// The table built into the binary, parsed on first use.
pub fn global() -> &'static Gazetteer {
    static G: OnceLock<Gazetteer> = OnceLock::new();
    G.get_or_init(|| Gazetteer::from_gz(ASSET).expect("built-in places table"))
}

pub fn unit(lat: f64, lon: f64) -> [f32; 3] {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    [
        (la.cos() * lo.cos()) as f32,
        (la.cos() * lo.sin()) as f32,
        la.sin() as f32,
    ]
}

fn dist2(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum()
}

impl Gazetteer {
    pub fn from_gz(gz: &[u8]) -> Result<Gazetteer> {
        let mut text = String::new();
        flate2::read::GzDecoder::new(gz).read_to_string(&mut text)?;
        Gazetteer::parse(&text)
    }

    /// Lines: `C cc name`, `A cc.code name`, then `lat lon name cc admin1code`, tab-separated.
    pub fn parse(text: &str) -> Result<Gazetteer> {
        let mut g = Gazetteer {
            admins: vec![String::new()],
            ..Default::default()
        };
        let mut country_ix: HashMap<&str, u16> = HashMap::new();
        let mut admin_ix: HashMap<&str, u16> = HashMap::new();
        for (n, line) in text.lines().enumerate() {
            let cols: Vec<&str> = line.split('\t').collect();
            match cols.as_slice() {
                [] | [""] => {}
                [c, ..] if c.starts_with('#') => {}
                ["C", cc, name] => {
                    country_ix.insert(cc, g.countries.len() as u16);
                    g.countries.push((cc.to_string(), name.to_string()));
                }
                ["A", code, name] => {
                    admin_ix.insert(code, g.admins.len() as u16);
                    g.admins.push(name.to_string());
                }
                [lat, lon, name, cc, admin] => {
                    let (lat, lon): (f64, f64) = (lat.parse()?, lon.parse()?);
                    let country = *country_ix
                        .get(cc)
                        .with_context(|| format!("line {}: unknown country {cc}", n + 1))?;
                    let key = format!("{cc}.{admin}");
                    g.cities.push(City {
                        p: unit(lat, lon),
                        name: (*name).into(),
                        country,
                        admin: admin_ix.get(key.as_str()).copied().unwrap_or(0),
                    });
                }
                _ => bail!("line {}: cannot read {line:?}", n + 1),
            }
        }
        build(&mut g.cities, 0);
        Ok(g)
    }

    pub fn len(&self) -> usize {
        self.cities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cities.is_empty()
    }

    /// Latitude and longitude of the `i`th city (any order; for synthetic data).
    pub fn coords(&self, i: usize) -> (f64, f64) {
        let [x, y, z] = self.cities[i].p.map(f64::from);
        (z.asin().to_degrees(), y.atan2(x).to_degrees())
    }

    /// The nearest city within `MAX_KM`, with its country and first-level division.
    pub fn nearest(&self, lat: f64, lon: f64) -> Option<Place> {
        if !(lat.is_finite() && lon.is_finite()) {
            return None;
        }
        let chord = 2.0 * (MAX_KM / EARTH_KM / 2.0).sin();
        let mut best = (usize::MAX, (chord * chord) as f32);
        self.search(&unit(lat, lon), 0, self.cities.len(), 0, &mut best);
        let c = self.cities.get(best.0)?;
        let (cc, country) = &self.countries[c.country as usize];
        Some(Place {
            city: c.name.to_string(),
            admin1: (c.admin != 0).then(|| self.admins[c.admin as usize].clone()),
            country: country.clone(),
            cc: cc.clone(),
        })
    }

    fn search(&self, q: &[f32; 3], lo: usize, hi: usize, axis: usize, best: &mut (usize, f32)) {
        if lo >= hi {
            return;
        }
        let mid = (lo + hi) / 2;
        let c = &self.cities[mid];
        let d = dist2(q, &c.p);
        if d < best.1 {
            *best = (mid, d);
        }
        let diff = q[axis] - c.p[axis];
        let (near, far) = if diff < 0.0 {
            ((lo, mid), (mid + 1, hi))
        } else {
            ((mid + 1, hi), (lo, mid))
        };
        let next = (axis + 1) % 3;
        self.search(q, near.0, near.1, next, best);
        if diff * diff < best.1 {
            self.search(q, far.0, far.1, next, best);
        }
    }
}

/// Orders `cities` so each range's middle element is the median on the range's axis.
fn build(cities: &mut [City], axis: usize) {
    if cities.len() <= 1 {
        return;
    }
    let mid = cities.len() / 2;
    cities.select_nth_unstable_by(mid, |a, b| a.p[axis].total_cmp(&b.p[axis]));
    let (left, right) = cities.split_at_mut(mid);
    build(left, (axis + 1) % 3);
    build(&mut right[1..], (axis + 1) % 3);
}
