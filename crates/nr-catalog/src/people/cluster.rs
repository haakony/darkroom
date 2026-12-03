//! Incremental grouping of loose faces by average linkage: a face's score against a group
//! is its mean cosine to every member (`sum . e / n`), so SFace's pairwise threshold applies.

use super::dot;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

/// Mean cosine a face (or group) needs to join a group: above SFace's 0.363, since a
/// wrong automatic merge costs the user more than a split they can merge in one step.
pub const JOIN: f32 = 0.40;

/// Mean cosine at which an unnamed group is suggested as a named person (SFace's value).
pub const SUGGEST: f32 = 0.363;

#[derive(Clone, Debug, Default)]
pub(crate) struct Group {
    pub id: Option<u32>,
    pub sum: Vec<f32>,
    pub n: u32,
    /// Photos of the faces placed in this run (older members' photos stay in the catalog).
    pub photos: HashSet<u32>,
    /// Groups its faces were rejected from ("not this person"); it never merges into them.
    pub banned: HashSet<u32>,
    /// Holds a face the user placed; never merged away automatically.
    pub pinned: bool,
    pub touched: bool,
    /// Index of the group this one was merged into.
    pub into: Option<usize>,
}

#[derive(Clone, Debug)]
pub(crate) struct Loose {
    pub id: u32,
    pub photo: u32,
    pub emb: Vec<f32>,
    pub not_person: Option<u32>,
    /// Groups that already hold a face of the same photo.
    pub taken: HashSet<u32>,
}

impl Group {
    pub(crate) fn new(f: &Loose) -> Group {
        Group {
            sum: f.emb.clone(),
            n: 1,
            photos: HashSet::from([f.photo]),
            banned: f.not_person.into_iter().collect(),
            touched: true,
            ..Default::default()
        }
    }

    fn add(&mut self, other: &Group) {
        self.sum
            .iter_mut()
            .zip(&other.sum)
            .for_each(|(s, x)| *s += x);
        self.n += other.n;
        self.photos.extend(&other.photos);
        self.banned.extend(&other.banned);
        self.touched = true;
    }

    fn free(&self) -> bool {
        self.into.is_none() && !self.pinned
    }

    /// Neither group's faces were rejected from the other.
    fn compatible(&self, o: &Group) -> bool {
        let bans = |a: &Group, b: &Group| b.id.is_some_and(|id| a.banned.contains(&id));
        !bans(self, o) && !bans(o, self)
    }
}

/// Places each face in the best group it may join (never one holding a face of the same
/// photo, nor the group it was rejected from), or in a new group; returns group indexes.
pub(crate) fn assign(groups: &mut Vec<Group>, faces: &[Loose]) -> Vec<usize> {
    // Scores against the groups as they were, in parallel; joins this run add to them.
    let base: Vec<Vec<f32>> = faces
        .par_iter()
        .map(|f| groups.iter().map(|g| dot(&g.sum, &f.emb)).collect())
        .collect();
    let mut joined: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut out = Vec::with_capacity(faces.len());
    for (i, f) in faces.iter().enumerate() {
        let may = |g: &Group| {
            g.into.is_none()
                && !g.photos.contains(&f.photo)
                && g.id
                    .is_none_or(|id| !f.taken.contains(&id) && Some(id) != f.not_person)
        };
        let score = |gi: usize| {
            let extra: f32 = joined.get(&gi).map_or(0.0, |js| {
                js.iter().map(|&j| dot(&faces[j].emb, &f.emb)).sum()
            });
            (base[i].get(gi).copied().unwrap_or(0.0) + extra) / groups[gi].n as f32
        };
        let best = (0..groups.len())
            .filter(|&gi| may(&groups[gi]))
            .map(|gi| (gi, score(gi)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let gi = match best {
            Some((gi, s)) if s >= JOIN => {
                groups[gi].add(&Group::new(f));
                gi
            }
            _ => {
                groups.push(Group::new(f));
                groups.len() - 1
            }
        };
        joined.entry(gi).or_default().push(i);
        out.push(gi);
    }
    out
}

/// Merges touched groups into the free, compatible group they resemble most, unless
/// `overlap` finds a shared photo; the smaller goes into the larger. Returns the count.
pub(crate) fn merge(groups: &mut [Group], overlap: impl Fn(&Group, &Group) -> bool) -> u32 {
    let mut merged = 0;
    let mut look: Vec<bool> = groups.iter().map(|g| g.touched).collect();
    loop {
        let touched: Vec<usize> = (0..groups.len())
            .filter(|&i| look[i] && groups[i].free())
            .collect();
        let g = &*groups;
        let mut pairs: Vec<(usize, usize, f32)> = touched
            .par_iter()
            .filter_map(|&i| {
                (0..g.len())
                    .filter(|&j| j != i && g[j].free() && g[i].compatible(&g[j]))
                    .map(|j| (i, j, dot(&g[i].sum, &g[j].sum) / (g[i].n * g[j].n) as f32))
                    .filter(|p| p.2 >= JOIN)
                    .max_by(|a, b| a.2.total_cmp(&b.2))
            })
            .collect();
        pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
        look.iter_mut().for_each(|l| *l = false);
        let before = merged;
        for (i, j, _) in pairs {
            if !groups[i].free() || !groups[j].free() || overlap(&groups[i], &groups[j]) {
                continue;
            }
            let (from, into) = if (groups[i].n, j) > (groups[j].n, i) {
                (j, i)
            } else {
                (i, j)
            };
            let g = groups[from].clone();
            groups[into].add(&g);
            groups[from].into = Some(into);
            look[into] = true;
            merged += 1;
        }
        if merged == before {
            return merged;
        }
    }
}

/// The group index a merged group ended up in.
pub(crate) fn root(groups: &[Group], mut i: usize) -> usize {
    while let Some(n) = groups[i].into {
        i = n;
    }
    i
}
