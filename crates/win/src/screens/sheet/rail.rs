//! The rail at the left. It stays where it is while the parts beside it change.

use super::layout::*;
use super::pen;
use super::places::{Section, Spot, Zone};
use super::{Sheet, desks, plans};
use crate::panel::View;
use crate::parts;
use crate::words::{self, either};
use tsuta_shell::system::network::Reach;
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;

impl Section {
    pub(super) fn name(self) -> &'static str {
        match self {
            Section::Glance => either("지금 한눈에", "At a glance"),
            Section::Clips => words::clipboard(),
            Section::Notes => words::notes(),
            Section::Plans => either("일정", "Plans"),
            Section::Desks => words::resume(),
            Section::Scenery => words::sound(),
            Section::Sky => words::weather(),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Section::Glance => Icon::Home,
            Section::Clips => Icon::Clipboard,
            Section::Notes => Icon::Edit,
            Section::Plans => Icon::Calendar,
            Section::Desks => Icon::Flow,
            Section::Scenery => Icon::Waves,
            Section::Sky => Icon::Cloud,
        }
    }
}

impl Sheet {
    fn gear(&self) -> Rect {
        let pane = self.frame.pane;
        Rect::new(pane.x + 28.0, pane.bottom() - FOOT, 0.0, 0.0).centered(28.0, 28.0)
    }

    pub(super) fn lay_rail(&mut self, _: &mut Canvas, _: &View) {
        for section in &Section::ALL[..6] {
            self.put(Zone::Rail, Spot::Rail(*section), self.frame.rail_row(section.index()));
        }
        self.put(Zone::Rail, Spot::Rail(Section::Sky), self.frame.rail_sky());
        self.put(Zone::Rail, Spot::Gear, self.gear());
        self.put(Zone::Rail, Spot::Power, self.gear().moved(36.0, 0.0));
    }

    fn rail_note(&self, section: Section, view: &View) -> String {
        let state = view.state;
        let count = |count: usize| if count == 0 { String::new() } else { count.to_string() };
        match section {
            Section::Glance => String::new(),
            Section::Clips => count(state.clips.len()),
            Section::Notes => count(state.notes.left()),
            Section::Plans => plans::next_plan(state).map_or(String::new(), |plan| plans::when(plan, state.now.date)),
            Section::Desks => count(state.desks.len()),
            Section::Scenery if state.scenery.playing => state.scenery.scene.name().to_owned(),
            Section::Scenery => desks::rests().to_owned(),
            Section::Sky => state.weather.as_ref().map_or(String::new(), |weather| format!("{}°", weather.now.degrees)),
        }
    }

    fn rail_label(&self, canvas: &mut Canvas, view: &View, y: f32, words: &str) {
        let area = Rect::new(self.frame.pane.x + 20.0, y, self.frame.rail - 40.0, HEAD);
        canvas.text(words, area, Style::new(11.5, Weight::Bold), view.desk.ink_faint);
    }

    pub(super) fn paint_rail_rows(&self, canvas: &mut Canvas, view: &View) {
        let desk = view.desk;
        self.rail_label(canvas, view, self.frame.pane.y + FIRST, either("둘러보기", "Browse"));
        let sky = (!self.frame.has_sky()).then_some(Section::Sky);
        for section in Section::ALL[..6].iter().copied().chain(sky) {
            let row = self.frame.rail_row(section.index());
            let on = section == self.section;
            let center = Point { x: row.x + 18.0, y: row.center().y };
            let side = if section == Section::Glance { 19.0 } else { 16.0 };
            pen::sign(canvas, section.icon(), center, side, if on { desk.accent.mix(desk.ink, 0.3) } else { desk.ink });
            let inside = Rect::new(row.x + 35.0, row.y, row.w - 45.0, row.h);
            let note = self.rail_note(section, view);
            let style = if on { parts::strong() } else { pen::body(view) };
            // The name comes first. A note that does not fit beside it is left out.
            let room = inside.w - canvas.width(section.name(), style) - 6.0;
            if canvas.width(&note, pen::small(view)) <= room {
                pen::ending(canvas, &note, inside, pen::small(view), desk.ink_soft);
            }
            pen::label(canvas, section.name(), Rect { w: inside.w + 5.0, ..inside }, style, desk.ink);
        }
        self.paint_rail_ring(canvas, view);
    }

