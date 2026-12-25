//! 두고 간 책상 and 오늘의 덩굴. Desks that were put away, and the day as pieces of work.
//!
//! Still to be drawn, this is a pane with its name.

use crate::panel::*;
use crate::parts::{self, SHADOW, bold};
use crate::state::{DayView, State, Used, Work};
use crate::words;
use std::time::Duration;
use tsuta_shell::windows::Program;
use tsuta_shell::workspace::day::{self, Span};
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::geometry::Rect;
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

/// Two pieces of work with less time between them are one, and shorter ones are left out.
const CLOSE: u64 = 5 * 60;
const SHORTEST: u64 = 3 * 60;
const LANES: usize = 3;

/// Reads a day out of the record. Every program is a lane so far, the busiest ones first. Runs on a worker.
pub fn day_view(spans: &[Span], midnight: u64) -> DayView {
    let mut joined: Vec<Span> = Vec::new();
    for span in spans {
        match joined.last_mut() {
            Some(last) if last.program == span.program && span.from.saturating_sub(last.to) < CLOSE => last.to = span.to,
            _ => joined.push(span.clone()),
        }
    }
    joined.retain(|span| span.seconds() >= SHORTEST);
    let mut lanes: Vec<(String, u64)> = Vec::new();
    for span in &joined {
        match lanes.iter_mut().find(|lane| lane.0 == span.program) {
            Some(lane) => lane.1 += span.seconds(),
            None => lanes.push((span.program.clone(), span.seconds())),
        }
    }
    lanes.sort_by_key(|lane| std::cmp::Reverse(lane.1));
    lanes.truncate(LANES);
    let hour = |time: u64| time.saturating_sub(midnight) as f32 / 3600.0;
    let work = |span: &Span| {
        let lane = lanes.iter().position(|lane| lane.0 == span.program)?;
        let entry = |one: day::Used| Used {
            name: one.title,
            path: None,
            app: one.program.to_lowercase(),
            minutes: (one.seconds / 60) as u32,
        };
        Some(Work {
            lane,
            from: hour(span.from),
            to: hour(span.to),
            app: span.program.to_lowercase(),
            label: span.title.clone(),
            sentence: span.title.clone(),
            used: day::used(spans, span.from, span.to).into_iter().map(entry).filter(|used| used.minutes > 0).collect(),
        })
    };
    let works = joined.iter().filter_map(work).collect();
    let name = |(program, _): &(String, u64)| Program::new(Some(program.into()), None).short_name();
    DayView { lanes: lanes.iter().map(name).collect(), works }
}

#[derive(Default)]
pub struct Resume {}

impl Panel for Resume {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        room.free().centered(480.0, 200.0).inset(-SHADOW, -SHADOW)
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        cx.stage.all.fade_to(1.0, Motion::new(140, Curve::EVEN));
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        cx.stage.all.fade_to(0.0, Motion::new(100, Curve::EVEN));
        Duration::from_millis(100)
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        canvas.text(words::resume(), parts::inner(view.area), bold(18.0).aligned(Align::Center), view.desk.ink);
    }
}
