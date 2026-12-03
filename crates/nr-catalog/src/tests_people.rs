use crate::people::{NewFace, RejectReason};
use crate::tests::{fixture, ids};
use crate::view::{Filter, ViewSpec};
use crate::{Catalog, Undone};

/// A unit embedding near `axis`; different `k` give the same person at cosine ~0.74.
pub(crate) fn emb(axis: usize, k: usize) -> Vec<f32> {
    let mut v = vec![0f32; 128];
    v[axis] = 1.0;
    v[64 + k % 64] = 0.6;
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter().map(|x| x / n).collect()
}

pub(crate) fn face(x: f32, axis: usize, k: usize) -> NewFace {
    NewFace {
        x,
        y: 0.2,
        w: 0.1,
        h: 0.15,
        score: 0.9,
        landmarks: [0.5; 10],
        embedding: emb(axis, k),
    }
}

fn save(cat: &mut Catalog, photo: u32, faces: &[NewFace]) {
    assert!(cat.save_faces(photo, "1:0", faces).unwrap());
}

fn cluster(cat: &mut Catalog) {
    while cat.cluster_faces().unwrap().more {}
}

/// Group id of every face on `photo`, by x.
fn people_on(cat: &Catalog, photo: u32) -> Vec<Option<u32>> {
    cat.photo_faces(photo)
        .unwrap()
        .iter()
        .map(|f| f.person)
        .collect()
}

fn with_person(cat: &Catalog, person: u32) -> Vec<u32> {
    let filter = Filter {
        person: Some(person),
        ..Default::default()
    };
    ids(
        cat,
        ViewSpec {
            filter,
            ..Default::default()
        },
    )
}

/// Ann (axis 0) on photos 1, 2, 3; Bob (axis 1) on 1 and 2.
fn two_people() -> (tempfile::TempDir, Catalog, u32, u32) {
    let (d, mut cat) = fixture();
    save(&mut cat, 1, &[face(0.1, 0, 1), face(0.5, 1, 1)]);
    save(&mut cat, 2, &[face(0.1, 0, 2), face(0.5, 1, 2)]);
    save(&mut cat, 3, &[face(0.1, 0, 3)]);
    cluster(&mut cat);
    let (ann, bob) = (
        people_on(&cat, 1)[0].unwrap(),
        people_on(&cat, 1)[1].unwrap(),
    );
    (d, cat, ann, bob)
}

#[test]
fn todo_skips_copies_missing_and_synthetic_and_resumes() {
    let (_d, mut cat) = fixture();
    cat.conn
        .execute_batch("UPDATE photos SET missing = 1 WHERE id = 4; UPDATE photos SET synthetic = 1 WHERE id = 5;")
        .unwrap();
    let copy = cat.virtual_copy(1).unwrap();
    let todo: Vec<u32> = cat.faces_todo().unwrap().iter().map(|t| t.0).collect();
    assert_eq!(
        todo,
        [3, 2, 1],
        "newest first, no copy {copy}, missing or synthetic"
    );
    let stamp = cat.faces_todo().unwrap()[0].1.clone();
    assert!(cat.save_faces(3, &stamp, &[]).unwrap());
    assert_eq!(
        cat.faces_todo().unwrap().len(),
        2,
        "a done marker resumes after 3"
    );
    cat.conn
        .execute("UPDATE photos SET file_mtime = 99 WHERE id = 3", [])
        .unwrap();
    assert_eq!(
        cat.faces_todo().unwrap()[0].0,
        3,
        "a changed file is scanned again"
    );
    assert!(
        !cat.save_faces(77, "1:0", &[]).unwrap(),
        "gone photos are skipped"
    );
    assert_eq!(cat.faces_counts().unwrap(), (1, 0));
}

#[test]
fn grouping_finds_people_and_never_puts_one_photo_twice_in_a_group() {
    let (_d, mut cat, ann, bob) = two_people();
    assert_ne!(ann, bob);
    assert_eq!(people_on(&cat, 2), [Some(ann), Some(bob)]);
    assert_eq!(people_on(&cat, 3), [Some(ann)]);
    // Two Ann-like faces on one photo cannot both join Ann.
    save(&mut cat, 4, &[face(0.1, 0, 4), face(0.5, 0, 5)]);
    cluster(&mut cat);
    let on4 = people_on(&cat, 4);
    assert!(on4.contains(&Some(ann)) && on4[0] != on4[1], "{on4:?}");
    let groups = cat.people(1).unwrap();
    assert_eq!(groups.iter().find(|p| p.id == ann).unwrap().count, 4);
    assert_eq!(with_person(&cat, bob), [1, 2]);
}

#[test]
fn named_faces_stay_put_and_lookalike_groups_are_suggested() {
    let (_d, mut cat, ann, _bob) = two_people();
    let named = cat.rename_person(ann, " Ann ").unwrap();
    assert_eq!(named.person, Some(ann));
    let faces = cat.person_faces(ann).unwrap().unwrap();
    assert!(faces.iter().all(|f| f.state == "confirmed"));
    save(&mut cat, 4, &[face(0.1, 0, 9)]);
    cluster(&mut cat);
    let new = people_on(&cat, 4)[0].unwrap();
    assert_ne!(new, ann, "grouping never adds to a named person");
    let list = cat.people(1).unwrap();
    assert_eq!(list[0].name.as_deref(), Some("Ann"));
    let group = list.iter().find(|p| p.id == new).unwrap();
    assert_eq!(group.suggest.as_ref().map(|s| s.id), Some(ann));
    assert_eq!(cat.person_faces(ann).unwrap().unwrap(), faces);
    assert_eq!(cat.photo(1).unwrap().unwrap().people[0].name, "Ann");
}

