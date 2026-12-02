//! Built-in looks generated in code as 33-point cubes on sRGB-encoded values, so the
//! LUT strip is never empty and nothing ships under someone else's licence.

use crate::lut::Lut;

pub struct Look {
    pub name: &'static str,
    f: fn([f32; 3]) -> [f32; 3],
}

fn luma(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn sat(p: [f32; 3], k: f32) -> [f32; 3] {
    let y = luma(p);
    p.map(|v| y + (v - y) * k)
}

/// A gentle S around mid-grey; `k` > 1 adds contrast.
fn s_curve(v: f32, k: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v < 0.5 {
        0.5 * (2.0 * v).powf(k)
    } else {
        1.0 - 0.5 * (2.0 * (1.0 - v)).powf(k)
    }
}

fn warm_film(p: [f32; 3]) -> [f32; 3] {
    let p = sat(p, 0.85);
    let [r, g, b] = p.map(|v| 0.04 + 0.92 * s_curve(v, 1.15));
    [r * 1.04 + 0.01, g * 1.0 + 0.005, b * 0.9]
}

fn cool_matte(p: [f32; 3]) -> [f32; 3] {
    let p = sat(p, 0.8);
    let y = luma(p);
    let shadow = (1.0 - y).powi(2);
    let [r, g, b] = p.map(|v| 0.08 + 0.86 * v);
    [r - 0.02 * shadow, g + 0.005, b + 0.05 * shadow]
}

fn teal_orange(p: [f32; 3]) -> [f32; 3] {
    let y = luma(p);
    let t = y.clamp(0.0, 1.0);
    let teal = [y - 0.06, y + 0.02, y + 0.07];
    let orange = [y + 0.08, y + 0.01, y - 0.08];
    let tint: [f32; 3] = std::array::from_fn(|c| mix(teal[c], orange[c], t) - y);
    let p = sat(p, 1.1);
    std::array::from_fn(|c| s_curve(p[c] + tint[c] * 0.8, 1.1))
}

fn classic_mono(p: [f32; 3]) -> [f32; 3] {
    let y = 0.35 * p[0] + 0.55 * p[1] + 0.10 * p[2];
    [s_curve(y, 1.3); 3]
}

fn faded_summer(p: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = sat(p, 0.9);
    [
        0.06 + 0.94 * s_curve(r, 0.95),
        0.05 + 0.92 * g,
        0.10 + 0.78 * s_curve(b, 1.1),
    ]
}

fn bleach(p: [f32; 3]) -> [f32; 3] {
    let p = sat(p, 0.45);
    p.map(|v| s_curve(v, 1.6))
}

pub const LOOKS: [Look; 6] = [
    Look {
        name: "Warm Film",
        f: warm_film,
    },
    Look {
        name: "Cool Matte",
        f: cool_matte,
    },
    Look {
        name: "Teal & Orange",
        f: teal_orange,
    },
    Look {
        name: "Classic Mono",
        f: classic_mono,
    },
    Look {
        name: "Faded Summer",
        f: faded_summer,
    },
    Look {
        name: "Bleach Bypass",
        f: bleach,
    },
];

impl Look {
    pub fn lut(&self) -> Lut {
        let f = self.f;
        let mut l = Lut::from_fn(33, |p| f(p).map(|v| v.clamp(0.0, 1.0)));
        l.title = Some(self.name.into());
        l
    }
}

/// The built-in look in slot `i` (0-based), as stored by the catalog's builtin rows.
pub fn builtin(i: usize) -> Option<Lut> {
    LOOKS.get(i).map(Look::lut)
}
