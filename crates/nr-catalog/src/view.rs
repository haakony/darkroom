use crate::index::{Flag, PhotoIndex};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub rating_min: Option<u8>,
    pub rating_max: Option<u8>,
    pub flags: Option<Vec<Flag>>,
    pub labels: Option<Vec<u8>>,
    pub folder: Option<u32>,
    pub recursive: Option<bool>,
    /// Case-insensitive substring of the file name, folder path, camera or a keyword.
    pub text: Option<String>,
    /// Case-insensitive substring of the camera model.
    pub camera: Option<String>,
    /// Keyword ids; each matches photos tagged with it or with a keyword below it.
    pub keywords: Option<Vec<u32>>,
    pub keywords_mode: KeywordsMode,
    /// Keyword ids none of which (nor a keyword below them) the photo may carry.
    pub keywords_not: Option<Vec<u32>>,
    /// A manual album's photos, a smart album's matches, or everything in a set.
    pub album: Option<u32>,
    /// Only unstacked photos and stack tops.
    pub collapse_stacks: bool,
    /// Only the members of this stack, top first; `collapse_stacks` is ignored.
    pub stack: Option<u32>,
    /// Photos passing at least one of these filters (none when empty); nests to depth 8.
    pub any: Option<Vec<Filter>>,
    /// Only photos whose file is missing (true) or present (false).
    pub missing: Option<bool>,
    /// Only located photos inside west, south, east, north; west > east crosses 180°.
    pub bbox: Option<[f64; 4]>,
    /// Only photos with (true) or without (false) a location.
    pub has_gps: Option<bool>,
    /// Capture time range, inclusive, in the index's camera-local seconds.
    pub time_min: Option<i64>,
    pub time_max: Option<i64>,
    /// Photos showing this person or unnamed group (virtual copies follow their master).
    pub person: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum KeywordsMode {
    #[default]
    Any,
    All,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    #[default]
    Time,
    Added,
    Name,
    Rating,
    /// A manual album's own order; by time otherwise.
    Album,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ViewSpec {
    pub filter: Filter,
    pub sort: SortKey,
    pub desc: bool,
    pub extras: Vec<Extra>,
}

/// Optional per-photo arrays a view can carry beside ids and info.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Extra {
    /// Width / height as displayed, times 1000.
    Aspect,
    /// View position of the first frame of the photo's burst.
    Burst,
    /// Photos in the photo's stack, 0 when unstacked.
    Stack,
    /// 1 when the photo's file is missing, else 0.
    Missing,
}

/// Frames this close in capture time, in the same folder, count as one burst.
pub const BURST_GAP_SECS: i64 = 2;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Section {
    pub start: u32,
    pub count: u32,
    pub label: String,
}

pub struct View {
    pub ids: Vec<u32>,
    /// Per photo: average colour in the low 24 bits, packed marks in the top 8.
    pub info: Vec<u32>,
    pub sections: Vec<Section>,
    /// One array per requested extra, in request order.
    pub extras: Vec<(Extra, Vec<u32>)>,
}

pub fn run(ix: &PhotoIndex, spec: &ViewSpec) -> View {
    let f = &spec.filter;
    let keep = keeper(ix, f, 0);

    let mut rows: Vec<u32> = match spec.sort {
        SortKey::Time => ix.by_time.iter().copied().filter(|&r| keep(r)).collect(),
        SortKey::Added => ix.by_added.iter().copied().filter(|&r| keep(r)).collect(),
        SortKey::Name => ix.by_name.iter().copied().filter(|&r| keep(r)).collect(),
        SortKey::Album => match f.album.filter(|a| ix.albums.members.contains_key(a)) {
            Some(a) => ix.albums.rows(a).filter(|&r| keep(r)).collect(),
            None => ix.by_time.iter().copied().filter(|&r| keep(r)).collect(),
        },
        SortKey::Rating => {
            let mut buckets: [Vec<u32>; 6] = Default::default();
            for r in ix.by_time.iter().copied().filter(|&r| keep(r)) {
                buckets[ix.marks[r as usize].rating() as usize].push(r);
            }
            buckets.into_iter().flatten().collect()
        }
    };
    if spec.desc {
        rows.reverse();
    }
    crate::view_more::top_first(ix, f, &mut rows);

    let sections = match spec.sort {
        SortKey::Time => group(&rows, |r| day_label(ix.time[r as usize])),
        SortKey::Added => group(&rows, |r| day_label(ix.added[r as usize])),
        SortKey::Rating => group(&rows, |r| stars(ix.marks[r as usize].rating())),
        SortKey::Name | SortKey::Album => single(rows.len()),
    };
    let ids = rows.iter().map(|&r| ix.ids[r as usize]).collect();
    let info = rows
        .iter()
        .map(|&r| (ix.color[r as usize] & 0xff_ffff) | ((ix.marks[r as usize].0 as u32) << 24))
        .collect();
    let extras = spec
        .extras
        .iter()
        .map(|&e| {
            let arr = match e {
                Extra::Aspect => rows
                    .iter()
                    .map(|&r| (ix.aspect[r as usize] * 1000.0).round().clamp(1.0, 1e6) as u32)
                    .collect(),
                Extra::Burst => bursts(ix, &rows, spec.sort == SortKey::Time),
                Extra::Stack => rows.iter().map(|&r| ix.stacks.size(r)).collect(),
                Extra::Missing => rows
                    .iter()
                    .map(|&r| ix.missing.contains(&ix.ids[r as usize]) as u32)
                    .collect(),
            };
            (e, arr)
        })
        .collect();
    View {
        ids,
        info,
        sections,
        extras,
    }
}

