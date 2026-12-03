//! Timings of the camera, keyword-is-not, stack and match-any filters and the missing extra.

use nr_catalog::{
    Catalog,
    index::Flag,
    view::{Extra, Filter, ViewSpec},
};

pub fn bench(cat: &Catalog, time: impl Fn(&Catalog, &str, &ViewSpec)) {
    let f = |filter: Filter| ViewSpec {
        filter,
        ..Default::default()
    };
    let camera = |c: &str| Filter {
        camera: Some(c.into()),
        ..Default::default()
    };
    let kw = |path: &[&str]| -> Option<u32> {
        let mut at = None;
        for p in path {
            at = Some(cat.index.keywords.find(at, p)?);
        }
        at
    };
    let mut cases = vec![
        ("camera nikon", f(camera("nikon"))),
        ("camera no match", f(camera("zzzz"))),
        (
            "any: 4+ stars or pick",
            f(Filter {
                any: Some(vec![
                    Filter {
                        rating_min: Some(4),
                        ..Default::default()
                    },
                    Filter {
                        flags: Some(vec![Flag::Pick]),
                        ..Default::default()
                    },
                ]),
                ..Default::default()
            }),
        ),
        (
            "missing extra, all",
            ViewSpec {
                extras: vec![Extra::Missing],
                ..Default::default()
            },
        ),
    ];
    if let (Some(places), Some(norway)) = (kw(&["places"]), kw(&["places", "Norway"])) {
        let not = |k: u32| Filter {
            keywords_not: Some(vec![k]),
            ..Default::default()
        };
        cases.push(("kw not places", f(not(places))));
        cases.push(("kw not norway", f(not(norway))));
        let three = Filter {
            any: Some(vec![
                camera("canon"),
                Filter {
                    keywords: Some(vec![norway]),
                    ..Default::default()
                },
                Filter {
                    labels: Some(vec![1]),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        };
        cases.push(("any of camera/kw/label", f(three)));
    }
    let biggest = cat.index.stacks.stacks.iter().max_by_key(|(_, s)| s.count);
    if let Some((&id, s)) = biggest {
        println!("(largest stack: {} photos)", s.count);
        let one = Filter {
            stack: Some(id),
            collapse_stacks: true,
            ..Default::default()
        };
        cases.push(("one stack's members", f(one)));
    }
    for (name, spec) in &cases {
        time(cat, name, spec);
    }
}
