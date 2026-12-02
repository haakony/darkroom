use crate::doc::{Crop, EditDoc};
use crate::linear::{from_rgb8, orient, srgb_to_linear};
use crate::output::to_rgb8;
use crate::render::{Params, finish, render};
use crate::tone::{Base, ToneLut, wb_matrix};
use crate::{Rgbf, color, curve, resample};
use image::{Rgb, RgbImage};

fn pattern(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        Rgb([
            (x * 255 / (w - 1).max(1)) as u8,
            (y * 255 / (h - 1).max(1)) as u8,
            ((x * 7 + y * 13) % 256) as u8,
        ])
    })
}

fn params(doc: &EditDoc) -> Params<'_> {
    Params {
        doc,
        lut: None,
        base: Base::default(),
        edge: None,
    }
}

fn flat(w: u32, h: u32, v: [f32; 3]) -> Rgbf {
    Rgbf {
        w,
        h,
        px: vec![v; (w * h) as usize],
    }
}

#[test]
fn identity_doc_leaves_pixels_unchanged() {
    let img = pattern(64, 48);
    let doc = EditDoc::default();
    let out = to_rgb8(&render(&from_rgb8(&img), (64, 48), &params(&doc)));
    assert_eq!(out, img);
    assert!(doc.is_identity());
}

#[test]
fn exposure_plus_one_doubles_linear_values() {
    let src = Rgbf {
        w: 40,
        h: 1,
        px: (0..40).map(|i| [i as f32 / 100.0; 3]).collect(),
    };
    let doc = EditDoc {
        exposure: 1.0,
        ..EditDoc::default()
    };
    let out = finish(src.clone(), 1.0, &params(&doc));
    for (a, b) in src.px.iter().zip(&out.px) {
        let lin = srgb_to_linear(b[0]);
        assert!((lin - 2.0 * a[0]).abs() < 1e-3, "{} -> {lin}", a[0]);
    }
}

#[test]
fn white_balance_moves_the_right_way_and_keeps_grey_luminance() {
    let grey = [0.18f32; 3];
    let y = |p: [f32; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    let warm = crate::tone::apply(&wb_matrix(50.0, 0.0, 0.0), grey);
    assert!(warm[0] > warm[1] && warm[1] > warm[2], "{warm:?}");
    let cool = crate::tone::apply(&wb_matrix(-50.0, 0.0, 0.0), grey);
    assert!(cool[2] > cool[1] && cool[1] > cool[0], "{cool:?}");
    let magenta = crate::tone::apply(&wb_matrix(0.0, 50.0, 0.0), grey);
    assert!(
        magenta[1] < magenta[0] && magenta[1] < magenta[2],
        "{magenta:?}"
    );
    for p in [warm, cool, magenta] {
        assert!((y(p) - 0.18).abs() < 1e-4);
    }
    let id = wb_matrix(0.0, 0.0, 0.0);
    for (i, row) in id.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            assert!((v - if i == j { 1.0 } else { 0.0 }).abs() < 1e-4, "{id:?}");
        }
    }
}

#[test]
fn tone_tables_stay_monotone_at_extremes() {
    for v in [-100.0, -50.0, 50.0, 100.0] {
        let doc = EditDoc {
            contrast: v,
            highlights: -v,
            shadows: v,
            whites: v,
            blacks: -v,
            curve: vec![[0.0, 0.1], [0.3, 0.2], [0.7, 0.9], [1.0, 0.95]],
            ..EditDoc::default()
        };
        let t = ToneLut::new(&doc, Base::RAW);
        assert!(t.table().windows(2).all(|w| w[1] >= w[0]), "slider {v}");
    }
    let s = curve::Spline::new(&[[0.0, 0.0], [0.2, 0.5], [0.25, 0.52], [1.0, 1.0]]);
    let ys: Vec<f32> = (0..=1000).map(|i| s.eval(i as f32 / 1000.0)).collect();
    assert!(ys.windows(2).all(|w| w[1] >= w[0] - 1e-6));
    assert!((s.eval(0.2) - 0.5).abs() < 1e-6);
}

#[test]
fn highlights_recover_values_above_white() {
    let doc = EditDoc {
        highlights: -100.0,
        ..EditDoc::default()
    };
    let out = finish(flat(1, 1, [2.0; 3]), 1.0, &params(&doc));
    assert!(out.px[0][0] < 0.995, "{:?}", out.px[0]);
}

#[test]
fn crop_takes_the_right_half() {
    let img = pattern(200, 100);
    let doc = EditDoc {
        crop: Some(Crop {
            x: 0.5,
            y: 0.0,
            w: 0.5,
            h: 1.0,
            angle: 0.0,
        }),
        ..EditDoc::default()
    };
    let out = to_rgb8(&render(&from_rgb8(&img), (200, 100), &params(&doc)));
    assert_eq!(out.dimensions(), (100, 100));
    for (x, y, p) in out.enumerate_pixels() {
        assert_eq!(*p, *img.get_pixel(x + 100, y));
    }
}

