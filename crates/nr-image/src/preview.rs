//! Finds the previews embedded in camera RAW files without decoding the RAW: JPEG, and the
//! JPEG XL previews of DNG 1.7 files such as Lightroom's HDR and panorama merges.

use crate::RawKind;
use anyhow::{Context, Result};
use image::RgbImage;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// How an embedded preview is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Jpeg,
    JpegXl,
}

/// An embedded baseline or progressive JPEG, or 8-bit RGB JPEG XL, and its pixel size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Embedded {
    pub offset: u64,
    pub len: u64,
    pub width: u32,
    pub height: u32,
    pub codec: Codec,
}

impl Embedded {
    pub fn long_edge(&self) -> u32 {
        self.width.max(self.height)
    }
}

/// The largest decodable preview embedded in a RAW file, with its bytes.
pub fn largest(path: &Path, kind: RawKind) -> Result<Option<(Embedded, Vec<u8>)>> {
    let mut f = File::open(path)?;
    let file_len = f.metadata()?.len();
    let mut found = match kind {
        RawKind::Tiff => tiff_candidates(&mut f, file_len).unwrap_or_default(),
        RawKind::Raf => raf_candidate(&mut f, file_len).into_iter().collect(),
        RawKind::Cr3 => vec![],
    };
    let mut all = Vec::new();
    if found.iter().all(|e| e.long_edge() < 1024) {
        f.seek(SeekFrom::Start(0))?;
        f.read_to_end(&mut all)?;
        found.extend(scan_for_jpegs(&all));
    }
    found.sort_by_key(|e| std::cmp::Reverse(e.width as u64 * e.height as u64));
    let Some(&e) = found.first() else {
        return Ok(None);
    };
    if all.is_empty() {
        return Ok(Some((e, read_at(&mut f, e.offset, e.len)?)));
    }
    let end = (e.offset + e.len).min(all.len() as u64) as usize;
    all.truncate(end);
    all.drain(..e.offset as usize);
    Ok(Some((e, all)))
}

/// Decodes a preview `largest` returned.
pub fn decode(e: &Embedded, bytes: &[u8]) -> Result<RgbImage> {
    match e.codec {
        Codec::Jpeg => {
            Ok(image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)?.into_rgb8())
        }
        Codec::JpegXl => decode_jxl(bytes),
    }
}

