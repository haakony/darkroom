//! YuNet (2023mar) face detection: BGR 0..255 input padded to a multiple of 32, and
//! anchor-free heads per stride (cls, obj, bbox, kps) decoded as OpenCV's FaceDetectorYN does.

use anyhow::{Context, Result};
use image::RgbImage;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tract_onnx::prelude::*;

pub const STRIDES: [usize; 3] = [8, 16, 32];

/// A face in detector pixel coordinates: box corner and size, five landmarks
/// (eyes, nose tip, mouth corners; image-left first) and the score.
#[derive(Clone, Debug, PartialEq)]
pub struct Detection {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
    pub landmarks: [f32; 10],
}

impl Detection {
    pub fn iou(&self, o: &Detection) -> f32 {
        let ix = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let iy = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        if ix <= 0.0 || iy <= 0.0 {
            return 0.0;
        }
        let inter = ix * iy;
        inter / (self.w * self.h + o.w * o.h - inter)
    }

    /// The same face with every coordinate multiplied by `k`.
    pub fn scaled(&self, k: f32) -> Detection {
        let mut d = self.clone();
        (d.x, d.y, d.w, d.h) = (d.x * k, d.y * k, d.w * k, d.h * k);
        d.landmarks.iter_mut().for_each(|v| *v *= k);
        d
    }
}

/// One stride's head outputs, flattened row-major over its `rows` x `cols` grid.
pub struct Heads<'a> {
    pub stride: usize,
    pub cols: usize,
    pub cls: &'a [f32],
    pub obj: &'a [f32],
    pub bbox: &'a [f32],
    pub kps: &'a [f32],
}

/// Candidates scoring at least `threshold`, before NMS.
pub fn decode(heads: &[Heads], threshold: f32) -> Vec<Detection> {
    let mut out = Vec::new();
    for h in heads {
        let s = h.stride as f32;
        for (i, (&c, &o)) in h.cls.iter().zip(h.obj).enumerate() {
            let score = (c.clamp(0.0, 1.0) * o.clamp(0.0, 1.0)).sqrt();
            if score < threshold {
                continue;
            }
            let (col, row) = ((i % h.cols) as f32, (i / h.cols) as f32);
            let b = &h.bbox[i * 4..i * 4 + 4];
            let (cx, cy) = ((col + b[0]) * s, (row + b[1]) * s);
            let (w, hh) = (b[2].exp() * s, b[3].exp() * s);
            let k = &h.kps[i * 10..i * 10 + 10];
            let mut landmarks = [0f32; 10];
            for n in 0..5 {
                landmarks[2 * n] = (k[2 * n] + col) * s;
                landmarks[2 * n + 1] = (k[2 * n + 1] + row) * s;
            }
            out.push(Detection {
                x: cx - w / 2.0,
                y: cy - hh / 2.0,
                w,
                h: hh,
                score,
                landmarks,
            });
        }
    }
    out
}

/// Greedy non-maximum suppression: best score first, dropping overlaps above `iou`.
pub fn nms(mut dets: Vec<Detection>, iou: f32, top_k: usize) -> Vec<Detection> {
    dets.sort_by(|a, b| b.score.total_cmp(&a.score));
    dets.truncate(top_k);
    let mut keep: Vec<Detection> = Vec::new();
    for d in dets {
        if keep.iter().all(|k| k.iou(&d) <= iou) {
            keep.push(d);
        }
    }
    keep
}

type Plan = Arc<TypedSimplePlan>;

pub struct Detector {
    model: InferenceModel,
    plans: Mutex<HashMap<(usize, usize), Plan>>,
    pub threshold: f32,
    pub nms_iou: f32,
}

impl Detector {
    pub fn load(path: &Path) -> Result<Detector> {
        let model = tract_onnx::onnx()
            .with_ignore_value_info(true)
            .with_ignore_output_shapes(true)
            .model_for_path(path)
            .with_context(|| format!("loading {}", path.display()))?;
        let names = ["cls", "obj", "bbox", "kps"];
        let labels: Vec<String> = STRIDES
            .iter()
            .flat_map(|s| names.map(|n| format!("{n}_{s}")))
            .collect();
        let mut model = model;
        let outlets = labels
            .iter()
            .map(|l| {
                model
                    .find_outlet_label(l)
                    .with_context(|| format!("no output {l}"))
            })
            .collect::<Result<Vec<_>>>()?;
        model.select_output_outlets(&outlets)?;
        Ok(Detector {
            model,
            plans: Mutex::new(HashMap::new()),
            threshold: 0.8,
            nms_iou: 0.3,
        })
    }

    fn plan(&self, h: usize, w: usize) -> Result<Plan> {
        if let Some(p) = self
            .plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(h, w))
        {
            return Ok(p.clone());
        }
        let m = self.model.clone();
        let m = m.with_input_fact(0, f32::fact([1, 3, h, w]).into())?;
        let plan = m.into_optimized()?.into_runnable()?;
        let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
        if plans.len() >= 8 {
            plans.clear();
        }
        plans.insert((h, w), plan.clone());
        Ok(plan)
    }

    /// Faces in `img` (already at detection size), in its pixel coordinates.
    pub fn detect(&self, img: &RgbImage) -> Result<Vec<Detection>> {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let (pw, ph) = (w.div_ceil(32).max(1) * 32, h.div_ceil(32).max(1) * 32);
        let mut input = tract_ndarray::Array4::<f32>::zeros((1, 3, ph, pw));
        for (x, y, p) in img.enumerate_pixels() {
            let (x, y) = (x as usize, y as usize);
            // BGR order, unscaled.
            for c in 0..3 {
                input[[0, c, y, x]] = p.0[2 - c] as f32;
            }
        }
        let out = self.plan(ph, pw)?.run(tvec!(Tensor::from(input).into()))?;
        let views = out.iter().map(|t| floats(t)).collect::<Result<Vec<_>>>()?;
        let heads: Vec<Heads> = STRIDES
            .iter()
            .enumerate()
            .map(|(i, &s)| Heads {
                stride: s,
                cols: pw / s,
                cls: views[i * 4],
                obj: views[i * 4 + 1],
                bbox: views[i * 4 + 2],
                kps: views[i * 4 + 3],
            })
            .collect();
        Ok(nms(decode(&heads, self.threshold), self.nms_iou, 5000))
    }
}

/// The values of an f32 output tensor.
pub(crate) fn floats(t: &TValue) -> Result<&[f32]> {
    t.try_as_plain_ram()?.as_slice::<f32>()
}