    pub(super) fn paint_rail_sky(&self, canvas: &mut Canvas, view: &View) {
        if self.frame.has_sky() {
            self.rail_label(canvas, view, self.frame.second(), words::weather());
            self.paint_short_sky(canvas, view);
        }
        pen::sign(canvas, Icon::Gear, self.gear().center(), 18.0, view.desk.ink);
        pen::sign(canvas, Icon::Power, self.gear().moved(36.0, 0.0).center(), 17.0, view.desk.ink);
        self.paint_rail_ring(canvas, view);
    }

    fn paint_rail_ring(&self, canvas: &mut Canvas, view: &View) {
        let marked = self.focus.as_ref().filter(|_| self.by_keys).and_then(|spot| self.place_of(spot));
        if let Some(place) = marked.filter(|place| place.zone == Zone::Rail) {
            canvas.outline(place.area, 8.0, RING, view.desk.accent);
        }
    }

    fn paint_short_sky(&self, canvas: &mut Canvas, view: &View) {
        let desk = view.desk;
        let line = Rect::new(self.frame.pane.x + 20.0, self.frame.second() + RAIL_SKY, self.frame.rail - 40.0, 36.0);
        let Some(weather) = &view.state.weather else {
            let row = self.frame.rail_sky();
            pen::sign(canvas, Icon::Cloud, Point { x: row.x + 18.0, y: row.center().y }, 16.0, desk.ink_soft);
            let words = Rect::new(row.x + 35.0, row.y, row.w - 40.0, row.h);
            canvas.text(self.missing_sky(view).0, words, pen::body(view), desk.ink_soft);
            return;
        };
        let degrees = format!("{}°", weather.now.degrees);
        let large = Style::new(32.0, Weight::Semibold).tabular().tracked(-0.02);
        let wide = canvas.width(&degrees, large);
        pen::label(canvas, &degrees, Rect { w: wide + 4.0, ..line }, large, desk.ink);
        let beside = Rect::new(line.x + wide + 10.0, line.y, line.w - wide - 4.0, 18.0);
        canvas.text(weather.now.sky.name(), beside, parts::strong(), desk.ink);
        canvas.text(&words::feels(weather.now.feels), beside.moved(0.0, 17.0), pen::small(view), desk.ink_soft);
        let step = (line.w - 26.0) / 2.0;
        for (index, hour) in weather.hours.iter().skip(1).take(3).enumerate() {
            let place = Rect::new(line.x - 7.0 + step * index as f32, line.bottom() + 16.0, 40.0, 18.0);
            let middle = |style: Style| style.aligned(Align::Center);
            pen::label(canvas, &super::sky::hour_name(1, hour), place, middle(pen::small(view)), desk.ink_soft);
            let center = Point { x: place.center().x, y: place.bottom() + 11.0 };
            pen::sign(canvas, hour.sky.icon(), center, 17.0, pen::color_of(hour.sky, view));
            pen::label(canvas, &format!("{}°", hour.degrees), place.moved(0.0, 40.0), middle(pen::fact(view)), desk.ink);
        }
    }

    /// Why there is no weather, in a few words and with what can be done.
    pub(super) fn missing_sky(&self, view: &View) -> (&'static str, &'static str) {
        let state = view.state;
        match &state.settings.city {
            None => (
                either("도시 고르기", "Choose a city"),
                either("왼쪽에서 도시를 고르면 여기에 하늘이 보여요", "Choose a city at the left to see its sky here"),
            ),
            Some(_) if !self.weather_failed(view) => {
                (either("불러오고 있어요", "Reading it"), either("날씨를 불러오고 있어요", "The weather is on its way"))
            }
            Some(_) if state.network.reach != Reach::Internet => (
                either("인터넷을 기다려요", "No internet"),
                either("인터넷에 연결되면 바로 보여 드려요", "It comes back with the internet"),
            ),
            Some(_) => (
                either("못 불러왔어요", "Not available"),
                either("잠시 뒤에 새로고침을 눌러 주세요", "Press refresh in a moment"),
            ),
        }
    }
}
