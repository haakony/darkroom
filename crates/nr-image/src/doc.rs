//! The edit document: versioned JSON, missing keys mean defaults, and partial documents
//! (presets, paste) merge key by key.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditDoc {
    pub v: u32,
    pub wb: Wb,
    /// Stops, -5..5.
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    /// Points `[x, y]` in 0..1 on display-encoded values, sorted by x.
    pub curve: Vec<[f32; 2]>,
    pub hsl: Hsl,
    pub vibrance: f32,
    pub saturation: f32,
    pub lut: Option<LutRef>,
    pub crop: Option<Crop>,
    pub sharpen: Sharpen,
    pub nr: Nr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wb {
    pub temp: f32,
    pub tint: f32,
}

/// Per band: red, orange, yellow, green, aqua, blue, purple, magenta; each -100..100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hsl {
    pub hue: [f32; 8],
    pub sat: [f32; 8],
    pub lum: [f32; 8],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LutSpace {
    /// The LUT expects sRGB-encoded input (most `.cube` looks and HaldCLUTs).
    #[default]
    Srgb,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LutRef {
    pub id: u32,
    pub strength: f32,
    pub space: LutSpace,
}

impl Default for LutRef {
    fn default() -> Self {
        LutRef {
            id: 0,
            strength: 1.0,
            space: LutSpace::Srgb,
        }
    }
}

/// A rectangle in 0..1 of the oriented image; `angle` (degrees) turns the content about
/// the rectangle's centre.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Crop {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            angle: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sharpen {
    /// 0..150.
    pub amount: f32,
    /// Pixels at full resolution, 0.5..3.
    pub radius: f32,
}

impl Default for Sharpen {
    fn default() -> Self {
        Sharpen {
            amount: 0.0,
            radius: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Nr {
    pub luma: f32,
    pub color: f32,
}

impl Default for EditDoc {
    fn default() -> Self {
        EditDoc {
            v: VERSION,
            wb: Wb::default(),
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            curve: vec![[0.0, 0.0], [1.0, 1.0]],
            hsl: Hsl::default(),
            vibrance: 0.0,
            saturation: 0.0,
            lut: None,
            crop: None,
            sharpen: Sharpen::default(),
            nr: Nr::default(),
        }
    }
}

fn clamp(v: &mut f32, lo: f32, hi: f32) {
    *v = if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
}

impl EditDoc {
    /// Parses a full or partial document; missing keys take their defaults and values
    /// are clamped to their ranges.
    pub fn parse(v: &Value) -> Result<EditDoc> {
        if v.is_null() {
            return Ok(EditDoc::default());
        }
        let mut d: EditDoc = serde_json::from_value(v.clone()).context("bad edit document")?;
        d.sanitize();
        Ok(d)
    }

    pub fn parse_str(s: &str) -> Result<EditDoc> {
        EditDoc::parse(&serde_json::from_str(s)?)
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    pub fn sanitize(&mut self) {
        self.v = VERSION;
        clamp(&mut self.exposure, -5.0, 5.0);
        for v in [
            &mut self.wb.temp,
            &mut self.wb.tint,
            &mut self.contrast,
            &mut self.highlights,
            &mut self.shadows,
            &mut self.whites,
            &mut self.blacks,
            &mut self.vibrance,
            &mut self.saturation,
        ] {
            clamp(v, -100.0, 100.0);
        }
        let h = &mut self.hsl;
        for v in h.hue.iter_mut().chain(&mut h.sat).chain(&mut h.lum) {
            clamp(v, -100.0, 100.0);
        }
        for p in &mut self.curve {
            clamp(&mut p[0], 0.0, 1.0);
            clamp(&mut p[1], 0.0, 1.0);
        }
        self.curve.sort_by(|a, b| a[0].total_cmp(&b[0]));
        self.curve.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-4);
        self.curve.truncate(32);
        if self.curve.len() < 2 {
            self.curve = EditDoc::default().curve;
        }
        if let Some(l) = &mut self.lut {
            clamp(&mut l.strength, 0.0, 1.0);
        }
        if self.lut.is_some_and(|l| l.strength == 0.0 || l.id == 0) {
            self.lut = None;
        }
        if let Some(c) = &mut self.crop {
            clamp(&mut c.angle, -45.0, 45.0);
            clamp(&mut c.x, 0.0, 0.99);
            clamp(&mut c.y, 0.0, 0.99);
            clamp(&mut c.w, 0.01, 1.0 - c.x);
            clamp(&mut c.h, 0.01, 1.0 - c.y);
        }
        if self.crop == Some(Crop::default()) {
            self.crop = None;
        }
        clamp(&mut self.sharpen.amount, 0.0, 150.0);
        clamp(&mut self.sharpen.radius, 0.5, 3.0);
        clamp(&mut self.nr.luma, 0.0, 100.0);
        clamp(&mut self.nr.color, 0.0, 100.0);
    }

    /// True when rendering with this document changes nothing.
    pub fn is_identity(&self) -> bool {
        let curve_flat = self.curve.iter().all(|p| (p[0] - p[1]).abs() < 1e-4);
        let base = EditDoc {
            curve: self.curve.clone(),
            sharpen: Sharpen {
                radius: self.sharpen.radius,
                amount: 0.0,
            },
            ..EditDoc::default()
        };
        curve_flat && *self == base
    }
}

/// Merges `patch` into `base` key by key: objects recurse, anything else (arrays,
/// numbers, `null`) replaces.
pub fn merge(base: &Value, patch: &Value) -> Value {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            let mut out = b.clone();
            for (k, v) in p {
                let merged = match out.get(k) {
                    Some(old) => merge(old, v),
                    None => v.clone(),
                };
                out.insert(k.clone(), merged);
            }
            Value::Object(out)
        }
        (_, p) => p.clone(),
    }
}

/// A short history label naming what changed between two documents.
pub fn label(old: &EditDoc, new: &EditDoc) -> String {
    let (a, b) = (old.to_value(), new.to_value());
    let names = [
        ("wb", "White balance"),
        ("exposure", "Exposure"),
        ("contrast", "Contrast"),
        ("highlights", "Highlights"),
        ("shadows", "Shadows"),
        ("whites", "Whites"),
        ("blacks", "Blacks"),
        ("curve", "Tone curve"),
        ("hsl", "HSL"),
        ("vibrance", "Vibrance"),
        ("saturation", "Saturation"),
        ("lut", "LUT"),
        ("crop", "Crop"),
        ("sharpen", "Sharpening"),
        ("nr", "Noise reduction"),
    ];
    let changed: Vec<&str> = names
        .iter()
        .filter(|(k, _)| a.get(k) != b.get(k))
        .map(|(_, n)| *n)
        .collect();
    match changed.len() {
        0 => "No change".into(),
        1 | 2 => changed.join(", "),
        n => format!("{n} settings"),
    }
}
