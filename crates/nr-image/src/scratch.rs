//! Recycled large buffers. A fresh multi-megabyte allocation is mapped lazily, and the
//! first touch of each page faults under a process-wide lock, serialising parallel passes.

use std::sync::Mutex;

const KEEP: usize = 24;

pub struct Pool<T>(Mutex<Vec<Vec<T>>>);

impl<T: Copy + Default> Pool<T> {
    pub const fn new() -> Pool<T> {
        Pool(Mutex::new(Vec::new()))
    }

    /// A buffer of exactly `len` elements whose contents are unspecified (callers
    /// overwrite every element).
    pub fn take(&self, len: usize) -> Vec<T> {
        let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let best = list
            .iter()
            .enumerate()
            .filter(|(_, v)| v.capacity() >= len)
            .min_by_key(|(_, v)| v.capacity())
            .map(|(i, _)| i);
        let mut v = match best {
            Some(i) => list.swap_remove(i),
            None => Vec::with_capacity(len),
        };
        drop(list);
        v.truncate(len);
        v.resize(len, T::default());
        v
    }

    pub fn give(&self, v: Vec<T>) {
        if v.capacity() < 1 << 16 {
            return;
        }
        let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if list.len() >= KEEP {
            list.sort_by_key(|v| v.capacity());
            list.remove(0);
        }
        list.push(v);
    }
}

impl<T: Copy + Default> Default for Pool<T> {
    fn default() -> Self {
        Pool::new()
    }
}

pub static PLANES: Pool<f32> = Pool::new();
pub static PIXELS: Pool<[f32; 3]> = Pool::new();
pub static BYTES: Pool<u8> = Pool::new();
