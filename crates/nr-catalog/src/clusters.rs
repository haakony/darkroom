//! Map clusters: photos passing a filter bucketed into a Web Mercator grid of 64 px
//! cells at the requested zoom, then neighbouring cells with close centres merged.

use crate::geo::{LonLatBox, MAX_LAT, mercator, unmercator};
use crate::index::PhotoIndex;
use crate::view::{Filter, keeper};
use serde::Serialize;
use std::collections::HashMap;

/// Grid cell size in screen pixels at 256 px tiles.
pub const CELL_PX: f64 = 64.0;
/// Clusters whose centres are closer than this many cells merge.
const MERGE_CELLS: f64 = 1.0;
/// Larger grids are bucketed through a hash map instead of a flat array.
const DENSE_MAX: u64 = 1 << 20;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Cluster {
    pub lat: f64,
    pub lon: f64,
    pub count: u32,
    /// The photo, when the cluster holds just one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// Best-rated photo, newest among equals, for a thumbnail.
    pub sample: u32,
    /// Extent of the cluster's photos: west, south, east, north.
    pub bbox: [f32; 4],
}

#[derive(Debug, Serialize)]
pub struct Clusters {
    /// Photos with a location in the box passing the filter.
    pub total: u32,
    /// Photos passing the filter that have no location.
    pub unplaced: u32,
    pub clusters: Vec<Cluster>,
}

#[derive(Clone)]
struct Acc {
    count: u32,
    sx: f64,
    sy: f64,
    sample: u32,
    key: (u8, i64),
    bbox: [f32; 4],
    cell: (u64, u64),
}

pub fn clusters(ix: &PhotoIndex, f: &Filter, zoom: f64, bbox: [f64; 4]) -> Clusters {
    let keep = keeper(ix, f, 0);
    let g = &ix.geo;
    let b = LonLatBox::new(bbox);
    let cells = (4.0 * 2f64.powf(zoom.clamp(0.0, 30.0))).round() as u64;
    let cell_of = |v: u32| (v as u64 * cells) >> 32;
    let (cx0, cx1) = if b.all_lon {
        (0, cells - 1)
    } else {
        (
            cell_of(mercator(0.0, b.west).0),
            cell_of(mercator(0.0, b.east).0),
        )
    };
    let cy0 = cell_of(mercator(b.north.min(MAX_LAT), 0.0).1);
    let cy1 = cell_of(mercator(b.south.max(-MAX_LAT), 0.0).1);
    // A box crossing 180° whose west cell is not right of its east cell wraps the whole grid.
    let wraps = !b.all_lon && b.west > b.east && cx1 >= cx0;
    let width = if wraps {
        cells
    } else {
        (cx1 + cells - cx0) % cells + 1
    };
    let height = cy1.saturating_sub(cy0) + 1;
    let dense = width.checked_mul(height).filter(|&n| n <= DENSE_MAX);
    let mut grid: Vec<u32> = vec![u32::MAX; dense.unwrap_or(0) as usize];
    let mut sparse: HashMap<u64, u32> = HashMap::new();
    let mut accs: Vec<Acc> = Vec::new();
    let (mut total, mut unplaced) = (0u32, 0u32);
    for r in 0..ix.ids.len() {
        if !g.has(r) {
            unplaced += keep(r as u32) as u32;
            continue;
        }
        let (lat, lon) = (g.lat[r], g.lon[r]);
        if !b.contains(lat as f64, lon as f64) || !keep(r as u32) {
            continue;
        }
        total += 1;
        let col = ((cell_of(g.mx[r]) + cells - cx0) % cells).min(width - 1);
        let row = cell_of(g.my[r]).saturating_sub(cy0).min(height - 1);
        let slot = match dense {
            Some(_) => &mut grid[(row * width + col) as usize],
            None => sparse.entry(row * width.max(1) + col).or_insert(u32::MAX),
        };
        let key = (ix.marks[r].rating(), ix.time[r]);
        if *slot == u32::MAX {
            *slot = accs.len() as u32;
            accs.push(Acc {
                count: 0,
                sx: 0.0,
                sy: 0.0,
                sample: r as u32,
                key,
                bbox: [lon, lat, lon, lat],
                cell: (col, row),
            });
        }
        let a = &mut accs[*slot as usize];
        a.count += 1;
        a.sx += g.mx[r] as f64;
        a.sy += g.my[r] as f64;
        if key > a.key {
            (a.key, a.sample) = (key, r as u32);
        }
        a.bbox = [
            a.bbox[0].min(lon),
            a.bbox[1].min(lat),
            a.bbox[2].max(lon),
            a.bbox[3].max(lat),
        ];
    }
    let clusters = merge(accs, cells as f64)
        .into_iter()
        .map(|a| {
            let n = a.count as f64 * 4_294_967_296.0;
            let (lat, lon) = unmercator(a.sx / n, a.sy / n);
            Cluster {
                lat,
                lon,
                count: a.count,
                id: (a.count == 1).then(|| ix.ids[a.sample as usize]),
                sample: ix.ids[a.sample as usize],
                bbox: a.bbox,
            }
        })
        .collect();
    Clusters {
        total,
        unplaced,
        clusters,
    }
}

