//! Offscreen examples for capture_win. All icons come from the demo.

use super::*;
use crate::state::{Open, State};
use tsuta_shell::windows::Program;
use tsuta_shell::windows::jumps::{Action, Group, Jump};

pub(crate) fn sample(state: &State, which: &str) -> Menu {
    let Some(mut app) = state.app("edge").cloned() else { return Menu::default() };
    let path = PathBuf::from(r"C:\Tools\Browser.exe");
    app.program = Some(Arc::new(Program::new(Some(path.clone()), None)));
    if which == "empty" {
        app.windows.clear();
        return menu(&app);
    }
    let doc = |group, name: &str| Jump { group, name: name.into(), action: Action::File(name.into()) };
    let mut rows = vec![
        doc(Group::Pinned, either("겨울 온실 배치도.pdf", "Winter greenhouse.pdf")),
        doc(Group::Recent, either("작물별 관찰 기록.pdf", "Field notes.pdf")),
        doc(Group::Recent, either("다음 주 세미나.pdf", "Next week’s seminar.pdf")),
    ];
    if which == "crowded" {
        for n in 1..=5 {
            let name = format!(
                "{} {n}.pdf",
                either(
                    "토마토 재배 환경과 생육 변화에 관한 온실별 월간 관찰 보고서",
                    "Monthly reports on tomato growth and greenhouse climate"
                )
            );
            rows.push(doc(Group::Recent, &name));
        }
        for n in 1..=9 {
            app.windows
                .push(Open { title: format!("{} {n}", either("겨울 온실 사진첩", "Winter photos")), ..Open::default() });
        }
    }
    for label in [either("새 탭", "New tab"), either("새 InPrivate 창", "New InPrivate window")] {
        rows.push(Jump {
            name: label.into(),
            group: Group::Tasks,
            action: Action::Task(Start::from(Target::File(path.clone()))),
        });
    }
    let (mut extra, paths) = jumps::entries(&app.key, app.icon.clone(), rows);
    for (index, _) in paths {
        extra[index].icon = Some(Icon::Pdf);
    }
    Menu { items: jumps::combine(&extra, &menu(&app).items) }
}
