use anyhow::Result;
use rusqlite::Connection;
use std::collections::HashMap;

/// Packed per-photo marks: rating in bits 0-2, flag in bits 3-4, colour label in bits 5-7.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks(pub u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flag {
    None,
    Pick,
    Reject,
}

impl Flag {
    pub fn from_db(v: i64) -> Flag {
        match v {
            1 => Flag::Pick,
            -1 => Flag::Reject,
            _ => Flag::None,
        }
    }
    pub fn to_db(self) -> i64 {
        match self {
            Flag::None => 0,
            Flag::Pick => 1,
            Flag::Reject => -1,
        }
    }
    fn bits(self) -> u8 {
        match self {
            Flag::None => 0,
            Flag::Pick => 1,
            Flag::Reject => 2,
        }
    }
}

impl Marks {
    pub fn new(rating: u8, flag: Flag, label: u8) -> Marks {
        Marks(rating.min(5) | (flag.bits() << 3) | (label.min(7) << 5))
    }
    pub fn rating(self) -> u8 {
        self.0 & 7
    }
    pub fn flag(self) -> Flag {
        match (self.0 >> 3) & 3 {
            1 => Flag::Pick,
            2 => Flag::Reject,
            _ => Flag::None,
        }
    }
    pub fn label(self) -> u8 {
        self.0 >> 5
    }
}

/// Column-wise copy of the fields that filtering and sorting need, so a view over
/// a million photos is a scan of flat arrays rather than a SQL query.
#[derive(Default)]
pub struct PhotoIndex {
    pub ids: Vec<u32>,
    pub time: Vec<i64>,
    pub added: Vec<i64>,
    pub folder: Vec<u32>,
    pub marks: Vec<Marks>,
    pub color: Vec<u32>,
    /// Width over height as displayed, after EXIF orientation.
    pub aspect: Vec<f32>,
    pub row_of: HashMap<u32, u32>,
    pub by_time: Vec<u32>,
    pub by_added: Vec<u32>,
    pub by_name: Vec<u32>,
    pub folder_parent: HashMap<u32, Option<u32>>,
}

impl PhotoIndex {
    pub fn load(conn: &Connection) -> Result<PhotoIndex> {
        let count =
            conn.query_row("SELECT COUNT(*) FROM photos", [], |r| r.get::<_, i64>(0))? as usize;
        let mut ix = PhotoIndex {
            ids: Vec::with_capacity(count),
            time: Vec::with_capacity(count),
            added: Vec::with_capacity(count),
            folder: Vec::with_capacity(count),
            marks: Vec::with_capacity(count),
            color: Vec::with_capacity(count),
            aspect: Vec::with_capacity(count),
            ..Default::default()
        };
        let mut names: Vec<String> = Vec::with_capacity(count);
        let mut stmt = conn.prepare(
            "SELECT id, capture_time, added_time, folder_id, rating, flag, label, avg_color, file_name,
                    aspect
             FROM photos",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let added: i64 = r.get(2)?;
            ix.ids.push(r.get(0)?);
            ix.time.push(r.get::<_, Option<i64>>(1)?.unwrap_or(added));
            ix.added.push(added);
            ix.folder.push(r.get(3)?);
            ix.marks
                .push(Marks::new(r.get(4)?, Flag::from_db(r.get(5)?), r.get(6)?));
            ix.color.push(r.get(7)?);
            names.push(r.get(8)?);
            ix.aspect.push(r.get::<_, f64>(9)? as f32);
        }
        let mut fstmt = conn.prepare("SELECT id, parent_id FROM folders")?;
        ix.folder_parent = fstmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        ix.row_of = ix
            .ids
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i as u32))
            .collect();
        ix.build_orders(&names);
        Ok(ix)
    }

    fn build_orders(&mut self, names: &[String]) {
        use rayon::slice::ParallelSliceMut;
        let rows: Vec<u32> = (0..self.ids.len() as u32).collect();
        let (mut t, mut a, mut n) = (rows.clone(), rows.clone(), rows);
        let ids = &self.ids;
        t.par_sort_unstable_by_key(|&r| (self.time[r as usize], ids[r as usize]));
        a.par_sort_unstable_by_key(|&r| (self.added[r as usize], ids[r as usize]));
        n.par_sort_unstable_by(|&x, &y| {
            natural_cmp(&names[x as usize], &names[y as usize])
                .then(ids[x as usize].cmp(&ids[y as usize]))
        });
        (self.by_time, self.by_added, self.by_name) = (t, a, n);
    }

    /// Folder ids at or below `root`.
    pub fn subtree(&self, root: u32) -> std::collections::HashSet<u32> {
        let mut out = std::collections::HashSet::from([root]);
        let mut changed = true;
        while changed {
            changed = false;
            for (&id, &parent) in &self.folder_parent {
                if !out.contains(&id) && parent.is_some_and(|p| out.contains(&p)) {
                    out.insert(id);
                    changed = true;
                }
            }
        }
        out
    }
}

/// Case-insensitive compare where digit runs compare by value, so IMG_2 < IMG_10.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let da = a.iter().take_while(|c| c.is_ascii_digit()).count();
            let db = b.iter().take_while(|c| c.is_ascii_digit()).count();
            let (na, nb) = (trim_zeros(&a[..da]), trim_zeros(&b[..db]));
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Equal {
                return ord;
            }
            (a, b) = (&a[da..], &b[db..]);
        } else {
            let ord = a[0].to_ascii_lowercase().cmp(&b[0].to_ascii_lowercase());
            if ord != Equal {
                return ord;
            }
            (a, b) = (&a[1..], &b[1..]);
        }
    }
    a.len().cmp(&b.len())
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let z = d.iter().take_while(|&&c| c == b'0').count();
    &d[z.min(d.len().saturating_sub(1))..]
}
