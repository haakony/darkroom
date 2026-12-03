//! Lower-cased file names, cameras and folder paths, so `Filter.text` is a scan of
//! one flat byte buffer rather than a million string compares.

use memchr::memmem;
use std::collections::HashMap;

#[derive(Default)]
pub struct TextIndex {
    /// Lower-cased file names, each followed by a 0 byte.
    buf: Vec<u8>,
    /// Start of each row's name in `buf`.
    starts: Vec<u32>,
    /// Per row: index into `cameras`, 0 when the photo has no camera.
    camera: Vec<u32>,
    cameras: Vec<String>,
    camera_ids: HashMap<String, u32>,
    folders: HashMap<u32, String>,
}

impl TextIndex {
    pub fn with_capacity(rows: usize) -> TextIndex {
        TextIndex {
            buf: Vec::with_capacity(rows * 16),
            starts: Vec::with_capacity(rows),
            camera: Vec::with_capacity(rows),
            cameras: vec![String::new()],
            ..Default::default()
        }
    }

    pub fn push(&mut self, name: &str, camera: Option<&str>) {
        self.starts.push(self.buf.len() as u32);
        if name.is_ascii() {
            self.buf.extend(
                name.bytes()
                    .map(|b| b.to_ascii_lowercase())
                    .filter(|&b| b != 0),
            );
        } else {
            self.buf
                .extend(name.to_lowercase().bytes().filter(|&b| b != 0));
        }
        self.buf.push(0);
        let cam = match camera.map(str::trim).filter(|c| !c.is_empty()) {
            None => 0,
            Some(c) => match self.camera_ids.get(c) {
                Some(&i) => i,
                None => {
                    let i = self.cameras.len() as u32;
                    self.cameras.push(c.to_lowercase());
                    self.camera_ids.insert(c.to_owned(), i);
                    i
                }
            },
        };
        self.camera.push(cam);
    }

    /// The lower-cased name of `row`, without its terminator.
    pub fn name(&self, row: usize) -> &[u8] {
        let s = self.starts[row] as usize;
        let e = self
            .starts
            .get(row + 1)
            .map_or(self.buf.len(), |&e| e as usize);
        &self.buf[s..e - 1]
    }

    pub fn set_folder(&mut self, id: u32, path: &str) {
        self.folders.insert(id, path.to_lowercase());
    }

    /// One flag per row: true when the row's camera contains `needle`, ignoring case.
    pub fn camera_hits(&self, needle: &str) -> Vec<bool> {
        let needle = needle.to_lowercase();
        let ok: Vec<bool> = self
            .cameras
            .iter()
            .map(|c| !c.is_empty() && c.contains(&needle))
            .collect();
        let hit = |c: u32| ok.get(c as usize).copied().unwrap_or(false);
        self.camera.iter().map(|&c| hit(c)).collect()
    }

    /// One flag per row: true when `needle` occurs, ignoring case, in the row's file
    /// name, its folder path or its camera.
    pub fn matches(&self, needle: &str, folder_of: &[u32]) -> Vec<bool> {
        let needle: String = needle
            .to_lowercase()
            .chars()
            .filter(|&c| c != '\0')
            .collect();
        let rows = self.starts.len();
        if needle.is_empty() {
            return vec![true; rows];
        }
        let mut hit = vec![false; rows];
        let mut row = 0usize;
        for pos in memmem::find_iter(&self.buf, needle.as_bytes()) {
            while row + 1 < rows && self.starts[row + 1] as usize <= pos {
                row += 1;
            }
            hit[row] = true;
        }
        let cam_ok: Vec<bool> = self.cameras.iter().map(|c| c.contains(&needle)).collect();
        let max_folder = self.folders.keys().copied().max().unwrap_or(0) as usize;
        let mut folder_ok = vec![false; max_folder + 1];
        for (&id, path) in &self.folders {
            folder_ok[id as usize] = path.contains(&needle);
        }
        for (r, h) in hit.iter_mut().enumerate() {
            *h = *h
                || cam_ok[self.camera[r] as usize]
                || folder_ok.get(folder_of[r] as usize) == Some(&true);
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_names_cameras_and_folders() {
        let mut t = TextIndex::with_capacity(4);
        t.push("IMG_0001.JPG", Some("Sony ILCE-7M4"));
        t.push("dsc_0002.arw", None);
        t.push("Ærø.heic", Some("iPhone 15"));
        t.push("img_0004.jpg", None);
        t.set_folder(1, "Pictures/Trips/Ærø");
        t.set_folder(2, "Pictures/Home");
        let folders = [2, 2, 1, 2];
        assert_eq!(t.name(0), b"img_0001.jpg");
        assert_eq!(t.name(3), b"img_0004.jpg");
        assert_eq!(t.matches("img_", &folders), [true, false, false, true]);
        assert_eq!(t.matches("ILCE", &folders), [true, false, false, false]);
        assert_eq!(t.matches("ærø", &folders), [false, false, true, false]);
        assert_eq!(t.matches("TRIPS", &folders), [false, false, true, false]);
        assert_eq!(t.matches("home", &folders), [true, true, false, true]);
        assert_eq!(t.matches("jpg\0img", &folders), [false; 4]);
        assert_eq!(t.matches("zzz", &folders), [false; 4]);
        assert_eq!(t.camera_hits("ilce"), [true, false, false, false]);
        assert_eq!(t.camera_hits("i"), [true, false, true, false]);
        assert_eq!(t.camera_hits("canon"), [false; 4]);
    }
}
