//! A quiet view of the prompt at the head of the queue.
use crate::{
    moments::Moment,
    panel::*,
    parts,
    state::{Command, State, What},
    words,
};
use tsuta_shell::workspace::link::WorkState;
use tsuta_ui::{canvas::Canvas, geometry::Rect};

#[derive(Default)]
pub struct Moments {
    buttons: Vec<(Rect, Command)>,
}

impl Panel for Moments {
    fn manners(&self) -> Manners {
        Manners::QUIET
    }
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        parts::around(room.beside_bar(410.0, 228.0, 8.0))
    }
    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }
    fn opened(&mut self, cx: &mut Cx) {
        cx.orders.repaint();
    }
    fn changed(&mut self, what: What, cx: &mut Cx) {
        if what == What::Moments {
            cx.orders.repaint();
        }
    }
    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        self.buttons.clear();
        parts::floating(canvas, view);
        let pane = parts::inner(view.area).inset(14.0, 10.0);
        let line = |y| Rect::new(pane.x, pane.y + y, pane.w - 28.0, 28.0);
        let state = &view.state.moments;
        let mut button = |canvas: &mut Canvas, area: Rect, label: &str, command| {
            canvas.text(label, area, parts::strong(), view.desk.accent);
            self.buttons.push((area, command));
        };
        button(canvas, Rect::new(pane.right() - 24.0, pane.y, 24.0, 28.0), "×", Command::DismissMoment);
        let ink = view.desk.ink;
        match state.front() {
            Some(Moment::Download { file, folder }) => {
                canvas.text(words::received(), line(0.0), parts::strong(), ink);
                canvas.text(&file.path.to_string_lossy(), line(36.0), parts::text(13.5), ink);
                if let Some(path) = folder {
                    canvas.text(&path.to_string_lossy(), line(70.0), parts::text(13.5), ink);
                }
                button(
                    canvas,
                    line(140.0),
                    if folder.is_some() {
                        words::either("옮기기", "Move")
                    } else {
                        words::either("폴더 선택", "Choose folder")
                    },
                    Command::MoveDownload { path: file.path.clone(), into: folder.clone() },
                );
            }
            Some(Moment::Work(id)) => {
                if let Some(r) = state.work(*id) {
                    canvas.text(&r.work.title, line(0.0), parts::strong(), ink);
                    canvas.text(&r.work.text, line(36.0), parts::text(13.5), ink);
                    canvas.text(
                        &format!("{} / {}    {} B/s", r.work.done, r.work.total, r.work.bytes_per_second),
                        line(70.0),
                        parts::text(13.5),
                        ink,
                    );
                    let hold = r.work.state != WorkState::Held;
                    button(
                        canvas,
                        line(140.0),
                        if hold { words::hold_work() } else { words::continue_work() },
                        Command::HoldWork(*id, hold),
                    );
                }
            }
            Some(Moment::Reading(text)) => {
                canvas.text(words::read_screen(), line(0.0), parts::strong(), ink);
                if text.is_empty() {
                    canvas.text(words::no_letters(), line(36.0), parts::text(13.5), ink);
                } else {
                    for (i, row) in text.lines().take(4).enumerate() {
                        canvas.text(row, line(32.0 + i as f32 * 26.0), parts::text(13.5), ink);
                    }
                    button(canvas, line(160.0), words::either("복사", "Copy"), Command::CopyText(text.clone()));
                }
            }
            _ => {
                canvas.text(words::recent_deeds(), line(0.0), parts::strong(), ink);
                for (i, (id, d)) in state.deeds.iter().take(4).enumerate() {
                    button(
                        canvas,
                        line(36.0 + i as f32 * 38.0),
                        &format!("{}   {}", d.title, words::take_back()),
                        Command::UndoDeed(*id),
                    );
                }
            }
        }
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        if let Pointer::Up(at, Button::Left) = pointer
            && let Some((_, command)) = self.buttons.iter().find(|(area, _)| area.contains(at))
        {
            cx.send(command.clone());
        }
    }
}
