//! Detail on display-encoded values: unsharp-mask sharpening of luma, edge-aware luma
//! noise reduction (self-guided filter) and colour noise reduction by blurring chroma.

use crate::Rgbf;
use crate::scratch::PLANES;
use rayon::prelude::*;

/// Separable convolution with a symmetric kernel (`k[0]` is the centre), edges clamped.
fn conv(plane: &[f32], w: usize, h: usize, k: &[f32]) -> Vec<f32> {
    let r = k.len() as isize - 1;
    let mut tmp = PLANES.take(w * h);
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
        let row = &plane[y * w..(y + 1) * w];
        for (x, o) in out.iter_mut().enumerate() {
            let mut acc = row[x] * k[0];
            for (i, &kv) in k.iter().enumerate().skip(1) {
                let a = x.saturating_sub(i);
                let b = (x + i).min(w - 1);
                acc += (row[a] + row[b]) * kv;
            }
            *o = acc;
        }
    });
    let mut out = PLANES.take(w * h);
    out.par_chunks_mut(w).enumerate().for_each(|(y, o)| {
        let row = |d: isize| {
            let sy = (y as isize + d).clamp(0, h as isize - 1) as usize;
            &tmp[sy * w..(sy + 1) * w]
        };
        for (ov, &tv) in o.iter_mut().zip(row(-r)) {
            *ov = tv * k[r as usize];
        }
        for d in -r + 1..=r {
            let kv = k[d.unsigned_abs()];
            for (ov, &tv) in o.iter_mut().zip(row(d)) {
                *ov += tv * kv;
            }
        }
    });
    PLANES.give(tmp);
    out
}

fn gauss_kernel(sigma: f32) -> Vec<f32> {
    let r = (3.0 * sigma).ceil().max(1.0) as usize;
    let mut k: Vec<f32> = (0..=r)
        .map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = k[0] + 2.0 * k[1..].iter().sum::<f32>();
    k.iter_mut().for_each(|v| *v /= sum);
    k
}

fn box_kernel(r: usize) -> Vec<f32> {
    vec![1.0 / (2 * r + 1) as f32; r + 1]
}

/// A plane computed per pixel, in a recycled buffer.
fn map(img: &Rgbf, f: impl Fn(&[f32; 3]) -> f32 + Sync) -> Vec<f32> {
    let mut out = PLANES.take(img.px.len());
    out.par_iter_mut().zip(&img.px).for_each(|(o, p)| *o = f(p));
    out
}

fn luma(p: &[f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Unsharp mask on luma: `amount` 0..150, `sigma` in output pixels.
pub fn sharpen(img: &mut Rgbf, amount: f32, sigma: f32) {
    if amount <= 0.0 {
        return;
    }
    let (w, h) = (img.w as usize, img.h as usize);
    let y = map(img, luma);
    let blur = conv(&y, w, h, &gauss_kernel(sigma));
    let k = amount / 100.0;
    img.px.par_iter_mut().enumerate().for_each(|(i, p)| {
        let d = (y[i] - blur[i]) * k;
        *p = p.map(|v| v + d);
    });
    PLANES.give(y);
    PLANES.give(blur);
}

/// Luma and colour noise reduction (0..100 each); `scale` is output pixels per
/// full-resolution pixel, so previews blur less than full-size exports.
pub fn denoise(img: &mut Rgbf, luma_amt: f32, color_amt: f32, scale: f32) {
    let (w, h) = (img.w as usize, img.h as usize);
    if luma_amt > 0.0 {
        let i = map(img, luma);
        let r = ((2.0 * scale).round() as usize).max(1);
        let eps = (luma_amt / 100.0 * 0.05).powi(2);
        let bk = box_kernel(r);
        let ii = map(img, |p| luma(p) * luma(p));
        let (mut a, mut b) = (conv(&i, w, h, &bk), conv(&ii, w, h, &bk));
        a.par_iter_mut().zip(b.par_iter_mut()).for_each(|(m, m2)| {
            let var = (*m2 - *m * *m).max(0.0);
            let ak = var / (var + eps);
            (*m, *m2) = (ak, *m - ak * *m);
        });
        let (ma, mb) = (conv(&a, w, h, &bk), conv(&b, w, h, &bk));
        img.px.par_iter_mut().enumerate().for_each(|(k, p)| {
            let d = ma[k] * i[k] + mb[k] - i[k];
            *p = p.map(|v| v + d);
        });
        for v in [i, ii, a, b, ma, mb] {
            PLANES.give(v);
        }
    }
    if color_amt > 0.0 {
        let y = map(img, luma);
        let cb = map(img, |p| p[2] - luma(p));
        let cr = map(img, |p| p[0] - luma(p));
        let sigma = (color_amt / 100.0 * 6.0 * scale).max(0.6);
        let k = gauss_kernel(sigma);
        let (cb2, cr2) = (conv(&cb, w, h, &k), conv(&cr, w, h, &k));
        img.px.par_iter_mut().enumerate().for_each(|(i, p)| {
            let r = y[i] + cr2[i];
            let b = y[i] + cb2[i];
            let g = (y[i] - 0.2126 * r - 0.0722 * b) / 0.7152;
            *p = [r, g, b];
        });
        for v in [y, cb, cr, cb2, cr2] {
            PLANES.give(v);
        }
    }
}
