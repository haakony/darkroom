//! The image tiers for real photos: thumbnails in the shard store, previews and
//! full-size renditions in the size-capped cache, each made on first request.

use crate::cache::TierCache;
use crate::decode::{self, average_color, encode_jpeg};
use crate::events::{Event, EventSink};
use crate::looks::{self, Look};
use crate::store::ThumbStore;
use crate::{Format, THUMB_EDGE};
use anyhow::{Result, anyhow};
use image::RgbImage;
use nr_catalog::Catalog;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// Everything needed to render one photo.
#[derive(Clone, Debug)]
pub struct Source {
    pub id: u32,
    pub path: PathBuf,
    pub format: Option<Format>,
    pub orientation: u16,
    pub ver: u32,
    pub synthetic: bool,
    pub color: u32,
    pub aspect: f64,
}

pub struct Images {
    ro: Mutex<Connection>,
    pub thumbs: ThumbStore,
    pub cache: TierCache,
    looks: Sender<Look>,
    events: EventSink,
}

const THUMB_QUALITY: u8 = 80;

impl Images {
    pub fn open(
        cat_dir: &Path,
        cat: Arc<Mutex<Catalog>>,
        events: EventSink,
        cache_cap: u64,
    ) -> Result<Images> {
        let db = cat_dir.join("catalog.db");
        let ro = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        ro.busy_timeout(std::time::Duration::from_secs(10))?;
        Ok(Images {
            ro: Mutex::new(ro),
            thumbs: ThumbStore::open(&cat_dir.join("thumbs"))?,
            cache: TierCache::open(&cat_dir.join("cache"), cache_cap)?,
            looks: looks::spawn(&db, cat, events.clone())?,
            events,
        })
    }

    pub fn source(&self, id: u32) -> Result<Option<Source>> {
        let conn = self.ro.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare_cached(
            "SELECT r.path, f.rel_path, p.file_name, p.format, p.orientation, p.thumb_ver,
                    p.synthetic, p.avg_color, p.aspect
             FROM photos p JOIN folders f ON f.id = p.folder_id JOIN roots r ON r.id = f.root_id
             WHERE p.id = ?1",
        )?;
        Ok(stmt
            .query_row([id], |r| {
                let name: String = r.get(2)?;
                let format: String = r.get(3)?;
                Ok(Source {
                    id,
                    path: Path::new(&r.get::<_, String>(0)?)
                        .join(r.get::<_, String>(1)?)
                        .join(&name),
                    format: Format::from_db(&format, &name),
                    orientation: r.get(4)?,
                    ver: r.get(5)?,
                    synthetic: r.get::<_, i64>(6)? != 0,
                    color: r.get(7)?,
                    aspect: r.get(8)?,
                })
            })
            .optional()?)
    }

    /// True when the store holds a thumbnail, or a recorded failure, for this version.
    pub fn has_thumb(&self, src: &Source) -> Result<bool> {
        Ok(self.thumbs.get(src.id)?.is_some_and(|(v, _)| v == src.ver))
    }

    /// The thumbnail JPEG, made now if missing; `None` when the file cannot be decoded.
    pub fn thumb(&self, src: &Source) -> Result<Option<Vec<u8>>> {
        if let Some((ver, data)) = self.thumbs.get(src.id)?
            && ver == src.ver
        {
            return Ok(data);
        }
        match self.render(src, THUMB_EDGE) {
            Ok(img) => self.save_thumb(src, &img).map(Some),
            Err(e) => {
                tracing::warn!("cannot decode {}: {e:#}", src.path.display());
                self.thumbs.put(src.id, src.ver, None)?;
                Ok(None)
            }
        }
    }

    /// A preview or full-size JPEG with the given long edge, from the cache or made now.
    pub fn tier(&self, src: &Source, edge: u32, quality: u8) -> Result<Option<Vec<u8>>> {
        if let Some(data) = self.cache.get(edge, src.id, src.ver) {
            return Ok(Some(data));
        }
        let img = match self.render(src, edge) {
            Ok(img) => img,
            Err(e) => {
                tracing::warn!("cannot decode {}: {e:#}", src.path.display());
                return Ok(None);
            }
        };
        let jpeg = encode_jpeg(&img, quality)?;
        self.cache.put(edge, src.id, src.ver, &jpeg)?;
        if !self.has_thumb(src)? {
            let (w, h) = decode::fit(img.width(), img.height(), THUMB_EDGE);
            let small = image::imageops::thumbnail(&img, w, h);
            self.save_thumb(src, &small)?;
        }
        Ok(Some(jpeg))
    }

    fn render(&self, src: &Source, edge: u32) -> Result<RgbImage> {
        let format = src.format.ok_or_else(|| anyhow!("unknown format"))?;
        let (path, o) = (src.path.clone(), src.orientation);
        std::panic::catch_unwind(move || decode::load(&path, format, o, edge))
            .map_err(|_| anyhow!("decoder panicked"))?
    }

    fn save_thumb(&self, src: &Source, img: &RgbImage) -> Result<Vec<u8>> {
        let jpeg = encode_jpeg(img, THUMB_QUALITY)?;
        self.thumbs.put(src.id, src.ver, Some(&jpeg))?;
        let seen = img.width() as f64 / img.height().max(1) as f64;
        let reshaped = (seen - src.aspect).abs() > src.aspect * 0.01;
        let _ = self.looks.send(Look {
            id: src.id,
            color: average_color(img),
            aspect: if reshaped { seen } else { src.aspect } as f32,
            reshaped,
        });
        (self.events)(Event::Thumb {
            id: src.id,
            ver: src.ver,
        });
        Ok(jpeg)
    }
}
