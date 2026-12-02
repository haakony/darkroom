//! Reads and updates XMP packets: rating, colour label and keywords. Updates keep
//! every property they do not own, byte for byte.

mod doc;
mod edit;
mod tok;

pub use edit::update;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

pub const NS_RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const NS_XMP: &str = "http://ns.adobe.com/xap/1.0/";
pub const NS_DC: &str = "http://purl.org/dc/elements/1.1/";
pub const NS_LR: &str = "http://ns.adobe.com/lightroom/1.0/";

/// The properties this crate reads and rewrites; everything else is left alone.
const OWNED: [(&str, &str); 4] = [
    (NS_XMP, "Rating"),
    (NS_XMP, "Label"),
    (NS_DC, "subject"),
    (NS_LR, "hierarchicalSubject"),
];

/// Colour label names as Lightroom writes them, for catalog labels 1 to 5.
pub const LABELS: [&str; 5] = ["Red", "Yellow", "Green", "Blue", "Purple"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fields {
    /// 1 to 5 stars, -1 for rejected, `None` for unrated.
    pub rating: Option<i8>,
    pub label: Option<String>,
    /// Keyword paths from the top of the tree, e.g. `["places", "Norway"]`.
    pub keywords: BTreeSet<Vec<String>>,
}

impl Fields {
    pub fn is_empty(&self) -> bool {
        self.rating.is_none() && self.label.is_none() && self.keywords.is_empty()
    }

    /// Flat `dc:subject` names: every keyword with the levels above it.
    pub fn subjects(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for path in &self.keywords {
            for name in path.iter().rev() {
                if seen.insert(name.as_str()) {
                    out.push(name.clone());
                }
            }
        }
        out
    }

    /// `lr:hierarchicalSubject` entries, levels joined by `|`.
    pub fn hierarchical(&self) -> Vec<String> {
        self.keywords.iter().map(|p| p.join("|")).collect()
    }
}

/// The catalog label (1 to 5) for an XMP label name, ignoring case.
pub fn label_number(name: &str) -> Option<u8> {
    let n = name.trim();
    LABELS
        .iter()
        .position(|l| l.eq_ignore_ascii_case(n))
        .map(|i| i as u8 + 1)
}

pub fn label_name(n: u8) -> Option<&'static str> {
    LABELS.get((n as usize).checked_sub(1)?).copied()
}

/// Reads the owned properties. Flat `dc:subject` names that are not a level of any
/// hierarchical keyword become top-level keywords.
pub fn read(src: &str) -> Result<Fields> {
    let doc = doc::Doc::parse(src)?;
    if doc.descs.is_empty() {
        bail!("no rdf:Description in the packet");
    }
    let rating = doc
        .find(NS_XMP, "Rating")
        .find_map(|p| doc.value(p).trim().parse::<f64>().ok())
        .map(|r| r.round().clamp(-1.0, 5.0) as i8)
        .filter(|&r| r != 0);
    let label = doc
        .find(NS_XMP, "Label")
        .map(|p| doc.value(p).trim().to_owned())
        .find(|l| !l.is_empty());
    let mut keywords = BTreeSet::new();
    for p in doc.find(NS_LR, "hierarchicalSubject") {
        for item in doc.items(p) {
            let path: Vec<String> = item
                .split('|')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            if !path.is_empty() {
                keywords.insert(path);
            }
        }
    }
    let covered: HashSet<String> = keywords.iter().flatten().cloned().collect();
    for p in doc.find(NS_DC, "subject") {
        for item in doc.items(p) {
            let name = item.trim();
            if !name.is_empty() && !covered.contains(name) {
                keywords.insert(vec![name.to_owned()]);
            }
        }
    }
    Ok(Fields {
        rating,
        label,
        keywords,
    })
}

/// Three-way merge of the catalog (`ours`) and the sidecar (`theirs`) against the last
/// sync (`base`). Fields both changed take `ours` if `prefer_ours`; keyword sets merge.
pub fn merge(base: &Fields, ours: &Fields, theirs: &Fields, prefer_ours: bool) -> Fields {
    fn pick<T: PartialEq + Clone>(b: &T, o: &T, t: &T, prefer_ours: bool) -> T {
        if o == b {
            t.clone()
        } else if t == b || prefer_ours {
            o.clone()
        } else {
            t.clone()
        }
    }
    let mut keywords: BTreeSet<Vec<String>> = ours.keywords.clone();
    keywords.extend(theirs.keywords.difference(&base.keywords).cloned());
    for gone in base.keywords.difference(&theirs.keywords) {
        keywords.remove(gone);
    }
    Fields {
        rating: pick(&base.rating, &ours.rating, &theirs.rating, prefer_ours),
        label: pick(&base.label, &ours.label, &theirs.label, prefer_ours),
        keywords,
    }
}

#[cfg(test)]
mod tests;
