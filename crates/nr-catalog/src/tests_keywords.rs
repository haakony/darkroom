use super::tests::{fixture, ids};
use super::*;
use std::sync::{Arc, Mutex};
use view::{Filter, KeywordsMode, ViewSpec};

fn spec(f: Filter) -> ViewSpec {
    ViewSpec {
        filter: f,
        ..Default::default()
    }
}

fn kw(ids: &[u32], all: bool) -> ViewSpec {
    spec(Filter {
        keywords: Some(ids.to_vec()),
        keywords_mode: if all {
            KeywordsMode::All
        } else {
            KeywordsMode::Any
        },
        ..Default::default()
    })
}

fn path(p: &str) -> KeywordRef {
    KeywordRef::Path(p.into())
}

/// Records every call of the `photos_changed` hook.
pub(crate) fn record(cat: &mut Catalog) -> Arc<Mutex<Vec<Vec<u32>>>> {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    cat.photos_changed
        .push(Box::new(move |ids| l.lock().unwrap().push(ids.to_vec())));
    log
}

#[test]
fn keyword_paths_and_tree_edits() {
    let (_d, mut cat) = fixture();
    let lofoten = cat.create_keyword("places/Norway/Lofoten").unwrap();
    let norway = cat.create_keyword(" Places / norway ").unwrap();
    assert_eq!(cat.index.keywords.path(lofoten), "places/Norway/Lofoten");
    assert_eq!(
        cat.index.keywords.path(norway),
        "places/Norway",
        "reuses ignoring case"
    );
    assert_eq!(
        cat.create_keyword("places/Norway/Lofoten").unwrap(),
        lofoten
    );
    assert!(cat.create_keyword("a//b").is_err());
    let list = cat.keywords();
    let names: Vec<&str> = list.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(names, ["places", "Norway", "Lofoten"]);
    assert_eq!(list[2].parent, Some(norway));

    cat.tag_photos(&[1, 2], &[KeywordRef::Id(lofoten)], &[])
        .unwrap();
    let log = record(&mut cat);
    let senja = cat.create_keyword("places/Senja").unwrap();
    cat.edit_keyword(senja, Some("Senja island"), Some(Some(norway)))
        .unwrap();
    assert_eq!(cat.index.keywords.path(senja), "places/Norway/Senja island");
    cat.edit_keyword(norway, Some("Noreg"), None).unwrap();
    assert_eq!(
        log.lock().unwrap().last().unwrap(),
        &[1, 2],
        "paths changed"
    );
    let err = cat.edit_keyword(norway, None, Some(Some(lofoten)));
    assert!(matches!(
        err.unwrap_err().downcast_ref(),
        Some(Refused::Invalid(_))
    ));
    let err = cat.edit_keyword(senja, Some("lofoten"), None).unwrap_err();
    assert!(err.to_string().contains("already there"), "{err}");
    assert!(cat.edit_keyword(99, Some("x"), None).is_err());
    cat.edit_keyword(senja, None, Some(None)).unwrap();
    assert_eq!(cat.index.keywords.path(senja), "Senja island");

    assert_eq!(cat.delete_keyword(norway).unwrap(), 2);
    assert!(!cat.index.keywords.nodes.contains_key(&lofoten));
    assert_eq!(cat.photo_keywords(1).unwrap(), Vec::<u32>::new());
    assert_eq!(ids(&cat, kw(&[lofoten], false)), Vec::<u32>::new());
    let fresh = index::PhotoIndex::load(&cat.conn).unwrap();
    assert_eq!(fresh.keywords.nodes.len(), 2, "places and Senja island");
}

#[test]
fn batch_tagging_filters_and_text() {
    let (_d, mut cat) = fixture();
    let log = record(&mut cat);
    let ch = cat
        .tag_photos(&[1, 2, 3, 77], &[path("places/Norway/Lofoten")], &[])
        .unwrap();
    let lofoten = ch[0].1[0];
    assert_eq!(ch.iter().map(|c| c.0).collect::<Vec<_>>(), [1, 2, 3]);
    let ch = cat
        .tag_photos(&[3, 4], &[path("places/Sweden"), path("people/Ada")], &[])
        .unwrap();
    let (sweden, ada) = (ch[1].1[0], ch[1].1[1]);
    assert_eq!(ch[0], (3, vec![lofoten, sweden, ada]));
    assert_eq!(log.lock().unwrap().as_slice(), [vec![1, 2, 3], vec![3, 4]]);
    let ch = cat.tag_photos(&[2, 3], &[], &[lofoten]).unwrap();
    assert_eq!(ch, [(2, vec![]), (3, vec![sweden, ada])]);
    assert!(cat.tag_photos(&[1], &[KeywordRef::Id(999)], &[]).is_err());

    let places = cat.index.keywords.find(None, "places").unwrap();
    let norway = cat.index.keywords.find(Some(places), "Norway").unwrap();
    assert_eq!(ids(&cat, kw(&[lofoten], false)), [1]);
    assert_eq!(ids(&cat, kw(&[norway], false)), [1], "descendants match");
    assert_eq!(ids(&cat, kw(&[places], false)), [1, 3, 4]);
    assert_eq!(ids(&cat, kw(&[norway, ada], false)), [1, 3, 4]);
    assert_eq!(ids(&cat, kw(&[places, ada], true)), [3, 4]);
    assert_eq!(ids(&cat, kw(&[sweden, norway], true)), Vec::<u32>::new());
    assert_eq!(ids(&cat, kw(&[999], false)), Vec::<u32>::new());
    let mut both = kw(&[places], false);
    both.filter.rating_min = Some(3);
    assert_eq!(ids(&cat, both), [3]);

    let text = |t: &str| {
        spec(Filter {
            text: Some(t.into()),
            ..Default::default()
        })
    };
    assert_eq!(ids(&cat, text("LOFO")), [1]);
    assert_eq!(ids(&cat, text("norway")), [1], "an ancestor's name matches");
    assert_eq!(ids(&cat, text("ada")), [3, 4]);
    let info = cat.photo(3).unwrap().unwrap();
    let paths: Vec<&str> = info.keywords.iter().map(|k| k.path.as_str()).collect();
    assert_eq!(paths, ["places/Sweden", "people/Ada"]);
    let counts: Vec<(String, u32)> = cat
        .keywords()
        .into_iter()
        .map(|k| (k.name, k.count))
        .collect();
    assert!(counts.contains(&("Ada".into(), 2)) && counts.contains(&("places".into(), 0)));
}

