//! Filter conditions added for the map and smart-album rules: camera, keyword is not,
//! one stack's members, and "match any" sub-filters.

use crate::index::PhotoIndex;
use crate::org::{MAX_DEPTH, rows_mask};
use crate::view::{Filter, matching};

/// Rows passing the filter's camera, keywords_not, stack and any conditions; `None`
/// when it has none of them.
pub(crate) fn mask(ix: &PhotoIndex, f: &Filter, depth: u8) -> Option<Vec<bool>> {
    let n = ix.ids.len();
    let mut out: Option<Vec<bool>> = None;
    let mut and = |m: Vec<bool>| match &mut out {
        None => out = Some(m),
        Some(o) => o.iter_mut().zip(m).for_each(|(a, b)| *a &= b),
    };
    if let Some(c) = f.camera.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        and(ix.text.camera_hits(c));
    }
    if let Some(k) = f.keywords_not.as_deref().filter(|k| !k.is_empty()) {
        let mut m = ix.keywords.mask(k, false, n);
        m.iter_mut().for_each(|b| *b = !*b);
        and(m);
    }
    if let Some(s) = f.stack {
        let rows = ix.stacks.of_row.iter().enumerate();
        and(rows_mask(
            n,
            rows.filter(|&(_, &x)| x == s && s != 0)
                .map(|(r, _)| r as u32),
        ));
    }
    if let Some(subs) = &f.any {
        let mut m = vec![false; n];
        if depth < MAX_DEPTH {
            for sub in subs {
                let hit = matching(ix, sub, depth + 1);
                m.iter_mut().zip(hit).for_each(|(a, b)| *a |= b);
            }
        }
        and(m);
    }
    out
}

/// Moves the stack's top to the front when the filter asks for one stack's members.
pub(crate) fn top_first(ix: &PhotoIndex, f: &Filter, rows: &mut [u32]) {
    let Some(top) = f
        .stack
        .and_then(|s| ix.stacks.stacks.get(&s))
        .map(|s| s.top)
    else {
        return;
    };
    if let Some(p) = rows.iter().position(|&r| r == top) {
        rows[..=p].rotate_right(1);
    }
}
