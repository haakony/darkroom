//! Runs the engine over image files: `scan <out dir> <images...>`. Prints faces and
//! timing per photo, saves aligned crops and box overlays, then pairwise similarities.

use image::{Rgb, RgbImage};
use nr_faces::{Engine, align, models, sface};
use std::path::Path;
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = Path::new(&args[0]);
    std::fs::create_dir_all(out)?;
    let dir = models::find().expect("models missing: run tools/fetch-models.sh");
    let t = Instant::now();
    let mut engine = Engine::load(&dir)?;
    if let Some(th) = std::env::var("TH").ok().and_then(|v| v.parse::<f32>().ok()) {
        engine.detector.threshold = th;
    }
    println!("models loaded in {:?}", t.elapsed());
    let mut all: Vec<(String, Vec<f32>)> = Vec::new();
    let (mut n_faces, mut total) = (0, std::time::Duration::ZERO);
    for (pi, p) in args[1..].iter().enumerate() {
        let img = image::open(p)?.to_rgb8();
        let (w, h) = img.dimensions();
        let k = 2048.0 / w.max(h) as f32;
        let img = if k < 1.0 {
            image::imageops::thumbnail(&img, (w as f32 * k) as u32, (h as f32 * k) as u32)
        } else {
            img
        };
        let t = Instant::now();
        let faces = engine.analyse(&img)?;
        let el = t.elapsed();
        total += el;
        n_faces += faces.len();
        let name = Path::new(p)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        println!("{name}: {} faces in {el:?}", faces.len());
        let mut boxed = img.clone();
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        for (fi, f) in faces.iter().enumerate() {
            println!(
                "  face {fi}: score {:.3} box {:.3},{:.3} {:.3}x{:.3}",
                f.score, f.x, f.y, f.w, f.h
            );
            let mut lm = f.landmarks;
            for (i, v) in lm.iter_mut().enumerate() {
                *v *= if i % 2 == 0 { iw } else { ih };
            }
            let crop = align::crop(&img, &lm);
            crop.save(out.join(format!("p{pi:02}_f{fi}.jpg")))?;
            draw_box(&mut boxed, f.x * iw, f.y * ih, f.w * iw, f.h * ih);
            all.push((format!("p{pi:02}_f{fi}"), f.embedding.clone()));
        }
        if !faces.is_empty() {
            let small = image::imageops::thumbnail(&boxed, boxed.width() / 3, boxed.height() / 3);
            small.save(out.join(format!("p{pi:02}_boxes.jpg")))?;
        }
    }
    println!(
        "{} photos, {n_faces} faces, mean {:?} per photo",
        args.len() - 1,
        total / (args.len() - 1).max(1) as u32
    );
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            let s = sface::cosine(&all[i].1, &all[j].1);
            if s >= 0.3 {
                println!("sim {} {} {s:.3}", all[i].0, all[j].0);
            }
        }
    }
    Ok(())
}

fn draw_box(img: &mut RgbImage, x: f32, y: f32, w: f32, h: f32) {
    let (x0, y0) = (x.max(0.0) as u32, y.max(0.0) as u32);
    let x1 = ((x + w) as u32).min(img.width() - 1);
    let y1 = ((y + h) as u32).min(img.height() - 1);
    for t in 0..4 {
        for xx in x0..=x1 {
            img.put_pixel(xx, (y0 + t).min(y1), Rgb([255, 0, 0]));
            img.put_pixel(xx, y1.saturating_sub(t).max(y0), Rgb([255, 0, 0]));
        }
        for yy in y0..=y1 {
            img.put_pixel((x0 + t).min(x1), yy, Rgb([255, 0, 0]));
            img.put_pixel(x1.saturating_sub(t).max(x0), yy, Rgb([255, 0, 0]));
        }
    }
}
