//! Decoding and the develop pipeline: RAW and bitmap decoders, the edit document, and
//! one CPU renderer shared by live previews, thumbnails and export.

pub mod color;
pub mod cube;
pub mod curve;
pub mod decode;
pub mod detail;
pub mod doc;
pub mod export;
pub mod geom;
pub mod linear;
pub mod looks;
pub mod lut;
pub mod output;
pub mod preview;
pub mod proxy;
pub mod raw;
pub mod render;
pub mod resample;
pub mod scratch;
pub mod tone;

pub use doc::EditDoc;
pub use lut::Lut;
pub use proxy::{Proxy, ProxyCache};
pub use render::{Rendered, render};

use std::path::Path;

/// An RGB image of linear-light floats (Rec.709 primaries) or, later in the
/// pipeline, display-encoded floats; rows are contiguous.
#[derive(Clone, Debug, PartialEq)]
pub struct Rgbf {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[f32; 3]>,
}

impl Rgbf {
    pub fn new(w: u32, h: u32) -> Rgbf {
        Rgbf {
            w,
            h,
            px: vec![[0.0; 3]; w as usize * h as usize],
        }
    }

    pub fn at(&self, x: u32, y: u32) -> [f32; 3] {
        self.px[y as usize * self.w as usize + x as usize]
    }

    pub fn bytes(&self) -> usize {
        self.px.len() * 12
    }

    /// A copy in a recycled buffer (see `scratch`); hand it back with `output::recycle`.
    pub fn pooled_clone(&self) -> Rgbf {
        use rayon::prelude::*;
        let mut px = scratch::PIXELS.take(self.px.len());
        px.par_chunks_mut(4096)
            .zip(self.px.par_chunks(4096))
            .for_each(|(o, i)| o.copy_from_slice(i));
        Rgbf {
            w: self.w,
            h: self.h,
            px,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
    Tiff,
    Heif,
    /// Camera RAW; developed from sensor data, or shown through its embedded preview.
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
mod tests_doc;
#[cfg(test)]
mod tests_export;
#[cfg(test)]
mod tests_lut;
#[cfg(test)]
mod tests_ops;
