use super::tests::{fixture, ids};
use super::*;
use org::PhotoStack;
use stacks::AutoBy;
use view::{Extra, Filter, ViewSpec};

fn collapsed() -> ViewSpec {
    ViewSpec {
        filter: Filter {
            collapse_stacks: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn sizes(cat: &Catalog, spec: ViewSpec) -> Vec<u32> {
    let spec = ViewSpec {
        extras: vec![Extra::Stack],
        ..spec
    };
    cat.view(&spec).extras[0].1.clone()
}

fn stack_of(cat: &Catalog, id: u32) -> Option<PhotoStack> {
    cat.photo(id).unwrap().unwrap().stack
}

#[test]
fn auto_bursts_collapse_and_top_changes() {
    let (_d, mut cat) = fixture();
    let made = cat.auto_stack(&[1, 2, 3, 4, 5], AutoBy::Burst).unwrap();
    assert_eq!(made.len(), 2);
    assert_eq!(
        ids(&cat, collapsed()),
        [2, 3, 4],
        "photo 2 is a pick, so it is on top"
    );
    assert_eq!(sizes(&cat, ViewSpec::default()), [2, 2, 0, 2, 2]);
    assert_eq!(sizes(&cat, collapsed()), [2, 0, 2]);
    let s = stack_of(&cat, 1).unwrap();
    assert_eq!((s.top, s.count), (2, 2));
    assert!(
        cat.auto_stack(&[1, 2], AutoBy::Burst).unwrap().is_empty(),
        "already stacked"
    );

    cat.set_stack_top(s.id, 1).unwrap();
    assert_eq!(ids(&cat, collapsed()), [1, 3, 4]);
    assert!(cat.set_stack_top(s.id, 4).is_err());
    assert!(cat.set_stack_top(999, 1).is_err());
    let mut picks = collapsed();
    picks.filter.rating_min = Some(1);
    assert_eq!(ids(&cat, picks), [3, 4], "the filter applies to the top");

    let mine = cat.create_stack(&[3, 4, 3], Some(3)).unwrap();
    assert_eq!(cat.index.stacks.stacks.len(), 2);
    assert_eq!(stack_of(&cat, 5), None, "a one-photo stack dissolves");
    assert_eq!(
        stack_of(&cat, 4),
        Some(PhotoStack {
            id: mine,
            top: 3,
            count: 2
        })
    );
    assert_eq!(ids(&cat, collapsed()), [1, 3, 5]);
    assert!(cat.create_stack(&[1], None).is_err());
    assert!(cat.create_stack(&[1, 3], Some(5)).is_err());

    let fresh = index::PhotoIndex::load(&cat.conn).unwrap();
    assert_eq!(
        fresh.stacks.stacks, cat.index.stacks.stacks,
        "stored like the index"
    );
    let mut fresh = index::PhotoIndex::load(&cat.conn).unwrap();
    cat.unstack(mine).unwrap();
    assert!(cat.unstack(mine).is_err());
    fresh.carry_marks(&cat.index);
    cat.index = fresh;
    assert_eq!(
        ids(&cat, collapsed()),
        [1, 3, 4, 5],
        "unstack during a reload stays"
    );
}

#[test]
fn auto_pairs_and_deleted_members() {
    let (_d, mut cat) = fixture();
    cat.conn
        .execute("UPDATE photos SET file_name = 'IMG_1.ARW' WHERE id = 5", [])
        .unwrap();
    cat.conn
        .execute(
            "UPDATE photos SET file_name = 'img_10.dng' WHERE id = 2",
            [],
        )
        .unwrap();
    cat.reload_index().unwrap();
    let made = cat.auto_stack(&[1, 2, 3, 4, 5], AutoBy::Pair).unwrap();
    assert_eq!(made.len(), 2, "IMG_10 jpg+dng and IMG_1 jpg+arw");
    assert_eq!(stack_of(&cat, 4).unwrap().top, 5, "the RAW is on top");
    assert_eq!(stack_of(&cat, 1).unwrap().top, 2);
    assert_eq!(ids(&cat, collapsed()), [2, 3, 5]);

    let three = cat.create_stack(&[3, 4, 5], Some(5)).unwrap();
    cat.conn
        .execute("DELETE FROM photos WHERE id = 5", [])
        .unwrap();
    cat.reload_index().unwrap();
    assert_eq!(
        stack_of(&cat, 4),
        Some(PhotoStack {
            id: three,
            top: 3,
            count: 2
        })
    );
    cat.conn
        .execute("DELETE FROM photos WHERE id = 3", [])
        .unwrap();
    cat.reload_index().unwrap();
    assert_eq!(
        stack_of(&cat, 4),
        None,
        "a stack left with one photo dissolves"
    );
    let n: i64 = cat
        .conn
        .query_row("SELECT COUNT(*) FROM stacks", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}
