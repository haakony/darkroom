//! What an import did, or with `dry_run` would do; serialised as the job summary.

use serde::Serialize;

/// Longest lists kept in a summary; counts stay exact.
pub const LIST_CAP: usize = 500;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Summary {
    pub dry_run: bool,
    pub catalog: String,
    /// `Adobe_DBVersion`, e.g. "1300025".
    pub version: String,
    pub roots: Vec<RootOut>,
    pub files: Files,
    /// Per Lightroom folder, where its images were found; incomplete folders first.
    pub folders: Vec<crate::folders::FolderOut>,
    pub marks: Marks,
    /// Label texts with no known colour, kept as no label.
    pub unknown_labels: Vec<Count>,
    pub keywords: Keywords,
    pub albums: Albums,
    /// Smart collections left out, with the reason.
    pub smart_skipped: Vec<Skipped>,
    pub stacks: Stacks,
    pub virtual_copies: Copies,
    /// Saved books, slideshows, prints and web galleries, which are not imported.
    pub other_collections: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct RootOut {
    /// As Lightroom stored it.
    pub lr_path: String,
    /// Where it is on this machine (or would be, when missing).
    pub path: String,
    pub on_disk: bool,
    /// Our root's id; `None` in a dry run for a root not added yet.
    pub id: Option<u32>,
    /// "reused", "added", "new" (dry run, or not added yet), or "unused": not on disk and
    /// not needed, its images matched elsewhere or left out.
    pub status: &'static str,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Files {
    /// Images in the catalog, virtual copies included.
    pub images: u64,
    /// Images with their own file (not virtual copies).
    pub masters: u64,
    /// Found among our photos (by path or, see `elsewhere`, by name and time).
    pub matched: u64,
    /// Of `matched`: not at Lightroom's path, found by file name and capture time.
    pub elsewhere: u64,
    /// Further copies of those shots (the same file in another folder), given the same marks.
    pub copies: u64,
    /// On disk but not indexed yet (dry run only).
    pub to_index: u64,
    /// Not on disk: kept as missing photos (with their marks, keywords and albums).
    pub missing: u64,
    /// Found nowhere and left out, when missing photos are not kept.
    pub left_out: u64,
    /// In folders the person chose to skip.
    pub skipped: u64,
    /// Formats we cannot show (videos, PSD...), left out.
    pub unsupported: u64,
    /// On disk but not found among our photos after indexing.
    pub not_indexed: u64,
    /// Files not matched to a present photo, with why: "missing", "unsupported",
    /// "not indexed", "no folder" or "not found" (left out).
    pub unmapped: Vec<Unmapped>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Unmapped {
    pub path: String,
    pub reason: &'static str,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Marks {
    pub rated: u64,
    pub picked: u64,
    pub rejected: u64,
    pub labelled: u64,
    /// Photos whose marks changed (0 in a dry run).
    pub changed: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Count {
    pub text: String,
    pub count: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Keywords {
    pub lr: u64,
    pub created: u64,
    pub existing: u64,
    /// Photos given keywords they did not have.
    pub photos: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Albums {
    pub sets: u64,
    pub manual: u64,
    pub smart: u64,
    pub created: u64,
    /// Albums an earlier import made, reused.
    pub reused: u64,
    pub photos_added: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Stacks {
    pub lr: u64,
    pub created: u64,
    /// Stacks an earlier import made, left as they are.
    pub kept: u64,
    /// Fewer than two of their photos matched.
    pub skipped: u64,
    /// Collapsed in Lightroom (we have no per-stack state; views fold stacks as a whole).
    pub collapsed: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Copies {
    pub count: u64,
    /// "IMG_0001.CR2 (Copy 1)"
    pub names: Vec<String>,
    /// Collection entries that were virtual copies, left out.
    pub in_collections: u64,
    /// Virtual copies are not imported yet; they carry Adobe develop settings we do not read.
    pub imported: bool,
}

pub fn push_capped<T>(list: &mut Vec<T>, item: T) {
    if list.len() < LIST_CAP {
        list.push(item);
    }
}
