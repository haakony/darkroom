use crate::cube::{parse_cube, parse_file, parse_hald};
use crate::doc::{EditDoc, LutRef, LutSpace};
use crate::linear::from_rgb8;
use crate::lut::Lut;
use crate::output::to_rgb8;
use crate::render::{Params, render};
use crate::tone::Base;
use image::{Rgb, RgbImage};
use std::fmt::Write;

fn cube_text(n: usize, f: impl Fn([f32; 3]) -> [f32; 3]) -> String {
    let mut s = format!("TITLE \"test\"\n# comment\nLUT_3D_SIZE {n}\n");
    let n1 = (n - 1) as f32;
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let o = f([r as f32 / n1, g as f32 / n1, b as f32 / n1]);
                writeln!(s, "{:.6} {:.6} {:.6}", o[0], o[1], o[2]).unwrap();
            }
        }
    }
    s
}

fn with_lut(img: &RgbImage, lut: &Lut, strength: f32) -> RgbImage {
    let doc = EditDoc {
        lut: Some(LutRef {
            id: 1,
            strength,
            space: LutSpace::Srgb,
        }),
        ..EditDoc::default()
    };
    let p = Params {
        doc: &doc,
        lut: Some(lut),
        base: Base::default(),
        edge: None,
    };
    to_rgb8(&render(&from_rgb8(img), img.dimensions(), &p))
}

fn photo() -> RgbImage {
    RgbImage::from_fn(32, 32, |x, y| {
        Rgb([(x * 8) as u8, (y * 8) as u8, ((x ^ y) * 8) as u8])
    })
}

#[test]
fn identity_cube_changes_nothing() {
    for n in [2, 17, 33] {
        let lut = parse_cube(&cube_text(n, |p| p)).unwrap();
        assert_eq!(lut.kind(), "3d");
        assert_eq!(lut.size(), n);
        assert_eq!(lut.title.as_deref(), Some("test"));
        let img = photo();
        assert_eq!(with_lut(&img, &lut, 1.0), img, "size {n}");
    }
}

#[test]
fn known_cubes_match_expected_output() {
    let swap = parse_cube(&cube_text(2, |[r, g, b]| [b, g, r])).unwrap();
    let out = swap.eval([0.2, 0.5, 0.9]);
    assert!(
        (out[0] - 0.9).abs() < 1e-5 && (out[2] - 0.2).abs() < 1e-5,
        "{out:?}"
    );
    let sq = parse_cube(&cube_text(3, |p| p.map(|v| v * v))).unwrap();
    let out = sq.eval([0.25, 0.5, 1.0]);
    assert!((out[0] - 0.125).abs() < 1e-5, "{out:?}");
    assert!((out[1] - 0.25).abs() < 1e-5 && (out[2] - 1.0).abs() < 1e-5);
    let mixer = |[r, g, b]: [f32; 3]| [0.5 * r + 0.3 * g, g * b, 1.0 - r];
    let m = parse_cube(&cube_text(5, mixer)).unwrap();
    let out = m.eval([0.5, 0.75, 0.25]);
    assert!(
        (out[0] - 0.475).abs() < 1e-5 && (out[2] - 0.5).abs() < 1e-5,
        "{out:?}"
    );
    assert!((out[1] - 0.1875).abs() < 0.01);
}

#[test]
fn strength_blends_and_inversion_inverts() {
    let inv = parse_cube(&cube_text(2, |p| p.map(|v| 1.0 - v))).unwrap();
    let img = RgbImage::from_pixel(4, 4, Rgb([200, 100, 0]));
    assert_eq!(
        *with_lut(&img, &inv, 1.0).get_pixel(0, 0),
        Rgb([55, 155, 255])
    );
    let half = *with_lut(&img, &inv, 0.5).get_pixel(0, 0);
    assert!(half.0.iter().all(|&v| (127..=128).contains(&v)), "{half:?}");
}

#[test]
fn one_d_cubes_and_domains() {
    let text = "LUT_1D_SIZE 3\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\n0 0 0\n0.5 0.25 1\n1 1 1\n";
    let lut = parse_cube(text).unwrap();
    assert_eq!((lut.kind(), lut.size()), ("1d", 3));
    let out = lut.eval([1.0, 1.0, 0.5]);
    assert!((out[0] - 0.5).abs() < 1e-6 && (out[1] - 0.25).abs() < 1e-6);
    assert!((out[2] - 0.5).abs() < 1e-6, "{out:?}");
    assert!(parse_cube("LUT_3D_SIZE 2\n0 0 0\n").is_err());
    assert!(parse_cube("0 0 0\n").is_err());
    assert!(parse_file("a.txt", b"").is_err());
}

#[test]
fn identity_hald_changes_nothing() {
    let level = 2u32;
    let n = level * level;
    let side = level * level * level;
    let hald = RgbImage::from_fn(side, side, |x, y| {
        let i = y * side + x;
        let (r, g, b) = (i % n, (i / n) % n, i / (n * n));
        let s = |v: u32| (v * 255 / (n - 1)) as u8;
        Rgb([s(r), s(g), s(b)])
    });
    let mut png = Vec::new();
    hald.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let lut = parse_hald(&png).unwrap();
    assert_eq!(lut.size(), 4);
    let img = photo();
    assert_eq!(with_lut(&img, &lut, 1.0), img);
    assert!(parse_file("x.png", &png).is_ok());
}

#[test]
fn builtin_looks_exist_and_mono_is_grey() {
    assert_eq!(crate::looks::LOOKS.len(), 6);
    for i in 0..6 {
        let l = crate::looks::builtin(i).unwrap();
        assert_eq!(l.size(), 33);
        assert!(l.title.is_some());
    }
    let mono = crate::looks::builtin(3).unwrap();
    let o = mono.eval([0.8, 0.2, 0.4]);
    assert!((o[0] - o[1]).abs() < 1e-5 && (o[1] - o[2]).abs() < 1e-5);
    assert!(crate::looks::builtin(6).is_none());
}
