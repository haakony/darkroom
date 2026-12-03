use crate::text::TextIndex;
use anyhow::Result;
use rusqlite::Connection;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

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
    pub text: TextIndex,
    pub keywords: crate::keywords::KeywordIndex,
    pub albums: crate::albums::AlbumIndex,
    pub stacks: crate::stacks::StackIndex,
    /// Ids of photos whose file is gone (kept with their marks until forgotten).
    pub missing: HashSet<u32>,
    pub geo: crate::geo::GeoCols,
    /// Photos per person, for `Filter.person`.
    pub people: crate::people::PeopleIndex,
}

/// A photo to add to a loaded index without reloading it.
pub struct NewRow {
    pub id: u32,
    pub time: Option<i64>,
    pub added: i64,
    pub folder: u32,
    pub marks: Marks,
    pub color: u32,
    pub aspect: f32,
    pub name: String,
    pub camera: Option<String>,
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
            text: TextIndex::with_capacity(count),
            ..Default::default()
        };
        let mut stmt = conn.prepare(
            "SELECT id, capture_time, added_time, folder_id, rating, flag, label, avg_color, file_name,
                    aspect, camera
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
            ix.aspect.push(r.get::<_, f64>(9)? as f32);
            let name = r.get_ref(8)?.as_str()?;
            ix.text.push(name, r.get_ref(10)?.as_str_or_null()?);
        }
        let mut fstmt = conn.prepare(
            "SELECT f.id, f.parent_id, f.rel_path, r.path
             FROM folders f JOIN roots r ON r.id = f.root_id",
        )?;
        let mut rows = fstmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: u32 = r.get(0)?;
            ix.folder_parent.insert(id, r.get(1)?);
            let text = folder_text(r.get_ref(3)?.as_str()?, r.get_ref(2)?.as_str()?);
            ix.text.set_folder(id, &text);
        }
        let mut mstmt = conn.prepare("SELECT id FROM photos WHERE missing = 1")?;
        ix.missing = mstmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ix.row_of = ix
            .ids
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i as u32))
            .collect();
        ix.build_orders();
        crate::org::load(&mut ix, conn)?;
        crate::geo::load(&mut ix, conn)?;
        ix.people = crate::people::PeopleIndex::load(conn)?;
        Ok(ix)
    }

    fn cmp_time(&self, x: u32, y: u32) -> Ordering {
        let (x, y) = (x as usize, y as usize);
        (self.time[x], self.ids[x]).cmp(&(self.time[y], self.ids[y]))
    }

    fn cmp_added(&self, x: u32, y: u32) -> Ordering {
        let (x, y) = (x as usize, y as usize);
        (self.added[x], self.ids[x]).cmp(&(self.added[y], self.ids[y]))
    }

    fn cmp_name(&self, x: u32, y: u32) -> Ordering {
        let (x, y) = (x as usize, y as usize);
        natural_cmp_bytes(self.text.name(x), self.text.name(y)).then(self.ids[x].cmp(&self.ids[y]))
    }

    fn build_orders(&mut self) {
        use rayon::slice::ParallelSliceMut;
        let rows: Vec<u32> = (0..self.ids.len() as u32).collect();
        let (mut t, mut a, mut n) = (rows.clone(), rows.clone(), rows);
        t.par_sort_unstable_by(|&x, &y| self.cmp_time(x, y));
        a.par_sort_unstable_by(|&x, &y| self.cmp_added(x, y));
        n.par_sort_unstable_by(|&x, &y| self.cmp_name(x, y));
        (self.by_time, self.by_added, self.by_name) = (t, a, n);
    }

    /// Adds photos to the columns and splices them into each sort order: a binary
    /// search per new row plus one copy of each order, instead of a full reload.
    pub fn append(&mut self, rows: Vec<NewRow>) {
        let first = self.ids.len() as u32;
        for r in rows {
            self.row_of.insert(r.id, self.ids.len() as u32);
            self.ids.push(r.id);
            self.time.push(r.time.unwrap_or(r.added));
            self.added.push(r.added);
            self.folder.push(r.folder);
            self.marks.push(r.marks);
            self.color.push(r.color);
            self.aspect.push(r.aspect);
            self.text.push(&r.name, r.camera.as_deref());
        }
        self.geo.grow(self.ids.len());
        let new: Vec<u32> = (first..self.ids.len() as u32).collect();
        if new.is_empty() {
            return;
        }
        let t = splice(&self.by_time, new.clone(), |x, y| self.cmp_time(x, y));
        let a = splice(&self.by_added, new.clone(), |x, y| self.cmp_added(x, y));
        let n = splice(&self.by_name, new, |x, y| self.cmp_name(x, y));
        (self.by_time, self.by_added, self.by_name) = (t, a, n);
    }

    pub fn add_folder(&mut self, id: u32, parent: Option<u32>, root_path: &str, rel: &str) {
        self.folder_parent.insert(id, parent);
        self.text.set_folder(id, &folder_text(root_path, rel));
    }

    /// Takes each photo's marks, missing state, keywords, albums and stack from `old`,
    /// for an index loaded while they could change.
    pub fn carry_marks(&mut self, old: &PhotoIndex) {
        for (r, id) in self.ids.iter().enumerate() {
            if let Some(&o) = old.row_of.get(id) {
                self.marks[r] = old.marks[o as usize];
            }
        }
        self.missing.retain(|id| !old.row_of.contains_key(id));
        let kept = old.missing.iter().filter(|id| self.row_of.contains_key(id));
        self.missing.extend(kept);
        self.carry_org(old);
        self.people = old.people.clone();
    }

    /// Updates the average colour and displayed aspect of a photo already in the index.
    pub fn set_look(&mut self, id: u32, color: u32, aspect: f32) {
        if let Some(&row) = self.row_of.get(&id) {
            self.color[row as usize] = color;
            self.aspect[row as usize] = aspect;
        }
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

/// `old` with `new` (rows not in `old`) inserted where `cmp` puts them.
fn splice(old: &[u32], mut new: Vec<u32>, cmp: impl Fn(u32, u32) -> Ordering) -> Vec<u32> {
    new.sort_unstable_by(|&x, &y| cmp(x, y));
    let mut out = Vec::with_capacity(old.len() + new.len());
    let mut from = 0;
    for n in new {
        let at = from + old[from..].partition_point(|&o| cmp(o, n) == Ordering::Less);
        out.extend_from_slice(&old[from..at]);
        out.push(n);
        from = at;
    }
    out.extend_from_slice(&old[from..]);
    out
}

/// What a folder matches in `Filter.text`: the root folder's name, then the relative path.
pub fn folder_text(root_path: &str, rel: &str) -> String {
    let root = root_path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("");
    format!("{root}/{rel}")
}

/// Case-insensitive compare where digit runs compare by value, so IMG_2 < IMG_10.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    natural_cmp_bytes(a.as_bytes(), b.as_bytes())
}

pub fn natural_cmp_bytes(mut a: &[u8], mut b: &[u8]) -> Ordering {
    use std::cmp::Ordering::Equal;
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