/// Whether a row passes `f`; `depth` counts smart albums nested inside each other.
pub(crate) fn keeper<'a>(
    ix: &'a PhotoIndex,
    f: &'a Filter,
    depth: u8,
) -> impl Fn(u32) -> bool + 'a {
    let folders = f.folder.map(|root| {
        if f.recursive.unwrap_or(true) {
            ix.subtree(root)
        } else {
            [root].into()
        }
    });
    let (rmin, rmax) = (f.rating_min.unwrap_or(0), f.rating_max.unwrap_or(5));
    let flag_ok = flag_mask(f.flags.as_deref());
    let label_ok: u8 = match &f.labels {
        Some(ls) => ls
            .iter()
            .fold(0, |m, &l| m | 1u8.checked_shl(l as u32).unwrap_or(0)),
        None => 0xff,
    };
    let text_hit = f
        .text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            let mut hit = ix.text.matches(t, &ix.folder);
            ix.keywords.text_hits(t, &mut hit);
            ix.geo.text_hits(t, &mut hit);
            hit
        });
    let org = crate::org::mask(ix, f, depth);
    let more = crate::view_more::mask(ix, f, depth);
    let geo = crate::geo::GeoTest::new(f);
    let person = f.person.map(|p| ix.people.mask(ix, p));
    move |row: u32| {
        let r = row as usize;
        let m = ix.marks[r];
        text_hit.as_ref().is_none_or(|h| h[r])
            && (rmin..=rmax).contains(&m.rating())
            && flag_ok[m.flag() as usize]
            && label_ok & (1 << m.label()) != 0
            && folders.as_ref().is_none_or(|s| s.contains(&ix.folder[r]))
            && org.as_ref().is_none_or(|o| o[r])
            && more.as_ref().is_none_or(|o| o[r])
            && f.missing
                .is_none_or(|m| ix.missing.contains(&ix.ids[r]) == m)
            && geo.as_ref().is_none_or(|g| g.pass(&ix.geo, r))
            && f.time_min.is_none_or(|t| ix.time[r] >= t)
            && f.time_max.is_none_or(|t| ix.time[r] <= t)
            && person.as_ref().is_none_or(|m| m[r])
    }
}

/// One flag per row: whether it passes `f`.
pub fn matching(ix: &PhotoIndex, f: &Filter, depth: u8) -> Vec<bool> {
    let keep = keeper(ix, f, depth);
    (0..ix.ids.len() as u32).map(keep).collect()
}

fn bursts(ix: &PhotoIndex, rows: &[u32], by_time: bool) -> Vec<u32> {
    let mut out = Vec::with_capacity(rows.len());
    let mut start = 0u32;
    for (i, &r) in rows.iter().enumerate() {
        let joins = by_time && i > 0 && {
            let (p, c) = (rows[i - 1] as usize, r as usize);
            ix.folder[p] == ix.folder[c] && (ix.time[p] - ix.time[c]).abs() <= BURST_GAP_SECS
        };
        if !joins {
            start = i as u32;
        }
        out.push(start);
    }
    out
}

fn flag_mask(flags: Option<&[Flag]>) -> [bool; 3] {
    match flags {
        None => [true; 3],
        Some(fs) => [Flag::None, Flag::Pick, Flag::Reject].map(|f| fs.contains(&f)),
    }
}

fn single(n: usize) -> Vec<Section> {
    if n == 0 {
        return vec![];
    }
    vec![Section {
        start: 0,
        count: n as u32,
        label: String::new(),
    }]
}

fn group<K, F>(rows: &[u32], key: F) -> Vec<Section>
where
    K: PartialEq + Into<String> + Clone,
    F: Fn(u32) -> K,
{
    let mut out: Vec<Section> = Vec::new();
    let mut last: Option<K> = None;
    for (i, &r) in rows.iter().enumerate() {
        let k = key(r);
        if last.as_ref() == Some(&k) {
            out.last_mut().unwrap().count += 1;
        } else {
            out.push(Section {
                start: i as u32,
                count: 1,
                label: k.clone().into(),
            });
            last = Some(k);
        }
    }
    out
}

/// Capture times are camera-local wall-clock seconds stored as if UTC,
/// so the calendar day needs no time-zone handling.
fn day_label(t: i64) -> DayKey {
    DayKey(t.div_euclid(86_400))
}

#[derive(Clone, PartialEq)]
struct DayKey(i64);

impl From<DayKey> for String {
    fn from(d: DayKey) -> String {
        let (y, m, day) = civil_from_days(d.0);
        format!("{y:04}-{m:02}-{day:02}")
    }
}

fn stars(n: u8) -> String {
    if n == 0 {
        "Unrated".into()
    } else {
        "★".repeat(n as usize)
    }
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}
