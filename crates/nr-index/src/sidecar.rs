//! Which `.xmp` file belongs to a photo. We write `IMG_1.ARW.xmp` (darktable and
//! digiKam's default), and also read and update Lightroom's `IMG_1.xmp` where it is unambiguous.

use crate::Format;
use std::collections::HashMap;
use std::path::Path;

/// The sidecar name we create for `file_name`.
pub fn exact(file_name: &str) -> String {
    format!("{file_name}.xmp")
}

/// Lightroom and Capture One's name: the extension replaced by `.xmp`.
pub fn stem(file_name: &str) -> Option<String> {
    let (stem, _) = file_name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| format!("{stem}.xmp"))
}

/// A folder's files by lower-cased name, so sidecar lookups ignore case.
#[derive(Default, Debug, Clone)]
pub struct DirList {
    files: HashMap<String, (String, i64)>,
}

impl DirList {
    pub fn read(dir: &Path) -> DirList {
        let mut out = DirList::default();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return out;
        };
        for e in rd.filter_map(Result::ok) {
            let Ok(meta) = e.metadata() else { continue };
            if let (true, Some(name)) = (meta.is_file(), e.file_name().to_str()) {
                out.add(name, crate::scan::mtime(&meta));
            }
        }
        out
    }

    pub fn add(&mut self, name: &str, mtime: i64) {
        self.files
            .insert(name.to_lowercase(), (name.to_owned(), mtime));
    }

    fn get(&self, name: &str) -> Option<(String, i64)> {
        self.files.get(&name.to_lowercase()).cloned()
    }

    /// Whether another photo in the folder has the same stem as `file_name`.
    fn stem_shared(&self, file_name: &str) -> bool {
        let lower = file_name.to_lowercase();
        let Some((s, _)) = lower.rsplit_once('.') else {
            return false;
        };
        self.files.iter().any(|(k, (actual, _))| {
            k != &lower
                && k.rsplit_once('.').is_some_and(|(ks, _)| ks == s)
                && Format::from_path(Path::new(actual)).is_some()
        })
    }

    /// The existing sidecar for `file_name` and its mtime. A Lightroom-style `stem.xmp`
    /// counts when no other photo shares the stem, or when this photo is the RAW.
    pub fn find(&self, file_name: &str) -> Option<(String, i64)> {
        if let Some(hit) = self.get(&exact(file_name)) {
            return Some(hit);
        }
        let hit = self.get(&stem(file_name)?)?;
        let raw = matches!(
            Format::from_path(Path::new(file_name)),
            Some(Format::Raw(_))
        );
        (raw || !self.stem_shared(file_name)).then_some(hit)
    }

    /// The file to write: the existing sidecar, else a new `IMG_1.ARW.xmp`.
    pub fn target(&self, file_name: &str) -> String {
        self.find(file_name)
            .map_or_else(|| exact(file_name), |(n, _)| n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> DirList {
        let mut d = DirList::default();
        for (i, n) in names.iter().enumerate() {
            d.add(n, i as i64);
        }
        d
    }

    #[test]
    fn names() {
        assert_eq!(exact("IMG_1.ARW"), "IMG_1.ARW.xmp");
        assert_eq!(stem("IMG_1.ARW").as_deref(), Some("IMG_1.xmp"));
        assert_eq!(stem("a.b.jpg").as_deref(), Some("a.b.xmp"));
        assert_eq!((stem("noext"), stem(".hidden")), (None, None));
    }

    #[test]
    fn raw_and_jpeg_pairs_do_not_collide() {
        let d = list(&["IMG_1.ARW", "IMG_1.JPG"]);
        assert_eq!(d.target("IMG_1.ARW"), "IMG_1.ARW.xmp");
        assert_eq!(d.target("IMG_1.JPG"), "IMG_1.JPG.xmp");
        assert_eq!(d.find("IMG_1.JPG"), None);
    }

    #[test]
    fn lightroom_stem_sidecars_go_to_the_raw_or_a_lone_photo() {
        let d = list(&[
            "IMG_1.ARW",
            "IMG_1.JPG",
            "IMG_1.XMP",
            "IMG_2.jpg",
            "img_2.xmp",
        ]);
        assert_eq!(d.find("IMG_1.ARW"), Some(("IMG_1.XMP".into(), 2)));
        assert_eq!(d.target("IMG_1.ARW"), "IMG_1.XMP");
        assert_eq!(
            d.find("IMG_1.JPG"),
            None,
            "the pair's JPEG does not take it"
        );
        assert_eq!(d.target("IMG_2.jpg"), "img_2.xmp");
        let both = list(&["IMG_1.ARW", "IMG_1.xmp", "IMG_1.ARW.xmp"]);
        assert_eq!(
            both.target("IMG_1.ARW"),
            "IMG_1.ARW.xmp",
            "the full name wins"
        );
    }
}
