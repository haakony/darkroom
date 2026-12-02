use crate::align::{self, Similarity, TEMPLATE};
use crate::yunet::{Detection, Heads, decode, nms};
use crate::{Engine, models, sface};
use image::{Rgb, RgbImage};

fn det(x: f32, y: f32, w: f32, score: f32) -> Detection {
    Detection {
        x,
        y,
        w,
        h: w,
        score,
        landmarks: [0.0; 10],
    }
}

#[test]
fn decode_places_boxes_and_landmarks_on_the_stride_grid() {
    // A 2x2 grid at stride 8; only cell (row 1, col 0) scores above the threshold.
    let cls = [0.1, 0.1, 0.81, 0.1];
    let obj = [0.1, 0.1, 1.0, 0.1];
    let mut bbox = [0f32; 16];
    bbox[8..12].copy_from_slice(&[0.5, 0.25, 2f32.ln(), 0.0]);
    let mut kps = [0f32; 40];
    kps[20..30].copy_from_slice(&[0.0, 0.0, 1.0, 0.0, 0.5, 0.5, 0.0, 1.0, 1.0, 1.0]);
    let heads = [Heads {
        stride: 8,
        cols: 2,
        cls: &cls,
        obj: &obj,
        bbox: &bbox,
        kps: &kps,
    }];
    let out = decode(&heads, 0.5);
    assert_eq!(out.len(), 1);
    let d = &out[0];
    assert!((d.score - 0.9).abs() < 1e-6, "sqrt(0.81 * 1.0)");
    // Centre (0 + 0.5, 1 + 0.25) * 8 = (4, 10); size (2 * 8, 1 * 8).
    assert_eq!((d.x, d.y, d.w, d.h), (4.0 - 8.0, 10.0 - 4.0, 16.0, 8.0));
    assert_eq!(&d.landmarks[..4], &[0.0, 8.0, 8.0, 8.0]);
    assert_eq!(&d.landmarks[8..], &[8.0, 16.0]);
}

#[test]
fn decode_clamps_scores_and_skips_low_ones() {
    let cls = [1.7, 0.2];
    let obj = [-0.3, 0.2];
    let heads = [Heads {
        stride: 32,
        cols: 2,
        cls: &cls,
        obj: &obj,
        bbox: &[0.0; 8],
        kps: &[0.0; 20],
    }];
    assert!(decode(&heads, 0.1).iter().all(|d| d.score <= 1.0));
    assert_eq!(
        decode(&heads, 0.1).len(),
        1,
        "the clamped-to-zero cell is dropped"
    );
    assert!(decode(&heads, 0.3).is_empty());
}

#[test]
fn nms_keeps_the_best_of_overlapping_boxes() {
    let dets = vec![
        det(0.0, 0.0, 10.0, 0.80),
        det(1.0, 1.0, 10.0, 0.95),
        det(50.0, 50.0, 10.0, 0.85),
        det(52.0, 50.0, 10.0, 0.70),
    ];
    let kept = nms(dets, 0.3, 100);
    let scores: Vec<f32> = kept.iter().map(|d| d.score).collect();
    assert_eq!(scores, vec![0.95, 0.85]);
    assert_eq!(nms(vec![det(0.0, 0.0, 1.0, 0.9); 3], 0.3, 1).len(), 1);
}

#[test]
fn iou_of_known_boxes() {
    let a = det(0.0, 0.0, 10.0, 1.0);
    assert_eq!(a.iou(&a), 1.0);
    assert_eq!(a.iou(&det(20.0, 0.0, 10.0, 1.0)), 0.0);
    let half = det(5.0, 0.0, 10.0, 1.0);
    let expect = 50.0 / 150.0;
    assert!((a.iou(&half) - expect).abs() < 1e-6);
}

