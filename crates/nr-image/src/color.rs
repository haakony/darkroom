//! HSL by eight hue bands with smooth (raised-cosine) weights between neighbouring
//! band centres, then vibrance and saturation, on display-encoded RGB.

use crate::doc::EditDoc;

/// Band centres in degrees: red, orange, yellow, green, aqua, blue, purple, magenta.
pub const CENTRES: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 270.0, 300.0];

/// The two bands a hue falls between and their weights (summing to 1).
pub fn band_weights(h: f32) -> [(usize, f32); 2] {
    let h = h.rem_euclid(360.0);
    let i = CENTRES.iter().rposition(|&c| c <= h).unwrap_or(0);
    let (c0, c1) = (CENTRES[i], if i == 7 { 360.0 } else { CENTRES[i + 1] });
    let t = (h - c0) / (c1 - c0);
    let w1 = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
    [(i, 1.0 - w1), ((i + 1) % 8, w1)]
}

pub fn rgb_to_hsl([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    if d < 1e-6 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if mx == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    [h, s.min(1.0), l]
}

pub fn hsl_to_rgb([h, s, l]: [f32; 3]) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m]
}

/// Precomputed colour settings; `None` from `new` when they change nothing.
pub struct ColorOps {
    hue: [f32; 8],
    sat: [f32; 8],
    lum: [f32; 8],
    vibrance: f32,
    saturation: f32,
}

impl ColorOps {
    pub fn new(d: &EditDoc) -> Option<ColorOps> {
        let h = &d.hsl;
        let any = h.hue.iter().chain(&h.sat).chain(&h.lum).any(|&v| v != 0.0)
            || d.vibrance != 0.0
            || d.saturation != 0.0;
        any.then(|| ColorOps {
            hue: h.hue.map(|v| v / 100.0 * 30.0),
            sat: h.sat.map(|v| v / 100.0),
            lum: h.lum.map(|v| v / 100.0),
            vibrance: d.vibrance / 100.0,
            saturation: d.saturation / 100.0,
        })
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let [h, s, l] = rgb_to_hsl(rgb);
        if s < 1e-5 {
            return rgb;
        }
        let (mut dh, mut ds, mut dl, mut skin) = (0.0, 0.0, 0.0, 0.0);
        for (b, w) in band_weights(h) {
            dh += w * self.hue[b];
            ds += w * self.sat[b];
            dl += w * self.lum[b];
            if b == 1 {
                skin += w;
            }
        }
        let mut s2 = s * (1.0 + ds);
        let l2 = (l * 2f32.powf(dl * 0.6 * s)).clamp(0.0, 1.0);
        let v = self.vibrance;
        let protect = if v > 0.0 { 1.0 - 0.6 * skin } else { 1.0 };
        s2 *= 1.0 + v * protect * (1.0 - s2.clamp(0.0, 1.0));
        s2 *= 1.0 + self.saturation;
        hsl_to_rgb([h + dh, s2.clamp(0.0, 1.0), l2])
    }
}