fn decode_jxl(bytes: &[u8]) -> Result<RgbImage> {
    use jxl_oxide::{EnumColourEncoding, JxlImage, RenderingIntent};
    let mut img = JxlImage::builder()
        .read(bytes)
        .map_err(|e| anyhow::anyhow!("JPEG XL: {e}"))?;
    img.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    let fb = img
        .render_frame(0)
        .map_err(|e| anyhow::anyhow!("JPEG XL: {e}"))?
        .image_all_channels();
    anyhow::ensure!(
        fb.channels() >= 3,
        "JPEG XL preview has {} channels",
        fb.channels()
    );
    let n = fb.channels();
    let px = fb.buf().chunks_exact(n).flat_map(|p| {
        p[..3]
            .iter()
            .map(|&v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
    });
    RgbImage::from_raw(fb.width() as u32, fb.height() as u32, px.collect())
        .context("JPEG XL preview size mismatch")
}

fn read_at(f: &mut File, offset: u64, len: u64) -> Result<Vec<u8>> {
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = Vec::with_capacity(len as usize);
    f.take(len).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Width and height from a JPEG's frame header; `None` for lossless or other
/// frames a normal decoder cannot read, such as the RAW data in CR2 and DNG.
pub fn jpeg_size(buf: &[u8]) -> Option<(u32, u32)> {
    if !buf.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2;
    loop {
        if *buf.get(i)? != 0xFF {
            return None;
        }
        while *buf.get(i)? == 0xFF {
            i += 1;
        }
        let m = *buf.get(i)?;
        i += 1;
        if (0xD0..=0xD7).contains(&m) || m == 0x01 {
            continue;
        }
        let len = u16::from_be_bytes([*buf.get(i)?, *buf.get(i + 1)?]) as usize;
        match m {
            0xC0..=0xC2 => {
                // 8-bit samples, 1 or 3 components and a length that fits them: chance
                // FF D8 FF runs inside RAW data (CR3) fail this.
                let (bits, n) = (*buf.get(i + 2)?, *buf.get(i + 7)? as usize);
                if bits != 8 || !matches!(n, 1 | 3) || len != 8 + 3 * n {
                    return None;
                }
                let h = u16::from_be_bytes([*buf.get(i + 3)?, *buf.get(i + 4)?]) as u32;
                let w = u16::from_be_bytes([*buf.get(i + 5)?, *buf.get(i + 6)?]) as u32;
                return (w >= 16 && h >= 16).then_some((w, h));
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xDA | 0xD9 => return None,
            _ => i += len,
        }
    }
}

/// Every plausible JPEG start in `all`, for containers we do not parse (CR3, ORF makernotes).
pub fn scan_for_jpegs(all: &[u8]) -> Vec<Embedded> {
    let mut out = Vec::new();
    for pos in memchr::memmem::find_iter(all, &[0xFF, 0xD8, 0xFF]) {
        let window = &all[pos..all.len().min(pos + (1 << 20))];
        if let Some((width, height)) = jpeg_size(window) {
            out.push(Embedded {
                offset: pos as u64,
                len: (all.len() - pos) as u64,
                width,
                height,
                codec: Codec::Jpeg,
            });
        }
    }
    out
}

fn raf_candidate(f: &mut File, file_len: u64) -> Option<Embedded> {
    let head = read_at(f, 0, 100).ok()?;
    if !head.starts_with(b"FUJIFILMCCD-RAW") {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes(head[i..i + 4].try_into().unwrap()) as u64;
    let (offset, len) = (be(84), be(88));
    probe(f, offset, len, file_len)
}

fn probe(f: &mut File, offset: u64, len: u64, file_len: u64) -> Option<Embedded> {
    if len < 64 || offset.checked_add(len)? > file_len {
        return None;
    }
    let head = read_at(f, offset, len.min(1 << 18)).ok()?;
    let (width, height) = jpeg_size(&head)?;
    Some(Embedded {
        offset,
        len,
        width,
        height,
        codec: Codec::Jpeg,
    })
}

/// Previews referenced from any IFD of a TIFF-structured RAW, its SubIFDs included.
fn tiff_candidates(f: &mut File, file_len: u64) -> Result<Vec<Embedded>> {
    let head = read_at(f, 0, 8)?;
    let le = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Ok(vec![]),
    };
    let t = Tiff { le };
    let mut queue = vec![t.u32(&head[4..8]) as u64];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    while let Some(ifd) = queue.pop() {
        if ifd < 8 || ifd >= file_len || !seen.insert(ifd) || seen.len() > 64 {
            continue;
        }
        let n = t.u16(&read_at(f, ifd, 2)?) as u64;
        if n == 0 || n > 4000 {
            continue;
        }
        let raw = read_at(f, ifd + 2, n * 12 + 4)?;
        let (mut jif, mut jlen, mut strip, mut strip_len, mut comp) = (0, 0, 0, 0, 0);
        let (mut sub, mut w, mut h, mut bps, mut photo) = (u64::MAX, 0, 0, 0, 0);
        for e in raw.as_chunks::<12>().0 {
            let (tag, typ, count) = (t.u16(&e[0..2]), t.u16(&e[2..4]), t.u32(&e[4..8]));
            let first = t.value(e, typ);
            match tag {
                0x00FE => sub = first,
                0x0100 => w = first,
                0x0101 => h = first,
                // Three SHORTs (RGB) do not fit in the entry, which then holds their offset.
                0x0102 if typ == 3 && count > 2 => {
                    let at = t.u32(&e[8..12]) as u64;
                    bps = t.u16(&read_at(f, at, 2)?) as u64;
                }
                0x0102 => bps = first,
                0x0103 => comp = first,
                0x0106 => photo = first,
                0x0111 => strip = first,
                0x0117 => strip_len = if count == 1 { first } else { 0 },
                0x0201 => jif = first,
                0x0202 => jlen = first,
                0x002E if typ == 7 => jif_push(&mut out, f, first, count as u64, file_len),
                0x014A => {
                    if count == 1 {
                        queue.push(first);
                    } else if count <= 32 {
                        let arr = read_at(f, first, count as u64 * 4)?;
                        queue.extend(arr.as_chunks::<4>().0.iter().map(|c| t.u32(c) as u64));
                    }
                }
                _ => {}
            }
        }
        jif_push(&mut out, f, jif, jlen, file_len);
        if comp == 6 || comp == 7 {
            jif_push(&mut out, f, strip, strip_len, file_len);
        }
        // A reduced-size 8-bit RGB image in one JPEG XL strip (DNG 1.7 previews).
        if comp == 52546 && sub == 1 && bps == 8 && photo == 2 && strip > 0 && strip_len > 0 {
            out.extend(jxl_probe(f, strip, strip_len, file_len, w, h));
        }
        queue.push(t.u32(&raw[raw.len() - 4..]) as u64);
    }
    Ok(out)
}

fn jxl_probe(
    f: &mut File,
    offset: u64,
    len: u64,
    file_len: u64,
    w: u64,
    h: u64,
) -> Option<Embedded> {
    if offset.checked_add(len)? > file_len
        || !(16..=16384).contains(&w)
        || !(16..=16384).contains(&h)
    {
        return None;
    }
    let head = read_at(f, offset, 12).ok()?;
    // A bare codestream, or the ISO container's signature box.
    let jxl = head.starts_with(&[0xFF, 0x0A])
        || head.starts_with(&[0, 0, 0, 0x0C, b'J', b'X', b'L', b' ']);
    jxl.then_some(Embedded {
        offset,
        len,
        width: w as u32,
        height: h as u32,
        codec: Codec::JpegXl,
    })
}

fn jif_push(out: &mut Vec<Embedded>, f: &mut File, offset: u64, len: u64, file_len: u64) {
    if offset > 0 {
        out.extend(probe(f, offset, len, file_len));
    }
}

struct Tiff {
    le: bool,
}

impl Tiff {
    fn u16(&self, b: &[u8]) -> u16 {
        let b = [b[0], b[1]];
        if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    }
    fn u32(&self, b: &[u8]) -> u32 {
        let b = [b[0], b[1], b[2], b[3]];
        if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    }
    /// The first value of an entry: inline SHORT, or the LONG value or offset.
    fn value(&self, e: &[u8], typ: u16) -> u64 {
        match typ {
            3 => self.u16(&e[8..10]) as u64,
            _ => self.u32(&e[8..12]) as u64,
        }
    }
}