#[test]
fn similarity_recovers_a_known_transform() {
    let truth = Similarity {
        a: 0.8 * 30f32.to_radians().cos(),
        b: 0.8 * 30f32.to_radians().sin(),
        tx: 12.0,
        ty: -7.0,
    };
    let src: Vec<[f32; 2]> = TEMPLATE.iter().map(|p| [p[0] * 3.0, p[1] * 2.0]).collect();
    let dst: Vec<[f32; 2]> = src
        .iter()
        .map(|p| {
            let (x, y) = truth.apply(p[0], p[1]);
            [x, y]
        })
        .collect();
    let got = align::estimate(&src, &dst);
    for (g, t) in [
        (got.a, truth.a),
        (got.b, truth.b),
        (got.tx, truth.tx),
        (got.ty, truth.ty),
    ] {
        assert!((g - t).abs() < 1e-3, "{got:?} vs {truth:?}");
    }
    let (x, y) = got.invert(got.apply(5.0, 9.0).0, got.apply(5.0, 9.0).1);
    assert!((x - 5.0).abs() < 1e-3 && (y - 9.0).abs() < 1e-3);
}

#[test]
fn alignment_maps_landmarks_onto_the_template() {
    // Landmarks at twice the template size, shifted: the crop is the image halved.
    let lm: Vec<f32> = TEMPLATE
        .iter()
        .flat_map(|p| [p[0] * 2.0 + 40.0, p[1] * 2.0 + 10.0])
        .collect();
    let mut img = RgbImage::from_pixel(400, 300, Rgb([10, 10, 10]));
    let (lx, ly) = (lm[0] as u32, lm[1] as u32);
    for y in ly - 3..=ly + 3 {
        for x in lx - 3..=lx + 3 {
            img.put_pixel(x, y, Rgb([250, 0, 0]));
        }
    }
    let crop = align::crop(&img, &lm.try_into().unwrap());
    assert_eq!(crop.dimensions(), (112, 112));
    let at = crop.get_pixel(TEMPLATE[0][0].round() as u32, TEMPLATE[0][1].round() as u32);
    assert!(
        at.0[0] > 200 && at.0[1] < 40,
        "left eye marker lands on the template: {at:?}"
    );
    assert_eq!(crop.get_pixel(100, 100).0, [10, 10, 10]);
}

#[test]
fn embeddings_are_unit_length_and_cosine_is_a_dot() {
    let v = sface::normalize(vec![3.0, 4.0]);
    assert_eq!(v, vec![0.6, 0.8]);
    assert!((sface::cosine(&v, &v) - 1.0).abs() < 1e-6);
    assert_eq!(sface::normalize(vec![0.0, 0.0]), vec![0.0, 0.0]);
}

/// The engine, or `None` with a message when `models/` is absent.
fn engine() -> Option<Engine> {
    let Some(dir) = models::find() else {
        eprintln!("SKIPPED: face models missing; run {}", models::FETCH);
        return None;
    };
    Some(Engine::load(&dir).expect("models load"))
}

#[test]
fn models_load_and_find_nothing_in_a_blank_image() {
    let Some(e) = engine() else { return };
    let blank = RgbImage::from_pixel(800, 533, Rgb([128, 128, 128]));
    assert!(e.analyse(&blank).unwrap().is_empty());
    // A size whose padding differs, to cover another compiled plan.
    let tall = RgbImage::from_pixel(300, 500, Rgb([20, 30, 40]));
    assert!(e.detector.detect(&tall).unwrap().is_empty());
}

#[test]
fn sface_gives_stable_unit_embeddings() {
    let Some(e) = engine() else { return };
    let face = RgbImage::from_fn(112, 112, |x, y| Rgb([(x * 2) as u8, (y * 2) as u8, 90]));
    let a = e.recognizer.embed(&face).unwrap();
    let b = e.recognizer.embed(&face).unwrap();
    assert_eq!(a.len(), sface::DIM);
    assert!((sface::cosine(&a, &a) - 1.0).abs() < 1e-4);
    assert_eq!(a, b);
    assert!(e.recognizer.embed(&RgbImage::new(64, 64)).is_err());
}

#[test]
fn sample_photos_from_env_have_faces() {
    // Opt-in: NR_FACES_SAMPLES names a folder of photos that each show a face.
    let Some(dir) = std::env::var_os("NR_FACES_SAMPLES") else {
        eprintln!("SKIPPED: NR_FACES_SAMPLES not set");
        return;
    };
    let Some(e) = engine() else { return };
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let img = image::open(entry.path()).unwrap().to_rgb8();
        let faces = e.analyse(&img).unwrap();
        assert!(!faces.is_empty(), "no face in {}", entry.path().display());
    }
}
