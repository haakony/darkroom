//! One small catalog with a bit of everything, shared by this crate's and the server's tests.

use crate::fixture::{Fixture, Img};
use std::path::Path;

/// Lightroom ids of the sample's images and collections.
pub struct Sample {
    pub a: i64,
    pub b: i64,
    pub c: i64,
    pub d: i64,
    pub x: i64,
    pub clip: i64,
    pub copy: i64,
    pub norway: i64,
    pub top: i64,
}

/// Photos in `photos/2019/Trip` (a, b, c, clip.mov) and `photos` (d); `gone` holds x.jpg
/// and is meant to be missing on disk.
pub fn build(lrcat: &Path, photos: &Path, gone: &Path) -> Sample {
    let mut f = Fixture::create(lrcat, "1300025");
    let root = f.root(&photos.to_string_lossy());
    let top_dir = f.folder(root, "");
    let trip = f.folder(root, "2019/Trip");
    let img = |rating, pick, label, capture| Img {
        rating,
        pick,
        label,
        capture,
    };
    let a = f.image(
        trip,
        "a.jpg",
        img(Some(3), 1, "Red", Some("2019-08-13T10:00:00")),
    );
    let b = f.image(
        trip,
        "b.jpg",
        img(None, -1, "Teal", Some("2019-08-13T10:00:01")),
    );
    let c = f.image(
        trip,
        "c.jpg",
        img(Some(5), 0, "Rot", Some("2019-08-14T09:00:00")),
    );
    let clip = f.image(trip, "clip.mov", img(Some(2), 0, "", None));
    let d = f.image(top_dir, "d.jpg", img(Some(1), 0, "Purple", None));
    let copy = f.copy(a, "Copy 1", img(Some(1), 0, "Green", None));
    let gone_root = f.root(&gone.to_string_lossy());
    let gone_dir = f.folder(gone_root, "");
    let x = f.image(gone_dir, "x.jpg", img(Some(4), 0, "Blue", None));

    let places = f.keyword(None, "Places");
    let norway_kw = f.keyword(Some(places), "Norway");
    let lofoten = f.keyword(Some(norway_kw), "Lofoten");
    let people = f.keyword(None, "People");
    f.tag(a, lofoten);
    f.tag(b, people);
    f.tag(x, norway_kw);
    f.tag(copy, people);

    let trips = f.collection("Trips", "group", None);
    let norway = f.collection("Norway 2019", "collection", Some(trips));
    for (i, image) in [c, a, x, copy].into_iter().enumerate() {
        f.add(norway, image, i as f64 + 1.0);
    }
    let top = f.collection("Top", "collection", None);
    f.add(top, d, 1.0);
    f.add(top, b, 2.0);
    f.collection("My Book", "book", None);
    let rule = |c: &str, op: &str, v: &str| {
        format!("{{ criteria = \"{c}\", operation = \"{op}\", value = {v}, }},")
    };
    let smart = |rules: &[String], combine: &str| {
        format!("{{ {} combine = \"{combine}\", }}", rules.concat())
    };
    f.smart(
        "Best",
        Some(trips),
        &smart(&[rule("rating", ">=", "4")], "intersect"),
    );
    let red_picks = [rule("labelText", "==", "\"Red\""), rule("pick", "==", "1")];
    f.smart("Red picks", None, &smart(&red_picks, "intersect"));
    f.smart(
        "Recent",
        None,
        &smart(&[rule("captureTime", "inLast", "30")], "intersect"),
    );
    let mixed = [
        rule("rating", "==", "5"),
        rule("keywords", "any", "\"Norway\""),
    ];
    f.smart("Mixed", None, &smart(&mixed, "union"));
    let august = "{ criteria = \"captureTime\", operation = \"in\", value = \"2019-08-13\", \
                  value2 = \"2019-08-13\", },";
    f.smart("August 13", None, &smart(&[august.to_owned()], "intersect"));

    f.stack(&[(b, 1.0), (a, 2.0), (c, 3.0)], true);
    f.stack(&[(d, 1.0), (clip, 2.0)], false);
    Sample {
        a,
        b,
        c,
        d,
        x,
        clip,
        copy,
        norway,
        top,
    }
}
