//! Finding the bursts and RAW+JPEG pairs that `Catalog::auto_stack` stacks.

use crate::index::{Flag, PhotoIndex, natural_cmp_bytes};
use crate::view::BURST_GAP_SECS;
use std::collections::HashMap;

/// Member rows and the top row of each group to stack.
pub(crate) type Groups = Vec<(Vec<u32>, u32)>;

const RAW_EXT: &[&str] = &[
    "arw", "sr2", "srf", "cr2", "cr3", "nef", "nrw", "dng", "orf", "rw2", "pef", "srw", "raf",
];

/// Runs of frames in one folder at most `BURST_GAP_SECS` apart; top is the first pick,
/// else the first frame.
pub(crate) fn bursts(ix: &PhotoIndex, mut rows: Vec<u32>) -> Groups {
    rows.sort_unstable_by_key(|&r| (ix.time[r as usize], ix.ids[r as usize]));
    let mut out = Vec::new();
    let mut run: Vec<u32> = Vec::new();
    let mut flush = |run: &mut Vec<u32>| {
        if run.len() >= 2 {
            let pick = run
                .iter()
                .find(|&&r| ix.marks[r as usize].flag() == Flag::Pick);
            out.push((run.clone(), *pick.unwrap_or(&run[0])));
        }
        run.clear();
    };
    for r in rows {
        if let Some(&p) = run.last() {
            let (p, c) = (p as usize, r as usize);
            if ix.folder[p] != ix.folder[c] || ix.time[c] - ix.time[p] > BURST_GAP_SECS {
                flush(&mut run);
            }
        }
        run.push(r);
    }
    flush(&mut run);
    out
}

fn split_ext(name: &[u8]) -> (&[u8], &[u8]) {
    match name.iter().rposition(|&b| b == b'.') {
        Some(i) => (&name[..i], &name[i + 1..]),
        None => (name, b""),
    }
}

/// Files in one folder with the same name apart from the extension, at least one RAW and
/// one not; the first RAW by name is the top.
pub(crate) fn pairs(ix: &PhotoIndex, rows: Vec<u32>) -> Groups {
    let mut groups: HashMap<(u32, &[u8]), Vec<u32>> = HashMap::new();
    for r in rows {
        let stem = split_ext(ix.text.name(r as usize)).0;
        groups
            .entry((ix.folder[r as usize], stem))
            .or_default()
            .push(r);
    }
    let is_raw = |r: u32| {
        let ext = split_ext(ix.text.name(r as usize)).1;
        RAW_EXT.iter().any(|e| e.as_bytes() == ext)
    };
    let mut out: Groups = groups
        .into_values()
        .filter_map(|mut g| {
            g.sort_by(|&a, &b| {
                natural_cmp_bytes(ix.text.name(a as usize), ix.text.name(b as usize))
            });
            let top = *g.iter().find(|&&r| is_raw(r))?;
            g.iter().any(|&r| !is_raw(r)).then_some((g, top))
        })
        .collect();
    out.sort_unstable_by_key(|g| g.1);
    out
}
