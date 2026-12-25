use super::*;

fn many(root: &Path, names: &[(&str, &str)]) -> Request {
    Request::RenameMany {
        items: names
            .iter()
            .map(|(from, to)| NewName {
                path: root.join(from),
                name: to.into(),
            })
            .collect(),
    }
}
/// Every file below the folder with its contents, which are its first name.
fn listing(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            let name = path.strip_prefix(root).unwrap().display().to_string();
            if path.is_dir() {
                found.push(name);
                folders.push(path);
            } else {
                found.push(format!("{name}={}", fs::read_to_string(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}
fn fill(root: &Path, names: &[&str]) {
    for name in names {
        fs::write(root.join(name), name).unwrap();
    }
}

#[test]
fn exchanged_names_chains_and_case_are_one_action() {
    let tmp = Temp::new();
    let root = &tmp.0;
    fill(
        root,
        &["a", "b", "r1", "r2", "r3", "c1", "c2", "case", "same"],
    );
    let before = listing(root);
    let client = Client::new();
    let status = client.success(
        many(
            root,
            &[
                ("a", "b"),
                ("b", "a"),
                ("r1", "r2"),
                ("r2", "r3"),
                ("r3", "r1"),
                ("c1", "c2"),
                ("c2", "c3"),
                ("case", "CASE"),
                ("same", "same"),
            ],
        ),
        None,
    );
    assert_eq!(
        listing(root),
        [
            "CASE=case",
            "a=b",
            "b=a",
            "c2=c1",
            "c3=c2",
            "r1=r3",
            "r2=r1",
            "r3=r2",
            "same=same"
        ]
    );
    assert_eq!(status.kind, ActionKind::Rename);
    assert_eq!(client.actions.deed(status.id), Some(Deed::RenameMany));
    assert_eq!(status.arrivals.len(), 8);
    assert_eq!(
        status.arrivals[0],
        arrival(&root.join("a"), &root.join("b"))
    );
    assert_eq!(
        status.arrivals[7],
        arrival(&root.join("case"), &root.join("CASE"))
    );
    let past = client.actions.history();
    assert_eq!(past.len(), 1);
    assert_eq!((past[0].deed, past[0].items), (Deed::RenameMany, 8));
    let undone = client.undo();
    assert_eq!(listing(root), before);
    assert_eq!(undone.arrivals.len(), 8);
    assert!(
        undone
            .arrivals
            .contains(&arrival(&root.join("b"), &root.join("a")))
    );
    assert!(client.actions.history().is_empty());
}

#[test]
fn every_obstacle_is_named_and_nothing_changes() {
    let tmp = Temp::new();
    let root = &tmp.0;
    fill(root, &["a", "b", "c", "d", "e", "f", "outside"]);
    let before = listing(root);
    let client = Client::new();
    let request = many(
        root,
        &[
            ("a", "OUTSIDE"),
            ("b", "twin"),
            ("c", "TWIN"),
            ("d", "com1.txt"),
            ("e", "free"),
            ("missing", "x"),
            ("f", "a/b"),
        ],
    );
    let status = client.finish(client.actions.run(request), None);
    assert_eq!(listing(root), before);
    assert_eq!(status.items_done, 0);
    assert!(status.arrivals.is_empty() && status.results.is_empty());
    let mut reasons = status
        .failures
        .iter()
        .map(|f| (f.path.file_name().unwrap().to_str().unwrap(), f.reason))
        .collect::<Vec<_>>();
    reasons.sort_by_key(|(name, _)| *name);
    assert_eq!(
        reasons,
        [
            ("a", Reason::NameTaken),
            ("b", Reason::NameTaken),
            ("c", Reason::NameTaken),
            ("d", Reason::NameInvalid),
            ("f", Reason::NameInvalid),
            ("missing", Reason::NotFound),
        ]
    );
    assert!(client.actions.history().is_empty());
}

#[test]
fn held_files_are_all_named_before_anything_changes() {
    let tmp = Temp::new();
    let root = &tmp.0;
    fill(root, &["a", "b", "c"]);
    let hold = |name| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(root.join(name))
            .unwrap()
    };
    let held = [hold("a"), hold("c")];
    let client = Client::new();
    let request = || many(root, &[("a", "1"), ("b", "2"), ("c", "3")]);
    let status = client.finish(client.actions.run(request()), None);
    let named = status.failures.iter().map(|f| (&f.path, f.reason));
    let expected = [root.join("a"), root.join("c")];
    assert!(named.eq(expected.iter().map(|path| (path, Reason::InUse))));
    assert_eq!(listing(root), ["a=a", "b=b", "c=c"]);
    drop(held);
    client.success(request(), None);
    assert_eq!(listing(root), ["1=a", "2=b", "3=c"]);
}

#[test]
fn a_name_taken_halfway_takes_everything_back() {
    let tmp = Temp::new();
    let root = tmp.0.clone();
    fill(&root, &["a", "b", "c", "d"]);
    let obstacle = root.join("new d");
    let (tx, rx) = mpsc::channel();
    let place = obstacle.clone();
    // Comes after the check of the names and before the first change.
    let actions = Actions::start(
        move |event| {
            let _ = tx.send(event);
        },
        move |_| fs::write(&place, "late").unwrap(),
        None,
    );
    let client = Client { actions, rx };
    let into = dir(tmp.0.join("copies"));
    let copied = client.success(copy(&root.join("a"), &into), None);
    let before = listing(&root);
    let request = many(
        &root,
        &[("a", "b"), ("b", "a"), ("c", "new c"), ("d", "new d")],
    );
    let status = client.finish(client.actions.run(request), None);
    assert_eq!(status.failures.len(), 1);
    assert_eq!(status.failures[0].path, root.join("d"));
    assert_eq!(status.failures[0].reason, Reason::NameTaken);
    assert_eq!(status.items_done, 0);
    assert!(status.arrivals.is_empty() && status.results.is_empty());
    fs::remove_file(&obstacle).unwrap();
    assert_eq!(listing(&root), before);
    // The versions of older actions are still right.
    assert_eq!(client.actions.history().len(), 1);
    client.finish(client.actions.undo_record(copied.id).unwrap(), None);
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
}

#[test]
fn cancel_halfway_takes_everything_back() {
    let tmp = Temp::new();
    let root = &tmp.0;
    let names = (0..20).map(|i| format!("{i:02}")).collect::<Vec<_>>();
    fill(root, &names.iter().map(String::as_str).collect::<Vec<_>>());
    let before = listing(root);
    let items = (0..20).map(|i| NewName {
        path: root.join(&names[i]),
        name: OsString::from(&names[(i + 1) % 20]),
    });
    let client = Client::new();
    let request = Request::RenameMany {
        items: items.collect(),
    };
    let status = client.finish(client.actions.run_until(request, 7), None);
    assert_eq!(status.state, ActionState::Cancelled);
    assert!(status.failures.is_empty() && status.arrivals.is_empty());
    assert_eq!(listing(root), before);
    assert!(client.actions.history().is_empty());
}

#[test]
fn a_folder_and_its_contents_get_names_together() {
    let tmp = Temp::new();
    let root = &tmp.0;
    dir(root.join(r"plot\day"));
    fill(root, &[r"plot\one", r"plot\day\two"]);
    let before = listing(root);
    let client = Client::new();
    let status = client.success(
        many(
            root,
            &[
                ("plot", "Plot 1"),
                (r"plot\one", "1"),
                (r"plot\day", "night"),
                (r"plot\day\two", "2"),
            ],
        ),
        None,
    );
    assert_eq!(
        listing(root),
        [
            "Plot 1",
            r"Plot 1\1=plot\one",
            r"Plot 1\night",
            r"Plot 1\night\2=plot\day\two"
        ]
    );
    assert!(status.arrivals.contains(&arrival(
        &root.join(r"plot\day\two"),
        &root.join(r"Plot 1\night\2")
    )));
    client.undo();
    assert_eq!(listing(root), before);
}

#[test]
fn long_paths_get_new_names() {
    let tmp = Temp::new();
    let deep = dir(tmp.0.join("k".repeat(120)).join("m".repeat(120)));
    let long = "이".repeat(200);
    fill(&deep, &["a", "b"]);
    let client = Client::new();
    client.success(many(&deep, &[("a", &long), ("b", "a")]), None);
    assert_eq!(listing(&deep), ["a=b", &format!("{long}=a")]);
    client.undo();
    assert_eq!(listing(&deep), ["a=a", "b=b"]);
}