/// Folds each cluster into a bigger neighbour (one of the 8 cells around it) when
/// their centres are less than `MERGE_CELLS` apart; biggest clusters absorb first.
fn merge(mut accs: Vec<Acc>, cells: f64) -> Vec<Acc> {
    let at: HashMap<(u64, u64), usize> =
        accs.iter().enumerate().map(|(i, a)| (a.cell, i)).collect();
    let mut order: Vec<usize> = (0..accs.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(accs[i].count));
    let mut gone = vec![false; accs.len()];
    let scale = cells / 4_294_967_296.0;
    let centre = |a: &Acc| (a.sx / a.count as f64 * scale, a.sy / a.count as f64 * scale);
    for &i in &order {
        if gone[i] {
            continue;
        }
        let (col, row) = accs[i].cell;
        for (dc, dr) in (-1i64..=1).flat_map(|c| (-1i64..=1).map(move |r| (c, r))) {
            let key = ((col as i64 + dc) as u64, (row as i64 + dr) as u64);
            let Some(&j) = at.get(&key).filter(|&&j| j != i && !gone[j]) else {
                continue;
            };
            let ((xi, yi), (xj, yj)) = (centre(&accs[i]), centre(&accs[j]));
            // Cells either side of the antimeridian are far apart in x, so they never merge.
            if (xi - xj).hypot(yi - yj) >= MERGE_CELLS || accs[j].count > accs[i].count {
                continue;
            }
            gone[j] = true;
            let o = accs[j].clone();
            let a = &mut accs[i];
            a.count += o.count;
            (a.sx, a.sy) = (a.sx + o.sx, a.sy + o.sy);
            if o.key > a.key {
                (a.key, a.sample) = (o.key, o.sample);
            }
            a.bbox = [
                a.bbox[0].min(o.bbox[0]),
                a.bbox[1].min(o.bbox[1]),
                a.bbox[2].max(o.bbox[2]),
                a.bbox[3].max(o.bbox[3]),
            ];
        }
    }
    accs.into_iter()
        .zip(gone)
        .filter(|(_, g)| !g)
        .map(|(a, _)| a)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::clusters;
    use crate::tests::fixture;
    use crate::view::Filter;
    use rusqlite::params;

    #[test]
    fn near_world_wide_boxes_across_180_keep_every_photo() {
        let (_d, mut c) = fixture();
        for i in 0..72u32 {
            let (lat, lon) = ((i % 9) as f64 * 9.0 - 40.0, i as f64 * 5.0 - 177.5);
            c.conn
                .execute(
                    "INSERT INTO photos (id, folder_id, file_name, file_size, file_mtime, format,
                         capture_time, added_time, gps_lat, gps_lon)
                     VALUES (?1, 1, 'g' || ?1 || '.jpg', 1, 0, 'jpeg', ?1, 0, ?2, ?3)",
                    params![1000 + i, lat, lon],
                )
                .unwrap();
        }
        c.reload_index().unwrap();
        let all = Filter::default();
        let check = |z: f64, b: [f64; 4]| {
            let got = clusters(&c.index, &all, z, b);
            let sum: u32 = got.clusters.iter().map(|k| k.count).sum();
            assert_eq!(sum, got.total, "z {z} box {b:?}");
            let bx = crate::geo::LonLatBox::new(b);
            let g = &c.index.geo;
            let inside = (0..c.index.ids.len())
                .filter(|&r| g.has(r) && bx.contains(g.lat[r] as f64, g.lon[r] as f64))
                .count();
            assert_eq!(got.total as usize, inside, "z {z} box {b:?}");
        };
        check(1.14, [-229.5, -1.65, 120.3, 5.185]);
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..200 {
            let west = next() * 720.0 - 360.0;
            let span = 300.0 + next() * 59.9;
            let z = next() * 4.0;
            check(z, [west, -60.0, west + span, 60.0]);
        }
    }
}
