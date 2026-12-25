use crate::{api::NewName, naming::*};
use std::path::{Path, PathBuf};

fn subject(name: &str) -> Subject {
    Subject {
        path: Path::new(r"C:\photos").join(name),
        folder: false,
        time: 0,
    }
}
fn names(planned: &[Planned]) -> Vec<&str> {
    planned.iter().map(|p| p.name.to_str().unwrap()).collect()
}
fn pattern(pieces: Vec<Piece>) -> Pattern {
    Pattern {
        change: None,
        pieces,
        keep_extension: true,
    }
}

#[test]
fn patterns_count_replace_and_keep_the_extension() {
    let list = ["b.JPG", "a.tar.gz", "README"].map(subject);
    let count = pattern(vec![
        Piece::Text("온실 ".into()),
        Piece::Number {
            first: 9,
            step: 2,
            width: 3,
        },
        Piece::Text("_".into()),
        Piece::Name,
    ]);
    let planned = plan(&list, &count, |_| false);
    assert_eq!(
        names(&planned),
        ["온실 009_b.JPG", "온실 011_a.tar.gz", "온실 013_README"]
    );
    assert!(planned.iter().all(|p| p.problem.is_none() && p.changed()));

    let list = ["Leaf leaf.leaf", "잎 LEAF.txt"].map(subject);
    let any = plan(&list, &Pattern::replace("leaf", "잎", false), |_| false);
    assert_eq!(names(&any), ["잎 잎.leaf", "잎 잎.txt"]);
    let exact = plan(&list, &Pattern::replace("leaf", "잎", true), |_| false);
    assert_eq!(names(&exact), ["Leaf 잎.leaf", "잎 LEAF.txt"]);
    assert!(!exact[1].changed());
    let whole = Pattern {
        keep_extension: false,
        ..Pattern::replace("leaf", "x", true)
    };
    assert_eq!(names(&plan(&list, &whole, |_| false))[0], "Leaf x.x");

    // A dot in the name of a folder does not start an extension.
    let folder = Subject {
        folder: true,
        ..subject("v1.2")
    };
    let suffix = pattern(vec![Piece::Name, Piece::Text(" old".into())]);
    assert_eq!(names(&plan(&[folder], &suffix, |_| false)), ["v1.2 old"]);
}

#[test]
fn dates_come_from_the_file_and_are_left_out_when_unknown() {
    // Noon in UTC on 2026-12-15, far enough from the ends of the month for every time zone.
    let time = 116_444_736_000_000_000 + 1_797_336_000 * 10_000_000;
    let known = Subject {
        time,
        ..subject("a.txt")
    };
    let with = |style| {
        pattern(vec![
            Piece::Date(style),
            Piece::Text(" ".into()),
            Piece::Name,
        ])
    };
    let name = |style| {
        let planned = plan(std::slice::from_ref(&known), &with(style), |_| false);
        planned[0].name.to_str().unwrap().to_owned()
    };
    assert!(name(DateStyle::Day).starts_with("2026-12-1"));
    assert!(name(DateStyle::Compact).starts_with("2026121"));
    assert!(name(DateStyle::MonthDay).starts_with("12-1"));
    assert_eq!(
        name(DateStyle::Minute).len(),
        "2026-12-15 12.00 a.txt".len()
    );
    let unknown = plan(&[subject("a.txt")], &with(DateStyle::Day), |_| false);
    assert_eq!(names(&unknown), [" a.txt"]);
}

#[test]
fn typed_names_count_from_their_own_number() {
    let list = ["a.txt", "b.txt", "c.txt"].map(subject);
    let typed = |name, count| {
        let planned = plan(&list[..count], &Pattern::typed(name, count), |_| false);
        names(&planned).join("|")
    };
    assert_eq!(typed("leaf", 1), "leaf.txt");
    assert_eq!(typed("leaf", 3), "leaf 01.txt|leaf 02.txt|leaf 03.txt");
    assert_eq!(typed("leaf099", 3), "leaf099.txt|leaf100.txt|leaf101.txt");
    assert_eq!(typed("7", 2), "7.txt|8.txt");
    assert_eq!(typed("  ", 2), "a.txt|b.txt");
}

#[test]
fn problems_are_marked_where_they_are() {
    let taken = |path: &Path| path == Path::new(r"C:\photos\there.txt");
    let new = |path: &str, name: &str| NewName {
        path: Path::new(r"C:\photos").join(path),
        name: name.into(),
    };
    let planned = check_names(
        &[
            new("a.txt", "b.txt"),
            new("b.txt", "a.txt"),
            new("c.txt", "THERE.txt"),
            new("d.txt", "there.txt"),
            new("e.txt", "nul.txt"),
            new("f.txt", "what?"),
            new("g.txt", "G.txt"),
            new("h.txt", ""),
        ],
        taken,
    );
    let problems = planned.iter().map(|p| p.problem).collect::<Vec<_>>();
    assert_eq!(
        problems,
        [
            None,
            None,
            Some(Problem::Twice),
            Some(Problem::Twice),
            Some(Problem::Invalid),
            Some(Problem::Invalid),
            None,
            Some(Problem::Invalid),
        ]
    );
    assert_eq!(request(&planned), None);
    let one = check_names(&[new("c.txt", "there.txt")], taken);
    assert_eq!(one[0].problem, Some(Problem::Taken));
    let fine = check_names(&[new("a.txt", "b.txt"), new("x.txt", "x.txt")], taken);
    let Some(crate::api::Request::RenameMany { items }) = request(&fine) else {
        panic!()
    };
    assert_eq!(items, [new("a.txt", "b.txt")]);
    assert_eq!(items[0].path, PathBuf::from(r"C:\photos\a.txt"));
}
