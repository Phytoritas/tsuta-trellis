use super::*;
use crate::state::Open;
use trellis_words::Language;
use tsuta_shell::windows::Program;
use tsuta_shell::windows::jumps::{Action, Group, Jump, LIMIT};

fn editor() -> App {
    let program = Program::new(Some(r"C:\Tools\Editor.exe".into()), None);
    App { key: program.key.clone(), name: "Editor".into(), program: Some(Arc::new(program)), ..App::default() }
}

#[test]
fn only_open_windows_can_be_closed_or_ended_and_ending_must_be_confirmed() {
    let _turn = words::speak(Language::Korean);
    let mut app = editor();
    let choices = menu(&app);
    let commands = |menu: Menu| menu.items.into_iter().filter_map(|item| item.command).collect::<Vec<_>>();
    assert!(matches!(
        &commands(choices)[..],
        [Command::NewWindow(_), Command::App(Wish::Administrator(_)), Command::OpenFolderOf(_), Command::Pin(_)]
    ));
    app.pin = Some(1);
    app.windows.push(Open { id: WindowId(5), process: 23, ..Open::default() });
    let items = commands(menu(&app));
    assert!(matches!(items[3..], [Command::Unpin(_), Command::CloseWindow(WindowId(5)), Command::Menu(_)]));
    app.windows.push(Open { id: WindowId(6), process: 34, ..Open::default() });
    let items = commands(menu(&app));
    assert!(matches!(
        &items[..],
        [
            Command::Bring(WindowId(5)),
            Command::Bring(WindowId(6)),
            Command::NewWindow(_),
            Command::App(Wish::Administrator(_)),
            Command::OpenFolderOf(_),
            Command::Unpin(_),
            Command::CloseApp(_),
            Command::Menu(_)
        ]
    ));
    let Some(Command::Menu(confirm)) = items.last() else { panic!() };
    assert!(confirm.items[0].command.is_none());
    assert!(
        matches!(&confirm.items[1].command, Some(Command::App(Wish::End { owners, .. })) if owners == &[(WindowId(5), 23), (WindowId(6), 34)])
    );
}

#[test]
fn a_long_list_ends_with_all_the_usual_actions() {
    let _turn = words::speak(Language::Korean);
    let app = editor();
    let rows = (0..30)
        .map(|i| Jump {
            name: format!("{i}.txt"),
            group: if i == 0 { Group::Pinned } else { Group::Recent },
            action: Action::File(PathBuf::from(format!(r"C:\{i}.txt"))),
        })
        .collect();
    let (extra, paths) = jumps::entries(&app.key, None, rows);
    let base = menu(&app);
    let items = jumps::combine(&extra, &base.items);
    assert_eq!(paths.len(), LIMIT);
    assert_eq!(items.len(), LIMIT + 2 + base.items.len());
    assert_eq!(items[0].text, "고정한 항목");
    assert_eq!(items[2].text, "최근 항목");
    assert!(matches!(&items[1].command,
        Some(Command::App(Wish::Open { key, dropped: false, paths })) if key == &app.key && paths[0] == std::path::Path::new(r"C:\0.txt")));
    assert!(items[extra.len()].apart);
    assert!(matches!(&items[extra.len()].command, Some(Command::NewWindow(_))));
    assert!(matches!(&items.last().unwrap().command, Some(Command::Pin(_))));
}

#[test]
fn capture_modes_and_text_are_distinct() {
    let _turn = words::speak(Language::Korean);
    let menu = capture_menu();
    let requests = menu
        .items
        .iter()
        .filter_map(|item| match item.command {
            Some(Command::App(Wish::Capture(mode))) => Some(unsafe { mode.address().to_string().unwrap() }),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(requests.len(), 4);
    assert!(requests[0].starts_with("ms-screenclip://capture/image?rectangle&"));
    assert!(requests[1].starts_with("ms-screenclip://capture/image?window&"));
    assert!(requests[2].contains("rectangle&enabledModes=FullscreenSnip"));
    assert!(requests[3].starts_with("ms-screenclip://capture/video?"));
    assert!(matches!(&menu.items[4].command, Some(Command::ReadScreen)));
}
