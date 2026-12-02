//! Indexes folders of real photos into a catalog: scanning, metadata, thumbnails and
//! the cached preview tiers. Photo folders are only ever read, never written.

mod batch;
pub mod cache;
pub mod decode;
pub mod events;
pub mod images;
pub mod indexer;
mod looks;
pub mod meta;
mod pass;
pub mod preview;
pub mod relink;
pub mod roots;
pub mod scan;
pub mod sidecar;
pub mod store;
pub mod watch;
pub mod xmpdb;
pub mod xmpq;
mod xmpwrite;

pub use events::{Event, EventSink, Phase};
pub use images::{Images, Source};
pub use indexer::{Indexer, Options};
pub use xmpq::XmpQueue;

use std::path::Path;

/// Long-edge sizes for the three image tiers.
pub const THUMB_EDGE: u32 = 384;
pub const PREVIEW_EDGE: u32 = 2048;
pub const FULL_EDGE: u32 = 3000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
    Tiff,
    Heif,
    /// Camera RAW; shown through its embedded preview JPEG.
    Raw(RawKind),
}

/// How a RAW file's metadata and preview are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawKind {
    /// TIFF-structured: ARW, CR2, NEF, DNG, ORF, RW2, PEF, SRW.
    Tiff,
    Cr3,
    Raf,
}

impl Format {
    pub fn from_path(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "jpg" | "jpeg" | "jpe" => Format::Jpeg,
            "png" => Format::Png,
            "tif" | "tiff" => Format::Tiff,
            "heic" | "heif" | "hif" => Format::Heif,
            "arw" | "sr2" | "srf" | "cr2" | "nef" | "nrw" | "dng" | "orf" | "rw2" | "pef"
            | "srw" => Format::Raw(RawKind::Tiff),
            "cr3" => Format::Raw(RawKind::Cr3),
            "raf" => Format::Raw(RawKind::Raf),
            _ => return None,
        })
    }

    /// The value stored in `photos.format`.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
            Format::Tiff => "tiff",
            Format::Heif => "heif",
            Format::Raw(_) => "raw",
        }
    }

    /// Reads back `photos.format`; RAW needs the file name to tell its layout.
    pub fn from_db(format: &str, file_name: &str) -> Option<Format> {
        match format {
            "raw" => {
                Format::from_path(Path::new(file_name)).filter(|f| matches!(f, Format::Raw(_)))
            }
            "jpeg" => Some(Format::Jpeg),
            "png" => Some(Format::Png),
            "tiff" => Some(Format::Tiff),
            "heif" => Some(Format::Heif),
            _ => None,
        }
    }
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_files;
#[cfg(test)]
mod tests_indexer;
#[cfg(test)]
mod tests_rig;
#[cfg(test)]
mod tests_watch;
#[cfg(test)]
mod tests_xmpq;
