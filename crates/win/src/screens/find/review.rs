//! Destructive actions stay beside the chosen result until a fresh press confirms that exact choice.
use super::{Cx, Find, Row, rows};
use crate::deeds;
use crate::session::Action;
use crate::state::{Command, State};
use crate::words::{self, either};
use std::sync::Arc;
use tsuta_shell::WindowId;
use tsuta_shell::session::{Bin, Closing};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    key: String,
    windows: Vec<(WindowId, u32)>,
}

impl Program {
    pub fn title(&self) -> String {
        if words::is_korean() { format!("{} 끝내기", self.name) } else { format!("End {}", self.name) }
    }

    pub fn count(&self) -> String {
        words::windows(self.windows.len())
    }
}

/// Only match an explicit verb and the name of an application with a real window.
pub fn programs(text: &str, state: &State) -> Option<Vec<Row>> {
    let text = text.trim();
    let query = text
        .strip_suffix(" 끝내기")
        .or_else(|| text.strip_suffix(" 종료"))
        .or_else(|| text.get(..5).filter(|s| s.eq_ignore_ascii_case("kill ")).map(|_| &text[5..]))
        .or_else(|| text.get(..4).filter(|s| s.eq_ignore_ascii_case("end ")).map(|_| &text[4..]))?;
    let query = query.trim().to_lowercase();
    let query = query.strip_suffix(".exe").unwrap_or(&query);
    if query.is_empty() || query == "시스템" || query == "tsuta win" {
        return None;
    }
    let mut matches: Vec<Program> = Vec::new();
    let fits = |name: &str| name.to_lowercase().contains(query);
    if state.session.real {
        for entry in &state.session.windows {
            if entry.process == 0 || entry.process == std::process::id() {
                continue;
            }
            let program = &entry.program;
            let app = state
                .apps
                .iter()
                .find(|app| app.key == program.key || app.windows.iter().any(|window| window.id == entry.window));
            let short = program.short_name();
            let name = app.map_or(short.as_str(), |app| &app.name);
            let notepad = short.eq_ignore_ascii_case("notepad") && fits("메모장");
            if !(fits(name) || fits(&short) || notepad) {
                continue;
            }
            let window = (entry.window, entry.process);
            if let Some(one) = matches.iter_mut().find(|one| one.key == program.key) {
                one.windows.push(window);
            } else {
                matches.push(Program { name: name.to_owned(), key: program.key.clone(), windows: vec![window] });
            }
        }
    } else {
        for app in state.apps.iter().filter(|app| !app.windows.is_empty() && (fits(&app.name) || fits(&app.key))) {
            matches.push(Program {
                name: app.name.clone(),
                key: app.key.clone(),
                windows: app.windows.iter().map(|one| (one.id, 0)).collect(),
            });
        }
    }
    if matches.is_empty() {
        return Some(vec![Row::Nothing(
            either("열린 프로그램이 없어요", "No matching program is open"),
            either("열린 창이 있는 프로그램 이름을 적어 주세요", "Enter the name of a program with an open window"),
        )]);
    }
    matches.sort_by_key(|one| (!one.name.eq_ignore_ascii_case(query), one.name.to_lowercase()));
    Some(matches.into_iter().map(Row::End).collect())
}

#[derive(Default)]
pub(super) struct Review {
    row: Option<Row>,
    /// Results of a previous visit to the same row are no longer relevant.
    visit: Arc<()>,
    step: Step,
}

#[derive(Default)]
enum Step {
    #[default]
    Ready,
    Power(String),
    Reading(bool),
    Bin(Bin, bool),
    Asking,
    Asked(Vec<Closing>),
    Ending,
    Ended,
    Failed,
}

pub(super) struct Report(Arc<()>, Step);

impl Review {
    pub fn active(&self) -> bool {
        matches!(
            self.step,
            Step::Power(_) | Step::Reading(true) | Step::Bin(_, true) | Step::Asking | Step::Asked(_) | Step::Ending
        )
    }

