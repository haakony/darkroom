//! RAW development from sensor data behind a trait, falling back to the embedded preview
//! when the decoder does not support the camera (or fails on the file).

use crate::{RawKind, Rgbf, linear, preview};
use anyhow::{Context, Result, anyhow};
use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
use std::path::Path;

/// Where a linear decode came from; RAW previews are already rendered by the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Bitmap,
    Sensor,
    Preview,
}

pub trait RawDecoder: Send + Sync {
    /// Demosaiced, white-balanced (as shot) linear Rec.709 RGB, not yet oriented.
    fn develop(&self, path: &Path) -> Result<Rgbf>;
}

/// The `rawler` decoder: demosaic, as-shot white balance, camera colour matrix to
/// linear sRGB primaries, default crop; no gamma.
pub struct Rawler;

impl RawDecoder for Rawler {
    fn develop(&self, path: &Path) -> Result<Rgbf> {
        let raw = rawler::decode_file(path).map_err(|e| anyhow!("rawler: {e}"))?;
        let dev = RawDevelop::new_with(&[
            ProcessingStep::Rescale,
            ProcessingStep::Demosaic,
            ProcessingStep::FujiRotate,
            ProcessingStep::CropActiveArea,
            ProcessingStep::WhiteBalance,
            ProcessingStep::Calibrate,
            ProcessingStep::CropDefault,
        ]);
        let out = dev
            .develop_intermediate(&raw)
            .map_err(|e| anyhow!("rawler develop: {e}"))?;
        let (dim, px) = match out {
            Intermediate::ThreeColor(p) => (p.dim(), p.data),
            Intermediate::Monochrome(p) => (p.dim(), p.data.iter().map(|&v| [v; 3]).collect()),
            Intermediate::FourColor(_) => anyhow::bail!("four-colour output is not supported"),
        };
        Ok(Rgbf {
            w: dim.w as u32,
            h: dim.h as u32,
            px: px.into_iter().map(|p| p.map(|v| v.max(0.0))).collect(),
        })
    }
}

/// Sensor data through `dec`, or the largest embedded preview when that fails.
pub fn decode(path: &Path, kind: RawKind, dec: &dyn RawDecoder) -> Result<(Rgbf, Origin)> {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dec.develop(path)))
        .unwrap_or_else(|_| Err(anyhow!("RAW decoder panicked")));
    match res {
        Ok(img) => Ok((img, Origin::Sensor)),
        Err(e) => {
            tracing::info!("{}: {e:#}; using the embedded preview", path.display());
            let (_, jpeg) = preview::largest(path, kind)?.context("no embedded preview")?;
            let img = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg)?;
            Ok((linear::from_rgb8(&img.into_rgb8()), Origin::Preview))
        }
    }
}

/// A decoder that always refuses, so callers get the embedded preview (tests, and
/// a switch for machines where sensor decoding is too slow).
pub struct PreviewOnly;

impl RawDecoder for PreviewOnly {
    fn develop(&self, _: &Path) -> Result<Rgbf> {
        anyhow::bail!("sensor decoding is off")
    }
}
