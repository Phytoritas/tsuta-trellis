use super::*;
use model::values;
use std::collections::HashMap;
use tsuta_shell::system::autorun::{Entry, Source};
use tsuta_shell::system::programs::{Group, Member, Usage};
use tsuta_ui::desk::{ROW_HEIGHT, TALL_ROW_HEIGHT};

pub(super) const HEAD: f32 = 50.;
pub(super) const FOOT: f32 = 44.;
pub(super) const CHART: f32 = 84.;
pub(super) const COLUMNS: f32 = 27.;
pub(super) const ROW: f32 = 36.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Tab(Page),
    Close,
    Dial(Metric),
    Column(Metric),
    Group(String),
    CloseWindows(String),
    End(String),
    Confirm(String),
    Cancel,
    Switch(autorun::Key, bool),
    Windows,
}

#[derive(Clone)]
pub(super) enum Face {
    Program { key: String, count: usize, usage: Usage },
    Member(u32, Usage),
    Startup { key: String, source: &'static str, settings: bool, on: bool },
    Action,
    Message,
}

pub(super) struct Item {
    pub action: Option<Act>,
    pub area: Rect,
    pub face: Face,
    pub label: String,
}

impl Item {
    pub fn named(&self, area: Rect) -> Named {
        let mut name = self.label.clone();
        let mut role = Role::Button;
        match &self.face {
            Face::Program { usage, .. } | Face::Member(_, usage) => {
                match &self.face {
                    Face::Program { count, .. } if *count > 1 => name.push_str(&format!(" ({count})")),
                    Face::Member(pid, _) => {
                        name.push_str(&format!(" PID {pid}"));
                        role = Role::Text;
                    }
                    _ => {}
                }
                for (m, value) in Metric::ALL.into_iter().zip(values(usage)) {
                    name.push_str(&format!("  {} {value}", m.name()));
                }
            }
            Face::Startup { source, settings, on, .. } => {
                name.push_str(&format!("  {source}"));
                if *settings {
                    name.push_str(either("  Windows 설정에서 변경", "  Change in Windows Settings"));
                }
                role = Role::Switch(*on);
            }
            Face::Message => role = Role::Text,
            _ => {}
        }
        Named { area, name, role }
    }
}

#[derive(Default)]
pub(super) struct Layout {
    pub items: Vec<Item>,
    pub height: f32,
    width: f32,
}

impl Layout {
    fn row(&mut self, action: Option<Act>, face: Face, label: String, h: f32) {
        self.items.push(Item { action, area: Rect::new(8., self.height, self.width - 16., h), face, label });
        self.height += h;
    }
    fn note(&mut self, label: &str, h: f32) {
        self.row(None, Face::Message, label.into(), h);
    }
    fn actions(&mut self, key: &str, confirm: bool) {
        let pair = if confirm {
            [(Act::Cancel, either("취소", "Cancel")), (Act::Confirm(key.into()), either("강제 종료 확인", "Confirm end"))]
        } else {
            [
                (Act::CloseWindows(key.into()), either("창 닫기", "Close windows")),
                (Act::End(key.into()), either("강제 종료", "End task")),
            ]
        };
        let width = (self.width - 38.) / 2.;
        for (index, (action, label)) in pair.into_iter().enumerate() {
            let area = Rect::new(16. + index as f32 * (width + 6.), self.height + 2., width, ROW_HEIGHT);
            self.items.push(Item { action: Some(action), area, face: Face::Action, label: label.into() });
        }
        self.height += TALL_ROW_HEIGHT;
    }

    fn member(&mut self, m: &Member) {
        self.row(None, Face::Member(m.id.pid, m.usage.clone()), m.image.to_string(), ROW_HEIGHT);
    }

    fn group(&mut self, pane: &Pane, state: &State, key: &str, group: Option<&Group>) {
        if let Some(g) = group {
            let name = state
                .app(key)
                .map(|a| &a.name)
                .or_else(|| state.programs.names.get(key))
                .filter(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| {
                    let short = g.program.short_name();
                    if short.is_empty() { g.members.first().map(|m| m.image.to_string()).unwrap_or_default() } else { short }
                });
            self.row(
                Some(Act::Group(key.into())),
                Face::Program { key: key.into(), count: g.members.len(), usage: g.usage.clone() },
                name,
                ROW,
            );
        } else {
            self.note(either("종료됨", "Ended"), ROW);
        }
        if let Some(expanded) = pane.expanded.as_ref().filter(|e| e.key == key) {
            if let Some(g) = group
                && !g.protected()
            {
                self.actions(key, pane.confirm.is_some());
                if pane.confirm.is_some() {
                    self.note(either("저장하지 않은 내용은 사라질 수 있어요", "Unsaved changes may be lost"), 26.);
                }
            } else {
                self.note(
                    if group.is_some() { either("Windows에서 보호하는 프로그램", "Protected program") } else { "" },
                    TALL_ROW_HEIGHT,
                );
            }
            let members: HashMap<_, _> = group.into_iter().flat_map(|g| &g.members).map(|m| (m.id, m)).collect();
            for id in &expanded.members {
                if let Some(m) = members.get(id) {
                    self.member(m);
                } else {
                    self.note(either("종료됨", "Ended"), ROW_HEIGHT);
                }
            }
        }
    }

    fn entry(&mut self, entry: &Entry) {
        let source = match (entry.key.source, entry.key.machine) {
            (Source::Package, _) => either("패키지 앱", "Packaged app"),
            (Source::Folder, true) => either("시작 폴더 · 모든 사용자", "Startup folder · All users"),
            (Source::Folder, false) => either("시작 폴더", "Startup folder"),
            (_, true) => either("모든 사용자", "All users"),
            _ => either("내 계정", "My account"),
        };
        let face = Face::Startup { key: entry.program.key.clone(), source, settings: entry.settings, on: entry.on };
        self.row(Some(Act::Switch(entry.key.clone(), !entry.on)), face, entry.label.clone(), 48.);
    }

    pub fn build(pane: &Pane, state: &State, width: f32) -> Self {
        let mut list = Layout { width, height: 4., ..Default::default() };
        let data = &state.programs;
        let ready = match pane.page {
            Page::Running => {
                let groups: HashMap<_, _> = data.running.iter().flatten().map(|g| (g.program.key.as_str(), g)).collect();
                for key in &pane.order.keys {
                    list.group(pane, state, key, groups.get(key.as_str()).copied());
                }
                data.running.is_some()
            }
            Page::Startup => {
                for entry in data.startup.iter().flatten() {
                    list.entry(entry);
                }
                data.startup.is_some()
            }
        };
        if list.items.is_empty() {
            let message = if data.failed {
                either("목록을 읽지 못했어요", "Could not read the list")
            } else if !ready {
                either("프로그램을 확인하고 있어요", "Checking programs…")
            } else if pane.page == Page::Running {
                either("실행 중인 프로그램이 없어요", "No running programs")
            } else {
                either("시작 프로그램이 없어요", "No startup programs")
            };
            list.note(message, 84.);
        }
        list.height += 4.;
        list
    }
}