    pub fn button(&self) -> Option<&'static str> {
        match &self.step {
            Step::Power(_) => Some(either("확인", "Confirm")),
            Step::Reading(_) | Step::Asking | Step::Ending | Step::Ended | Step::Failed => None,
            Step::Bin(bin, _) if bin.items == 0 => None,
            Step::Bin(_, true) => Some(either("영구 삭제", "Delete permanently")),
            Step::Bin(_, false) => Some(either("비우기", "Empty")),
            Step::Asked(_) => Some(either("강제 종료", "Force quit")),
            Step::Ready => Some(either("창 닫기", "Close windows")),
        }
    }

    /// The line below the name, also read aloud.
    pub fn about(&self) -> Option<String> {
        Some(match &self.step {
            Step::Ready => return None,
            Step::Power(question) => format!("{question}  ·  {}", either("계속할까요?", "Continue?")),
            Step::Reading(_) => either("휴지통을 확인하고 있어요", "Checking the Recycle Bin").into(),
            Step::Bin(bin, _) if bin.items == 0 => either("휴지통이 비어 있어요", "The Recycle Bin is empty").into(),
            Step::Bin(bin, asking) => {
                let count = rows::grouped(bin.items as usize);
                let items = if words::is_korean() {
                    format!("{count}개")
                } else if bin.items == 1 {
                    "1 item".into()
                } else {
                    format!("{count} items")
                };
                let note = if *asking { either("  ·  영구 삭제할까요?", "  ·  Delete permanently?") } else { "" };
                format!("{items}  ·  {}{note}", rows::size(bin.bytes))
            }
            Step::Asking => either("창을 닫아 달라고 요청했어요", "Asking the windows to close").into(),
            Step::Asked(_) => {
                either("강제 종료하면 저장하지 않은 내용이 사라져요", "Force quitting discards unsaved work").into()
            }
            Step::Ending => either("종료하고 있어요", "Ending the program").into(),
            Step::Ended => either("종료했어요", "Program ended").into(),
            Step::Failed => either("Windows에서 실행하지 못했어요", "Windows could not do that").into(),
        })
    }

    fn run(&self, cx: &mut Cx, job: impl FnOnce() -> Step + Send + 'static) {
        let visit = self.visit.clone();
        cx.orders.work(move || Report(visit, job()));
    }
}

impl Find {
    pub(in crate::screens) fn confirming(&self) -> bool {
        self.review.active()
    }

    pub(super) fn watch_choice(&mut self, cx: &mut Cx) {
        let row = self.row().filter(|row| matches!(row, Row::Deed(_) | Row::End(_)));
        if row == self.review.row.as_ref() {
            return;
        }
        // Some of the windows may already have closed after the first request. Keep the
        // question only while every remaining window belongs to that same request.
        if let (Some(Row::End(before)), Some(Row::End(now))) = (&self.review.row, row)
            && matches!(self.review.step, Step::Asking | Step::Asked(_) | Step::Ending)
            && before.key == now.key
            && now.windows.iter().all(|window| before.windows.contains(window))
        {
            self.review.row = row.cloned();
            return;
        }
        let bin = matches!(row, Some(Row::Deed(id)) if matches!(deeds::windows::deed(*id).map(|d| d.command), Some(Command::System(Action::EmptyBin))));
        self.review = Review { row: row.cloned(), ..Default::default() };
        if bin {
            if cx.state.session.real && cx.state.starts.is_some() {
                self.review.step = Step::Reading(false);
                self.review.run(cx, || Bin::read().map_or(Step::Failed, |bin| Step::Bin(bin, false)));
            } else {
                self.review.step = Step::Bin(cx.state.session.sample_bin.unwrap_or_default(), false);
            }
        }
    }

    pub(super) fn reviewed(&mut self, report: Report, cx: &mut Cx) {
        if !Arc::ptr_eq(&self.review.visit, &report.0) {
            return;
        }
        let next = match report.1 {
            Step::Bin(bin, _) if matches!(self.review.step, Step::Reading(true)) => Step::Bin(bin, true),
            other => other,
        };
        self.review.step = next;
        cx.orders.repaint_area(self.places.side);
    }

    pub(super) fn system(&mut self, action: Action, cx: &mut Cx) {
        if !action.available(cx.state) {
            self.review.step = Step::Failed;
        } else if action == Action::EmptyBin {
            match &mut self.review.step {
                Step::Reading(pressed) => *pressed = true,
                Step::Bin(bin, true) if bin.items > 0 => {
                    cx.send(Command::EmptyBin(*bin));
                    cx.orders.close();
                }
                Step::Bin(bin, asking) if bin.items > 0 => *asking = true,
                _ => {}
            }
        } else if let Some(question) = action.question(cx.state)
            && !matches!(&self.review.step, Step::Power(previous) if *previous == question)
        {
            self.review.step = Step::Power(question);
        } else {
            cx.send(Command::System(action));
            cx.orders.close();
        }
        cx.orders.repaint_area(self.places.side);
    }

    pub(super) fn end(&mut self, program: Program, cx: &mut Cx) {
        let real = cx.state.session.real && cx.state.starts.is_some();
        match &mut self.review.step {
            Step::Ready if real => {
                self.review.step = Step::Asking;
                self.review.run(cx, move || Closing::ask(&program.windows).map_or(Step::Failed, Step::Asked));
            }
            Step::Ready => self.review.step = Step::Asked(Vec::new()),
            Step::Asked(asked) if real => {
                let asked = std::mem::take(asked);
                self.review.step = Step::Ending;
                self.review.run(cx, move || {
                    if asked.into_iter().try_for_each(Closing::end).is_ok() { Step::Ended } else { Step::Failed }
                });
            }
            Step::Asked(_) => self.review.step = Step::Ended,
            _ => return,
        }
        cx.orders.repaint_area(self.places.side);
    }
}
