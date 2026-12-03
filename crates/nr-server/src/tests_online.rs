use crate::online;
use crate::tests_people::{app, pass};

/// The photo folder moved away and back, as an unmounted and remounted share would be.
fn away(st: &crate::AppState) -> (std::path::PathBuf, std::path::PathBuf, u32) {
    let (root, path) = nr_index::roots::all(&st.cat.lock().unwrap()).unwrap()[0].clone();
    st.indexer.unwatch(root);
    let gone = path.with_file_name("pics-away");
    (path, gone, root)
}

#[test]
fn unreachable_photos_are_not_recorded_and_are_scanned_once_back() {
    let (_d, st, _app) = app();
    let (path, gone, _) = away(&st);
    std::fs::rename(&path, &gone).unwrap();
    assert_eq!(pass(&st), 5, "the pass visits every photo");
    let todo = || st.cat.lock().unwrap().faces_todo().unwrap().len();
    assert_eq!(
        todo(),
        5,
        "nothing recorded while the files are unreachable"
    );
    std::fs::rename(&gone, &path).unwrap();
    pass(&st);
    assert_eq!(todo(), 0);
    assert_eq!(st.cat.lock().unwrap().faces_counts().unwrap(), (5, 5));
}

#[test]
fn a_root_coming_back_is_rescanned_and_announced() {
    let (_d, st, _app) = app();
    let (path, gone, root) = away(&st);
    let mut seen = online::snapshot(&st);
    assert!(seen[&root]);
    let mut rx = st.events.subscribe();
    std::fs::rename(&path, &gone).unwrap();
    assert!(online::check(&st, &mut seen).is_empty());
    assert!(!seen[&root]);
    std::fs::rename(&gone, &path).unwrap();
    assert_eq!(online::check(&st, &mut seen), [root]);
    assert!(
        online::check(&st, &mut seen).is_empty(),
        "only the change counts"
    );
    let roots: Vec<serde_json::Value> = std::iter::from_fn(|| rx.try_recv().ok())
        .map(|m| serde_json::from_str::<serde_json::Value>(&m).unwrap())
        .filter(|v| v["type"] == "roots")
        .collect();
    let online: Vec<bool> = roots
        .iter()
        .map(|v| v["online"][root.to_string()] == true)
        .collect();
    assert_eq!(online, [false, true]);
}
