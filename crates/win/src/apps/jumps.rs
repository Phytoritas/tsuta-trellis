//! A menu opens with the ordinary choices. Files and tasks follow in one
//! batch, then their icons. A late answer belongs only to its own opening.

use super::Wish;
use crate::menu::{Item, Menu};
use crate::panel::Cx;
use crate::state::Command;
use crate::words::either;
use std::any::Any;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use trellis_files::api::Picture;
use tsuta_shell::system::drives;
use tsuta_shell::windows::jumps::{self, Action, Group, Jump};
use tsuta_ui::icons::Icon;

#[derive(Default)]
pub(crate) struct Rows {
    visit: Arc<()>,
    extra: Vec<Item>,
}

enum Answer {
    List(Weak<()>, String, Vec<Jump>),
    Icons(Weak<()>, Vec<(usize, Arc<Picture>)>),
    Devices(Weak<()>, Vec<drives::Device>),
}

impl Rows {
    pub(crate) fn opened(&mut self, cx: &mut Cx) {
        if !self.extra.is_empty() {
            // Another menu can replace this one without a closing animation.
            cx.orders.place_again();
        }
        *self = Self::default();
        if cx.state.starts.is_none() {
            return;
        }
        if crate::drives::asks(&cx.state.menu) {
            let visit = Arc::downgrade(&self.visit);
            cx.orders.work(move || Answer::Devices(visit, drives::devices()));
            return;
        }
        let key = cx.state.menu.items.iter().find_map(|item| match item.command.as_ref()? {
            Command::NewWindow(key) => Some(key.clone()),
            _ => None,
        });
        let Some(key) = key else { return };
        let Some(program) = cx.state.app(&key).and_then(|app| app.program.clone()) else { return };
        let visit = Arc::downgrade(&self.visit);
        cx.orders.work(move || {
            let rows = if visit.strong_count() == 0 { Vec::new() } else { jumps::list(&program) };
            Answer::List(visit, key, rows)
        });
    }

    pub(crate) fn finished(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) -> usize {
        let Ok(answer) = result.downcast::<Answer>() else { return 0 };
        let mut added = 0;
        match *answer {
            Answer::List(visit, key, rows) if visit.upgrade().is_some() && !rows.is_empty() => {
                let Some(app) = cx.state.app(&key) else { return 0 };
                let paths;
                (self.extra, paths) = entries(&key, app.icon.clone(), rows);
                added = self.extra.len();
                if !paths.is_empty() {
                    let side = (16.0 * cx.scale).ceil() as u32;
                    cx.orders.work(move || {
                        let paths = paths.into_iter().take_while(|_| visit.strong_count() != 0);
                        let icons = jumps::file_icons(paths, side)
                            .into_iter()
                            .map(|(index, icon)| (index, crate::engines::shared(&icon)))
                            .collect();
                        Answer::Icons(visit, icons)
                    });
                }
            }
            Answer::Icons(visit, icons) if visit.upgrade().is_some() => {
                for (index, icon) in icons {
                    if let Some(item) = self.extra.get_mut(index) {
                        item.picture = Some(icon);
                    }
                }
            }
            Answer::Devices(visit, devices) if visit.upgrade().is_some() => {
                self.extra = crate::drives::entries(devices);
                added = self.extra.len();
            }
            _ => return 0,
        }
        cx.orders.place_again();
        cx.orders.repaint();
        added
    }

    pub(crate) fn menu(&self, base: &Menu) -> Vec<Item> {
        combine(&self.extra, &base.items)
    }
}

pub(super) fn combine(extra: &[Item], base: &[Item]) -> Vec<Item> {
    let mut items = extra.to_vec();
    items.extend_from_slice(base);
    if !extra.is_empty()
        && let Some(item) = items.get_mut(extra.len())
    {
        item.apart = true;
    }
    items
}

type IconPaths = Vec<(usize, PathBuf)>;

pub(super) fn entries(key: &str, app_icon: Option<Arc<Picture>>, rows: Vec<Jump>) -> (Vec<Item>, IconPaths) {
    let mut items = Vec::new();
    let mut paths = Vec::new();
    let mut before = None;
    for row in rows.into_iter().take(jumps::LIMIT) {
        if before.as_ref() != Some(&row.group) {
            let title = match &row.group {
                Group::Pinned => either("고정한 항목", "Pinned"),
                Group::Recent => either("최근 항목", "Recent"),
                Group::Category(name) => name,
                Group::Tasks => either("작업", "Tasks"),
            };
            let note = Item::note(title);
            items.push(if items.is_empty() { note } else { note.apart() });
            before = Some(row.group);
        }
        let mut item = match row.action {
            Action::File(path) => {
                paths.push((items.len(), path.clone()));
                let open = Wish::Open { key: key.into(), paths: Arc::from([path]), dropped: false };
                Item::new(row.name, Some(Icon::Document), Command::App(open))
            }
            Action::Task(start) => {
                let mut item = Item::new(row.name, Some(Icon::App), Command::App(Wish::Task(start)));
                item.picture = app_icon.clone();
                item
            }
        };
        item.text = item.text.trim().to_owned();
        items.push(item);
    }
    (items, paths)
}
