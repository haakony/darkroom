use super::tests::{fixture, ids};
use super::*;
use index::Flag;
use view::{Extra, Filter, ViewSpec};

fn spec(f: Filter) -> ViewSpec {
    ViewSpec {
        filter: f,
        ..Default::default()
    }
}

#[test]
fn camera_matches_a_substring_ignoring_case() {
    let (_d, mut cat) = fixture();
    cat.conn
        .execute_batch(
            "UPDATE photos SET camera = 'Canon EOS R5' WHERE id IN (1, 2);
             UPDATE photos SET camera = 'NIKON Z 8' WHERE id = 3;",
        )
        .unwrap();
    cat.reload_index().unwrap();
    let cam = |c: &str| {
        ids(
            &cat,
            spec(Filter {
                camera: Some(c.into()),
                ..Default::default()
            }),
        )
    };
    assert_eq!(cam("canon"), [1, 2]);
    assert_eq!(cam(" eos r"), [1, 2]);
    assert_eq!(cam("nikon"), [3]);
    assert_eq!(cam("img"), [] as [u32; 0], "file names do not count");
    assert_eq!(cam("  "), [1, 2, 3, 4, 5], "blank is no condition");
}

#[test]
fn keywords_not_excludes_descendants() {
    let (_d, mut cat) = fixture();
    let lofoten = cat.create_keyword("places/Norway/Lofoten").unwrap();
    let sweden = cat.create_keyword("places/Sweden").unwrap();
    let norway = cat.create_keyword("places/Norway").unwrap();
    let places = cat.create_keyword("places").unwrap();
    cat.tag_photos(&[1, 2], &[KeywordRef::Id(lofoten)], &[])
        .unwrap();
    cat.tag_photos(&[3], &[KeywordRef::Id(sweden)], &[])
        .unwrap();
    let not = |k: Vec<u32>| {
        ids(
            &cat,
            spec(Filter {
                keywords_not: Some(k),
                ..Default::default()
            }),
        )
    };
    assert_eq!(not(vec![norway]), [3, 4, 5]);
    assert_eq!(not(vec![places]), [4, 5]);
    assert_eq!(not(vec![lofoten, sweden]), [4, 5]);
    assert_eq!(not(vec![]), [1, 2, 3, 4, 5]);
    let both = Filter {
        keywords: Some(vec![places]),
        keywords_not: Some(vec![norway]),
        ..Default::default()
    };
    assert_eq!(ids(&cat, spec(both)), [3]);
}

#[test]
fn stack_lists_members_top_first_even_when_collapsed() {
    let (_d, mut cat) = fixture();
    let s = cat.create_stack(&[3, 4, 5], Some(4)).unwrap();
    cat.create_stack(&[1, 2], Some(1)).unwrap();
    let members = |stack: u32, desc: bool, collapse: bool| {
        ids(
            &cat,
            ViewSpec {
                filter: Filter {
                    stack: Some(stack),
                    collapse_stacks: collapse,
                    ..Default::default()
                },
                desc,
                ..Default::default()
            },
        )
    };
    assert_eq!(members(s, false, false), [4, 3, 5]);
    assert_eq!(members(s, true, true), [4, 5, 3]);
    assert_eq!(members(999, false, false), [] as [u32; 0]);
    assert_eq!(members(0, false, false), [] as [u32; 0]);
    let picked = Filter {
        stack: Some(s),
        rating_min: Some(4),
        ..Default::default()
    };
    assert_eq!(ids(&cat, spec(picked)), [3], "other conditions still apply");
}

#[test]
fn any_ors_sub_filters_and_is_depth_limited() {
    let (_d, cat) = fixture();
    let any = |subs: Vec<Filter>, folder: Option<u32>| {
        ids(
            &cat,
            spec(Filter {
                any: Some(subs),
                folder,
                ..Default::default()
            }),
        )
    };
    let five = Filter {
        rating_min: Some(5),
        ..Default::default()
    };
    let rejected = Filter {
        flags: Some(vec![Flag::Reject]),
        ..Default::default()
    };
    assert_eq!(any(vec![five.clone(), rejected.clone()], None), [3, 4]);
    assert_eq!(any(vec![five, rejected], Some(3)), [4]);
    assert_eq!(
        any(vec![], None),
        [] as [u32; 0],
        "an empty any matches nothing"
    );
    let mut nested = Filter::default();
    for _ in 0..3 {
        nested = Filter {
            any: Some(vec![nested]),
            ..Default::default()
        };
    }
    assert_eq!(ids(&cat, spec(nested.clone())).len(), 5);
    for _ in 0..8 {
        nested = Filter {
            any: Some(vec![nested]),
            ..Default::default()
        };
    }
    assert_eq!(ids(&cat, spec(nested)), [] as [u32; 0], "too deep");
    let json = r#"{"any":[{"camera":"x"},{"rating_min":5}],"keywords_not":[1],"stack":null}"#;
    let f: Filter = serde_json::from_str(json).unwrap();
    assert_eq!(ids(&cat, spec(f)), [3]);
}

#[test]
fn missing_extra_flags_missing_rows() {
    let (_d, mut cat) = fixture();
    cat.conn
        .execute("UPDATE photos SET missing = 1 WHERE id IN (2, 5)", [])
        .unwrap();
    cat.reload_index().unwrap();
    let v = cat.view(&ViewSpec {
        extras: vec![Extra::Aspect, Extra::Missing],
        desc: true,
        ..Default::default()
    });
    assert_eq!(v.ids, [5, 4, 3, 2, 1]);
    assert_eq!(v.extras[1], (Extra::Missing, vec![1, 0, 0, 1, 0]));
    let e: Extra = serde_json::from_str("\"missing\"").unwrap();
    assert_eq!(e, Extra::Missing);
}
