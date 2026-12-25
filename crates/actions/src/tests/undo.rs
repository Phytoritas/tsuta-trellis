use super::*;

fn rename(path: &Path, name: &str) -> Request {
    Request::Rename {
        path: path.to_owned(),
        name: name.into(),
    }
}

#[test]
fn an_older_action_is_undone_alone() {
    let tmp = Temp::new();
    let file = tmp.0.join("a.txt");
    fs::write(&file, b"a").unwrap();
    let first = dir(tmp.0.join("first"));
    let second = dir(tmp.0.join("second"));
    let client = Client::new();
    let one = client.success(copy(&file, &first), None);
    let two = client.success(copy(&file, &second), None);
    let undone = client.finish(client.actions.undo_record(one.id).unwrap(), None);
    assert_eq!(undone.undoes, Some(one.id));
    assert!(!first.join("a.txt").exists() && second.join("a.txt").exists());
    let ids = client
        .actions
        .history()
        .iter()
        .map(|p| p.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, [two.id]);
    assert_eq!(client.actions.undo_record(one.id), Err(Hindrance::Unknown));
    // The usual undo goes on with what is left.
    assert_eq!(client.undo().undoes, Some(two.id));
    assert!(!second.join("a.txt").exists());
}

#[test]
fn the_newer_action_in_the_way_is_named() {
    let tmp = Temp::new();
    let file = tmp.0.join("a.txt");
    fs::write(&file, b"a").unwrap();
    let into = dir(tmp.0.join("into"));
    let copied = into.join("a.txt");
    let hinders = |client: &Client, older: ActionId, newer: &ActionStatus, deed| {
        let Err(Hindrance::Newer {
            id, deed: named, ..
        }) = client.actions.undo_record(older)
        else {
            panic!("nothing stood in the way")
        };
        assert_eq!((id, named), (newer.id, deed));
    };

    // The entry itself.
    let client = Client::new();
    let one = client.success(copy(&file, &into), None);
    let two = client.success(rename(&copied, "b.txt"), None);
    hinders(&client, one.id, &two, Deed::Rename);
    assert!(into.join("b.txt").exists());
    client.finish(client.actions.undo_record(two.id).unwrap(), None);
    client.finish(client.actions.undo_record(one.id).unwrap(), None);
    assert!(!copied.exists());

    // A folder around it.
    let one = client.success(copy(&file, &into), None);
    let two = client.success(rename(&into, "moved"), None);
    hinders(&client, one.id, &two, Deed::Rename);
    client.undo();
    client.undo();

    // Something inside it.
    let tree = dir(tmp.0.join("tree"));
    fs::write(tree.join("leaf.txt"), b"leaf").unwrap();
    let one = client.success(copy(&tree, &into), None);
    let inner = into.join(r"tree\leaf.txt");
    let two = client.success(rename(&inner, "new.txt"), None);
    hinders(&client, one.id, &two, Deed::Rename);
    client.undo();

    // Deleting for good leaves nothing to undo and still stands in the way.
    let gone = Request::DeleteForever {
        items: vec![Doomed {
            path: inner,
            shown: None,
        }],
    };
    let two = client.success(gone, None);
    hinders(&client, one.id, &two, Deed::DeleteForever);
    assert_eq!(client.actions.history().len(), 1);
}

#[test]
fn a_similar_name_does_not_stand_in_the_way() {
    let tmp = Temp::new();
    let into = dir(tmp.0.join("into"));
    for name in ["leaf", "leaf 2", "leaf.txt"] {
        dir(tmp.0.join(name));
    }
    let client = Client::new();
    let one = client.success(copy(&tmp.0.join("leaf"), &into), None);
    client.success(copy(&tmp.0.join("leaf 2"), &into), None);
    client.success(copy(&tmp.0.join("leaf.txt"), &into), None);
    client.finish(client.actions.undo_record(one.id).unwrap(), None);
    assert!(!into.join("leaf").exists() && into.join("leaf 2").exists());
}

#[test]
fn what_an_undo_leaves_returns_to_its_place() {
    let tmp = Temp::new();
    let into = dir(tmp.0.join("into"));
    let sources = ["a", "b"].map(|name| tmp.0.join(name));
    for path in &sources {
        fs::write(path, b"x").unwrap();
    }
    let client = Client::new();
    let one = client.success(
        Request::Copy {
            sources: sources.to_vec(),
            into: into.clone(),
        },
        None,
    );
    let other = client.success(
        Request::NewFolder {
            parent: tmp.0.clone(),
            name: "other".into(),
        },
        None,
    );
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(into.join("a"))
        .unwrap();
    let id = client.actions.undo_record(one.id).unwrap();
    let status = client.finish(id, None);
    assert_eq!(status.failures.len(), 1);
    drop(held);
    let past = client.actions.history();
    let order = past.iter().map(|p| (p.id, p.partly)).collect::<Vec<_>>();
    assert_eq!(order, [(other.id, false), (one.id, true)]);
    let status = client.finish(client.actions.undo_record(one.id).unwrap(), None);
    assert_eq!(status.failures, Vec::new());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    assert_eq!(client.actions.history().len(), 1);
}

#[test]
fn the_history_tells_what_happened() {
    let tmp = Temp::new();
    let from = dir(tmp.0.join("from"));
    let into = dir(tmp.0.join("into"));
    let sources = (0..5)
        .map(|i| from.join(format!("{i}.txt")))
        .collect::<Vec<_>>();
    for path in &sources {
        fs::write(path, b"x").unwrap();
    }
    let client = Client::new();
    let earlier = std::time::SystemTime::now();
    let status = client.success(
        Request::Move {
            sources,
            into: into.clone(),
        },
        None,
    );
    let past = client.actions.history().remove(0);
    assert_eq!((past.id, past.kind), (status.id, ActionKind::Move));
    assert_eq!((past.deed, past.items, past.partly), (Deed::Move, 5, false));
    assert!(past.time >= earlier && past.time <= std::time::SystemTime::now());
    assert_eq!(past.names, status.results[..3]);
    assert_eq!(past.from, Some(from));
    assert_eq!(past.into, Some(into));
}

#[test]
fn read_only_files_go_to_the_bin_and_their_copies_are_undone() {
    let tmp = Temp::new();
    let tree = dir(tmp.0.join("tree"));
    let into = dir(tmp.0.join("into"));
    let file = tree.join("a.txt");
    let readonly = |path: &Path, readonly| {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_readonly(readonly);
        fs::set_permissions(path, permissions).unwrap();
    };
    fs::write(&file, b"a").unwrap();
    readonly(&file, true);
    let client = Client::new();
    client.success(copy(&tree, &into), None);
    client.undo();
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    let recycle = Request::Recycle {
        paths: vec![file.clone()],
    };
    client.success(recycle, None);
    assert!(!file.exists());
    client.undo();
    assert_eq!(fs::read(&file).unwrap(), b"a");
    assert!(fs::metadata(&file).unwrap().permissions().readonly());
    readonly(&file, false);
}
