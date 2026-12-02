//! Renders a photo with an edit document and prints timings; for checking real files.
//! `develop <in> <out.jpg> [doc-json] [--lut file|--look n] [--orient n] [--edge n] [--bench n]`

use nr_image::output::{encode_jpeg, to_rgb8};
use nr_image::render::{Params, finish, geometry};
use nr_image::{EditDoc, Format, cube, looks, proxy, raw, tone::Base};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (input, output) = (&args[0], &args[1]);
    let mut doc_json = "{}".to_string();
    let (mut lut, mut edge, mut bench, mut orient) = (None, 1600u32, 0usize, 1u16);
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--lut" => {
                let p = &args[i + 1];
                lut = Some(cube::parse_file(p, &std::fs::read(p)?)?);
                i += 1;
            }
            "--look" => {
                lut = looks::builtin(args[i + 1].parse()?);
                i += 1;
            }
            "--edge" => {
                edge = args[i + 1].parse()?;
                i += 1;
            }
            "--bench" => {
                bench = args[i + 1].parse()?;
                i += 1;
            }
            "--orient" => {
                orient = args[i + 1].parse()?;
                i += 1;
            }
            s => doc_json = s.to_string(),
        }
        i += 1;
    }
    let doc = EditDoc::parse_str(&doc_json)?;
    let path = std::path::Path::new(input);
    let format = Format::from_path(path).ok_or_else(|| anyhow::anyhow!("unknown format"))?;
    let t = Instant::now();
    let dec: &dyn raw::RawDecoder = match std::env::var("NR_RAW_DECODE").as_deref() {
        Ok("0") => &raw::PreviewOnly,
        _ => &raw::Rawler,
    };
    let px = proxy::load(path, format, orient, dec)?;
    println!(
        "proxy {}x{} (full {}x{}, {:?}) in {:.0} ms",
        px.img.w,
        px.img.h,
        px.full.0,
        px.full.1,
        px.origin,
        t.elapsed().as_secs_f64() * 1000.0
    );
    let p = Params {
        doc: &doc,
        lut: lut.as_ref(),
        base: Base::for_origin(px.origin),
        edge: Some(edge),
    };
    let mut times = Vec::new();
    let mut last = None;
    let (g, scale) = geometry(&px.img, px.full, &doc, Some(edge));
    for _ in 0..bench.max(1) {
        // As the server does: geometry fresh once per drag, then cached (copied here).
        let t0 = Instant::now();
        let fresh = geometry(&px.img, px.full, &doc, Some(edge));
        let t1 = Instant::now();
        drop(fresh);
        let t1b = Instant::now();
        let out = finish(g.pooled_clone(), scale, &p);
        let t2 = Instant::now();
        let rgb = to_rgb8(&out);
        let jpeg = encode_jpeg(&rgb, 88, false, None)?;
        let dims = rgb.dimensions();
        nr_image::output::recycle(Some(out), Some(rgb));
        let t3 = Instant::now();
        let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.0;
        times.push((ms(t0, t1), ms(t1b, t2), ms(t2, t3), ms(t1b, t3)));
        last = Some((jpeg, dims));
    }
    times.sort_by(|a, b| a.3.total_cmp(&b.3));
    let m = times[times.len() / 2];
    let (jpeg, (w, h)) = last.unwrap();
    println!(
        "render {w}x{h}: geometry {:.1} ms (cached in drags), develop {:.1} ms, quantise+jpeg {:.1} ms, per-drag total {:.1} ms (median of {})",
        m.0,
        m.1,
        m.2,
        m.3,
        times.len()
    );
    std::fs::write(output, jpeg)?;
    Ok(())
}