#[test]
fn straighten_turns_clockwise_about_the_crop_centre() {
    let mut src = flat(201, 201, [0.0; 3]);
    for y in 98..103 {
        for x in 148..153 {
            src.px[y * 201 + x] = [1.0; 3];
        }
    }
    let doc = EditDoc {
        crop: Some(Crop {
            angle: 30.0,
            ..Crop::default()
        }),
        ..EditDoc::default()
    };
    let out = render(&src, (201, 201), &params(&doc));
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for y in 0..out.h {
        for x in 0..out.w {
            let v = out.at(x, y)[0];
            if v > 0.3 {
                (sx, sy, n) = (sx + v * (x as f32 + 0.5), sy + v * (y as f32 + 0.5), n + v);
            }
        }
    }
    let at = (sx / n, sy / n);
    let (ex, ey) = (100.5 + 50.0 * 0.866, 100.5 + 50.0 * 0.5);
    assert!((at.0 - ex).abs() < 0.5 && (at.1 - ey).abs() < 0.5, "{at:?}");
}

#[test]
fn edge_fits_the_long_side() {
    let img = pattern(300, 200);
    let doc = EditDoc::default();
    let p = Params {
        edge: Some(150),
        ..params(&doc)
    };
    let out = render(&from_rgb8(&img), (300, 200), &p);
    assert_eq!((out.w, out.h), (150, 100));
}

#[test]
fn orientation_matches_the_image_crate() {
    let img = pattern(5, 3);
    for o in 1..=8u16 {
        let mut want = image::DynamicImage::ImageRgb8(img.clone());
        want.apply_orientation(image::metadata::Orientation::from_exif(o as u8).unwrap());
        let got = to_rgb8(&crate::render::finish(
            orient(from_rgb8(&img), o),
            1.0,
            &params(&EditDoc::default()),
        ));
        assert_eq!(got, want.into_rgb8(), "orientation {o}");
    }
}

#[test]
fn hsl_bands_are_smooth_and_leave_grey_alone() {
    for h in 0..360 {
        let w = color::band_weights(h as f32);
        assert!((w[0].1 + w[1].1 - 1.0).abs() < 1e-5);
    }
    assert_eq!(color::band_weights(30.0)[0], (1, 1.0));
    let mut doc = EditDoc::default();
    doc.hsl.sat[0] = -100.0;
    let ops = color::ColorOps::new(&doc).unwrap();
    let red = ops.apply([0.8, 0.1, 0.1]);
    assert!((red[0] - red[1]).abs() < 1e-4 && (red[1] - red[2]).abs() < 1e-4);
    assert_eq!(ops.apply([0.4; 3]), [0.4; 3]);
    let blue = ops.apply([0.1, 0.1, 0.8]);
    assert!((blue[2] - 0.8).abs() < 1e-4);
}

#[test]
fn sharpen_adds_edge_contrast_and_nr_smooths_noise() {
    let mut edge = Rgbf {
        w: 20,
        h: 20,
        px: (0..400)
            .map(|i| if i % 20 < 10 { [0.3; 3] } else { [0.7; 3] })
            .collect(),
    };
    crate::detail::sharpen(&mut edge, 100.0, 1.0);
    assert!(edge.at(9, 5)[0] < 0.3 && edge.at(10, 5)[0] > 0.7);
    let mut noisy = Rgbf {
        w: 64,
        h: 64,
        px: (0..4096u32)
            .map(|i| {
                let n = (i.wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0 - 0.5;
                [0.5 + n * 0.05, 0.5 - n * 0.04, 0.5 + n * 0.03]
            })
            .collect(),
    };
    let var = |img: &Rgbf| {
        let m: f32 = img.px.iter().map(|p| p[1]).sum::<f32>() / img.px.len() as f32;
        img.px.iter().map(|p| (p[1] - m).powi(2)).sum::<f32>() / img.px.len() as f32
    };
    let before = var(&noisy);
    crate::detail::denoise(&mut noisy, 100.0, 100.0, 1.0);
    assert!(var(&noisy) < before * 0.5, "{} -> {}", before, var(&noisy));
}

#[test]
fn resample_to_the_same_size_is_exact_and_shrinking_averages() {
    let src = from_rgb8(&pattern(33, 17));
    let same = resample::resize(&src, 33, 17);
    for (a, b) in src.px.iter().zip(&same.px) {
        assert!((a[0] - b[0]).abs() < 1e-5);
    }
    let checker = Rgbf {
        w: 64,
        h: 64,
        px: (0..4096)
            .map(|i| [((i % 64 + i / 64) % 2) as f32; 3])
            .collect(),
    };
    let small = resample::resize(&checker, 8, 8);
    assert!(small.px.iter().all(|p| (p[0] - 0.5).abs() < 0.02));
}