#[test]
fn rejected_faces_leave_for_good_or_regroup_elsewhere() {
    let (_d, mut cat, ann, bob) = two_people();
    let f3 = cat.photo_faces(3).unwrap()[0].id;
    cat.reject_faces(&[f3], RejectReason::NotPerson).unwrap();
    assert_eq!(people_on(&cat, 3), [None]);
    cluster(&mut cat);
    let regrouped = people_on(&cat, 3)[0].unwrap();
    assert_ne!(
        regrouped, ann,
        "never back into the group it was rejected from"
    );
    let bob_face = cat.photo_faces(2).unwrap()[1].id;
    cat.reject_faces(&[bob_face], RejectReason::NotFace)
        .unwrap();
    cluster(&mut cat);
    assert_eq!(
        cat.photo_faces(2).unwrap().len(),
        1,
        "hidden from the photo"
    );
    assert_eq!(with_person(&cat, bob), [1]);
    assert_eq!(cat.face(bob_face).unwrap().unwrap().state, "rejected");
}

#[test]
fn naming_merging_and_moving_undo_and_redo() {
    let (_d, mut cat, ann, bob) = two_people();
    let f1 = cat.photo_faces(1).unwrap();
    let made = cat.name_faces("Bob", &[f1[1].id]).unwrap();
    let named_bob = made.person.unwrap();
    assert_ne!(named_bob, bob, "naming faces makes a person");
    assert_eq!(made.photos, [1]);
    // Naming the rest of Bob's group "bob" merges it into Bob.
    let merged = cat.rename_person(bob, "bob").unwrap();
    assert_eq!(merged.person, Some(named_bob));
    assert!(cat.person_faces(bob).unwrap().is_none());
    assert_eq!(with_person(&cat, named_bob), [1, 2]);
    let Some(Undone::People(c)) = cat.undo().unwrap() else {
        panic!("people undo")
    };
    assert!(c.people.contains(&bob) && c.photos == [2]);
    assert_eq!(with_person(&cat, bob), [2], "the group is back");
    assert_eq!(cat.person_faces(bob).unwrap().unwrap()[0].state, "auto");
    cat.redo().unwrap();
    assert_eq!(with_person(&cat, named_bob), [1, 2]);
    // Merging an unnamed group into a named person, and moving a face back out.
    let f3 = cat.photo_faces(3).unwrap()[0].id;
    cat.merge_people(ann, named_bob).unwrap();
    assert_eq!(with_person(&cat, named_bob), [1, 2, 3]);
    let moved = cat.move_faces(&[f3], named_bob).unwrap();
    assert_eq!(moved.person, Some(named_bob));
    cat.undo().unwrap();
    cat.undo().unwrap();
    assert_eq!(with_person(&cat, ann), [1, 2, 3], "Ann's group is back");
    assert_eq!(with_person(&cat, named_bob), [1, 2]);
    cat.undo().unwrap();
    cat.undo().unwrap();
    assert!(
        cat.person_faces(named_bob).unwrap().is_none(),
        "naming undone"
    );
    assert_eq!(with_person(&cat, bob), [1, 2]);
}

#[test]
fn merge_gives_the_name_to_an_unnamed_target_and_refuses_bad_requests() {
    let (_d, mut cat, ann, bob) = two_people();
    cat.rename_person(bob, "Bob").unwrap();
    let c = cat.merge_people(bob, ann).unwrap();
    assert_eq!(c.person, Some(ann));
    let list = cat.people(1).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].name.as_deref(), list[0].count), (Some("Bob"), 5));
    let refused = |r: anyhow::Result<_>| r.unwrap_err().downcast::<crate::Refused>().is_ok();
    assert!(refused(cat.merge_people(ann, ann)));
    assert!(refused(cat.merge_people(ann, 999)));
    assert!(refused(cat.rename_person(ann, "  ")));
    assert!(refused(cat.name_faces("X", &[])));
    assert!(refused(cat.move_faces(&[12345], ann)));
}

#[test]
fn person_filter_follows_virtual_copies_and_rescans_keep_choices() {
    let (_d, mut cat, ann, _bob) = two_people();
    let copy = cat.virtual_copy(2).unwrap();
    let mut shown = with_person(&cat, ann);
    shown.sort();
    assert_eq!(shown, [1, 2, 3, copy]);
    assert_eq!(cat.photo_faces(copy).unwrap().len(), 2);
    cat.rename_person(ann, "Ann").unwrap();
    let before = cat.photo_faces(1).unwrap();
    // The file changed: Ann moved a little, Bob is gone, someone new is there.
    let mut shifted = face(0.11, 0, 1);
    shifted.y = 0.21;
    cat.save_faces(1, "2:0", &[shifted, face(0.8, 2, 1)])
        .unwrap();
    let after = cat.photo_faces(1).unwrap();
    assert_eq!(after.len(), 2);
    assert_eq!((after[0].id, after[0].person), (before[0].id, Some(ann)));
    assert_eq!(after[1].person, None, "new faces wait for grouping");
    assert!(cat.face(before[1].id).unwrap().is_none());
    let fresh = crate::index::PhotoIndex::load(&cat.conn).unwrap();
    assert_eq!(fresh.people.photos_of(ann).count(), 4, "reload agrees");
}

#[test]
fn match_any_sub_filters_honour_person() {
    let (_d, cat, ann, bob) = two_people();
    let sub = |p: u32| Filter {
        person: Some(p),
        ..Default::default()
    };
    let any = |subs: Vec<Filter>| ViewSpec {
        filter: Filter {
            any: Some(subs),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut both = ids(&cat, any(vec![sub(bob), sub(ann)]));
    both.sort();
    assert_eq!(both, [1, 2, 3]);
    assert_eq!(ids(&cat, any(vec![sub(bob)])).len(), 2);
}
