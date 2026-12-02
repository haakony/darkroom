//! Size-capped file cache for the preview and full tiers. Least recently used
//! files go first; a hit refreshes the file's modification time.

use anyhow::Result;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

pub struct TierCache {
    dir: PathBuf,
    cap: u64,
    used: AtomicU64,
    evicting: Mutex<()>,
}

impl TierCache {
    pub fn open(dir: &Path, cap: u64) -> Result<TierCache> {
        std::fs::create_dir_all(dir)?;
        let used = files(dir).iter().map(|f| f.2).sum();
        Ok(TierCache {
            dir: dir.to_owned(),
            cap,
            used: AtomicU64::new(used),
            evicting: Mutex::new(()),
        })
    }

    pub fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }

    fn path(&self, edge: u32, id: u32, ver: u32) -> PathBuf {
        self.dir
            .join(edge.to_string())
            .join(format!("{:02x}", id % 256))
            .join(format!("{id}_{ver}.jpg"))
    }

    pub fn get(&self, edge: u32, id: u32, ver: u32) -> Option<Vec<u8>> {
        let p = self.path(edge, id, ver);
        let data = std::fs::read(&p).ok()?;
        if let Ok(f) = std::fs::File::options().append(true).open(&p) {
            let _ = f.set_modified(SystemTime::now());
        }
        Some(data)
    }

    pub fn put(&self, edge: u32, id: u32, ver: u32, data: &[u8]) -> Result<()> {
        let p = self.path(edge, id, ver);
        std::fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, &p)?;
        if self.used.fetch_add(data.len() as u64, Ordering::Relaxed) + data.len() as u64 > self.cap
        {
            self.evict();
        }
        Ok(())
    }

    /// Deletes the oldest files until the cache is at 80% of its cap.
    fn evict(&self) {
        let Ok(_guard) = self.evicting.try_lock() else {
            return;
        };
        let mut all = files(&self.dir);
        all.sort_by_key(|f| f.1);
        let mut used: u64 = all.iter().map(|f| f.2).sum();
        for (path, _, size) in all {
            if used <= self.cap / 5 * 4 {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                used -= size;
            }
        }
        self.used.store(used, Ordering::Relaxed);
    }
}

fn files(dir: &Path) -> Vec<(PathBuf, SystemTime, u64)> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((e.into_path(), m.modified().ok()?, m.len()))
        })
        .collect()
}
