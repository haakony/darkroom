//! The develop pipeline: geometry from the linear decode to the output size, then white
//! balance, exposure, tone, colour, LUT, noise reduction and sharpening.

use crate::color::ColorOps;
use crate::doc::{EditDoc, LutSpace};
use crate::linear::{linear_to_srgb, srgb_to_linear};
use crate::lut::Lut;
use crate::tone::{self, Base, ToneLut};
use crate::{Rgbf, detail, geom};
use rayon::prelude::*;

pub struct Params<'a> {
    pub doc: &'a EditDoc,
    /// The LUT `doc.lut` names, already loaded; ignored when `doc.lut` is `None`.
    pub lut: Option<&'a Lut>,
    pub base: Base,
    /// Long edge of the output; `None` keeps the full-resolution crop size.
    pub edge: Option<u32>,
}

/// A rendered image: display-encoded sRGB floats in 0..1.
pub type Rendered = Rgbf;

/// Crop and straighten `src` (a decode of an image `full` pixels in size) to the output
/// size; also returns output pixels per full-resolution pixel.
pub fn geometry(src: &Rgbf, full: (u32, u32), doc: &EditDoc, edge: Option<u32>) -> (Rgbf, f32) {
    let out = geom::output_size(full, doc.crop, edge);
    let crop_w = doc.crop.map_or(1.0, |c| c.w) * full.0 as f32;
    (
        geom::apply(src, doc.crop, out),
        out.0 as f32 / crop_w.max(1.0),
    )
}

/// Everything after geometry, on an image already at output size.
pub fn finish(mut img: Rgbf, scale: f32, p: &Params) -> Rendered {
    let d = p.doc;
    let exposure = d.exposure + p.base.exposure;
    let ident_m = d.wb.temp == 0.0 && d.wb.tint == 0.0 && exposure == 0.0;
    let m = tone::wb_matrix(d.wb.temp, d.wb.tint, exposure);
    let tl = ToneLut::new(d, p.base);
    let color = ColorOps::new(d);
    let lut = d.lut.and_then(|r| p.lut.map(|l| (l, r.strength, r.space)));
    img.px.par_iter_mut().for_each(|px| {
        let lin = if ident_m { *px } else { tone::apply(&m, *px) };
        let mut x = lin.map(|v| tl.eval(tone::encode(v)));
        if let Some(c) = &color {
            x = c.apply(x);
        }
        if let Some((l, k, space)) = lut {
            let out = match space {
                LutSpace::Srgb => l.eval(x),
                LutSpace::Linear => l
                    .eval(x.map(srgb_to_linear))
                    .map(|v| linear_to_srgb(v.clamp(0.0, 1.0))),
            };
            x = std::array::from_fn(|c| x[c] + (out[c] - x[c]) * k);
        }
        *px = x;
    });
    if d.nr.luma > 0.0 || d.nr.color > 0.0 {
        detail::denoise(&mut img, d.nr.luma, d.nr.color, scale);
    }
    if d.sharpen.amount > 0.0 {
        detail::sharpen(
            &mut img,
            d.sharpen.amount,
            (d.sharpen.radius * scale).max(0.5),
        );
    }
    img.px
        .par_iter_mut()
        .for_each(|p| *p = p.map(|v| v.clamp(0.0, 1.0)));
    img
}

/// Renders `doc` on a linear decode `src` of an image `full` pixels in size.
pub fn render(src: &Rgbf, full: (u32, u32), p: &Params) -> Rendered {
    let (img, scale) = geometry(src, full, p.doc, p.edge);
    finish(img, scale, p)
}