#[test]
fn keyword_undo_shares_the_marks_history() {
    let (_d, mut cat) = fixture();
    let ch = cat.tag_photos(&[1, 2], &[path("a")], &[]).unwrap();
    let a = ch[0].1[0];
    cat.set_marks(
        &[1],
        &MarkChange {
            rating: Some(4),
            ..Default::default()
        },
    )
    .unwrap();
    cat.tag_photos(&[2], &[path("b")], &[a]).unwrap();
    let b = cat.index.keywords.find(None, "b").unwrap();
    let log = record(&mut cat);

    let u = cat.undo().unwrap().unwrap();
    assert_eq!(u, Undone::Keywords(vec![(2, vec![a])]));
    assert_eq!(
        serde_json::to_value(&u).unwrap(),
        serde_json::json!([[2, [a]]])
    );
    assert_eq!(u.kind(), "keywords");
    assert_eq!(cat.undo().unwrap().unwrap().kind(), "marks");
    assert_eq!(cat.photo(1).unwrap().unwrap().rating, 0);
    let u = cat.undo().unwrap().unwrap();
    assert_eq!(u, Undone::Keywords(vec![(1, vec![]), (2, vec![])]));
    assert_eq!(ids(&cat, kw(&[a], false)), Vec::<u32>::new());
    assert!(cat.undo().unwrap().is_none());
    assert_eq!(
        log.lock().unwrap().as_slice(),
        [vec![2], vec![1], vec![1, 2]]
    );

    cat.redo().unwrap().unwrap();
    assert_eq!(ids(&cat, kw(&[a], false)), [1, 2]);
    cat.redo().unwrap().unwrap();
    cat.redo().unwrap().unwrap();
    assert_eq!(ids(&cat, kw(&[b], false)), [2]);
    assert_eq!(cat.photo_keywords(2).unwrap(), [b]);
    assert!(cat.redo().unwrap().is_none());

    cat.undo().unwrap();
    cat.delete_keyword(b).unwrap();
    cat.redo().unwrap().unwrap();
    assert_eq!(
        cat.photo_keywords(2).unwrap(),
        Vec::<u32>::new(),
        "deleted keyword skipped"
    );
}

#[test]
fn reload_carries_keywords_and_sidecar_import() {
    let (_d, mut cat) = fixture();
    let mut fresh = index::PhotoIndex::load(&cat.conn).unwrap();
    cat.tag_photos(&[4], &[path("late")], &[]).unwrap();
    fresh.carry_marks(&cat.index);
    cat.index = fresh;
    let late = cat.index.keywords.find(None, "late").unwrap();
    assert_eq!(
        ids(&cat, kw(&[late], false)),
        [4],
        "a change made during the reload stays"
    );

    let log = record(&mut cat);
    let paths = vec![
        vec!["places".to_owned(), "Iceland".to_owned()],
        vec!["late".to_owned()],
    ];
    assert!(cat.replace_photo_keywords(5, &paths).unwrap());
    assert!(!cat.replace_photo_keywords(5, &paths).unwrap());
    assert!(
        log.lock().unwrap().is_empty(),
        "sidecar import calls no hook"
    );
    assert_eq!(ids(&cat, kw(&[late], false)), [4, 5]);
    assert!(cat.undo().unwrap().is_some_and(|u| u.kind() == "keywords"));
    assert_eq!(ids(&cat, kw(&[late], false)), [5], "import is not undone");
}

#[test]
fn sidecar_keywords_may_hold_slashes_and_blank_levels() {
    let (_d, mut cat) = crate::tests::fixture();
    let paths = vec![
        vec!["music".to_string(), "AC/DC".to_string()],
        vec![" ".to_string(), "f/2.8".to_string()],
        vec!["".to_string()],
    ];
    assert!(cat.replace_photo_keywords(1, &paths).unwrap());
    let mut got: Vec<String> = cat
        .photo(1)
        .unwrap()
        .unwrap()
        .keywords
        .iter()
        .map(|k| k.path.clone())
        .collect();
    got.sort();
    assert_eq!(got, ["f/2.8", "music/AC/DC"]);
    assert!(
        cat.create_keyword("a/b/").is_err(),
        "typed paths still reject blank levels"
    );
}
