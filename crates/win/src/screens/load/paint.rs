use super::*;
use crate::words;
use model::values;
use tsuta_shell::system::programs::Usage;
use tsuta_ui::{
    canvas::Align,
    desk::{BUTTON_RADIUS, ROW_RADIUS},
};

impl Pane {
    pub(super) fn total(&self, m: Metric, state: &State) -> String {
        state.load.as_ref().and_then(|load| m.share(load)).map_or_else(|| "–".into(), |v| format!("{}%", words::percent(v)))
    }

    fn touch(&self, c: &Canvas, v: &View, a: &Act, r: Rect) {
        let over = self.hover.as_ref() == Some(a);
        parts::touch(c, r, ROW_RADIUS, over, over && self.pressed.as_ref() == Some(a), v);
        if self.by_keys && self.focus.as_ref() == Some(a) {
            c.outline(r.inset(0.8, 0.8), ROW_RADIUS, 1.2, v.desk.accent);
        }
    }

    fn meter(&self, c: &mut Canvas, v: &View, m: Metric) {
        let d = v.desk;
        let r = self.dial(m);
        self.touch(c, v, &Act::Dial(m), r);
        let x = r.x + 12.;
        let part = v.state.load.as_ref().and_then(|load| m.share(load));
        let tint = if part.is_some_and(|n| n >= 0.9) { d.warm } else { d.accent };
        let ring = Point { x: x + 18., y: r.y + 25. };
        c.ring(ring, 16.5, 3.6, part.unwrap_or(0.), d.band, tint);
        let title = Rect::new(x + 47., r.y + 4., r.w - 63., 18.);
        c.text(m.name(), title, parts::small(d.theme.dark), d.ink_soft);
        c.text(&self.total(m, v.state), Rect { y: r.y + 20., h: 25., ..title }, parts::bold(19.), d.ink);

        let history = &v.state.programs.history;
        let area = Rect::new(x, r.y + 49., r.w - 24., 20.);
        c.fill(Rect::new(x, area.bottom(), area.w, 1.), d.line);
        let mut last = None;
        for (i, load) in history.iter().rev().enumerate() {
            let now = m
                .share(load)
                .map(|n| Point { x: area.right() - i as f32 * area.w / 59., y: area.bottom() - n.clamp(0., 1.) * area.h });
            if let (Some(a), Some(b)) = (last, now) {
                c.line(a, b, 1.45, tint.fade(0.85));
            }
            if i == 0
                && let Some(point) = now
            {
                c.circle(point, 2., tint);
            }
            last = now;
        }
    }

    fn header(&self, c: &mut Canvas, v: &View) {
        let (p, d) = (self.pane, v.desk);
        let dark = d.theme.dark;
        for page in [Page::Running, Page::Startup] {
            let r = self.tab(page);
            let active = self.page == page;
            if active {
                c.round(r, ROW_RADIUS, d.band);
            }
            self.touch(c, v, &Act::Tab(page), r);
            c.text(page.title(), r, parts::bold(14.).aligned(Align::Center), if active { d.ink } else { d.ink_soft });
        }
        self.touch(c, v, &Act::Close, self.close());
        parts::sign(c, Icon::Close, self.close().centered(14., 14.), d.ink_soft);
        if self.page == Page::Running {
            let y = self.body().y - COLUMNS;
            let left = Rect::new(p.x + 18., y, self.column(Metric::Cpu, y, COLUMNS).x - p.x - 22., COLUMNS);
            c.text(either("프로그램", "Program"), left, parts::small(dark), d.ink_soft);
            for m in Metric::ALL {
                self.meter(c, v, m);
                let r = self.column(m, y, COLUMNS);
                self.touch(c, v, &Act::Column(m), r.inset(0., 1.));
                let active = self.order.metric == m;
                c.text(m.name(), r, parts::bold(12.).aligned(Align::Right), if active { d.accent } else { d.ink_soft });
                if active {
                    let icon = if self.order.ascending { Icon::Up } else { Icon::Down };
                    parts::sign(c, icon, Rect::new(r.right() - 44., r.center().y - 6., 12., 12.), d.accent);
                }
            }
        }
    }

    fn numbers(&self, c: &mut Canvas, v: &View, r: Rect, usage: &Usage, member: bool) {
        let d = v.desk;
        for (m, value) in Metric::ALL.into_iter().zip(values(usage)) {
            let col = self.column(m, r.y, r.h);
            let active = self.order.metric == m && !member;
            let style = if active { parts::bold(12.5) } else { parts::fact(d.theme.dark) };
            c.label(&value, col, style.aligned(Align::Right), if active { d.ink } else { d.ink_soft });
        }
    }

    fn icon(&self, c: &mut Canvas, v: &View, r: Rect, key: &str) {
        if let Some(icon) = v.state.icon(key).or_else(|| v.state.app(key).and_then(|app| app.icon.as_ref())) {
            c.app_icon(icon, r);
        } else {
            parts::sign(c, Icon::Program, r.inset(2., 2.), v.desk.ink_soft);
        }
    }

    fn row(&self, c: &mut Canvas, v: &View, item: &layout::Item, r: Rect) {
        let d = v.desk;
        let dark = d.theme.dark;
        let rect = r.inset(0., 1.);
        let action = item.action.as_ref();
        let selected = matches!(action,Some(Act::Group(key)) if self.expanded.as_ref().is_some_and(|e|e.key==*key));
        if selected {
            c.round(rect, ROW_RADIUS, d.band_soft);
        }
        if matches!(item.face, Face::Action) {
            c.round(rect, BUTTON_RADIUS, d.fill);
            c.outline(rect, BUTTON_RADIUS, 0.8, d.line);
        }
        if let Some(a) = action {
            self.touch(c, v, a, rect);
        }
        let left = r.x + 9.;
        let right = self.column(Metric::Cpu, r.y, r.h).x - 4.;
        let cy = r.center().y;
        match &item.face {
            Face::Program { key, count, usage } => {
                parts::sign(c, if selected { Icon::Down } else { Icon::Right }, Rect::new(left, cy - 6., 12., 12.), d.ink_soft);
                self.icon(c, v, Rect::new(left + 19., cy - 11., 22., 22.), key);
                let mut line = Rect::new(left + 51., r.y, right - left - 51., r.h);
                if *count > 1 {
                    let n = format!("({count})");
                    let length = c.width(&n, parts::small(dark));
                    line.w -= length + 5.;
                    let label = c.label(&item.label, line, parts::body(dark), d.ink);
                    c.text(
                        &n,
                        Rect::new(line.x + label.min(line.w) + 5., r.y, length + 2., r.h),
                        parts::small(dark),
                        d.ink_faint,
                    );
                } else {
                    c.text(&item.label, line, parts::body(dark), d.ink);
                }
                self.numbers(c, v, r, usage, false);
            }
            Face::Member(pid, usage) => {
                let pid = format!("PID {pid}");
                let width = c.width(&pid, parts::small(dark)) + 3.;
                c.text(&item.label, Rect::new(left + 23., r.y, right - left - width - 28., r.h), parts::fact(dark), d.ink_soft);
                c.text(&pid, Rect::new(right - width, r.y, width, r.h), parts::small(dark).aligned(Align::Right), d.ink_faint);
                self.numbers(c, v, r, usage, true);
            }
            Face::Startup { key, source, settings, on } => {
                self.icon(c, v, Rect::new(left + 2., cy - 12., 24., 24.), key);
                let line = Rect::new(left + 38., r.y + 5., r.w - 133., 20.);
                c.text(&item.label, line, parts::body(dark), d.ink);
                c.text(source, line.moved(0., 18.), parts::small(dark), d.ink_soft);
                let toggle = Rect::new(r.right() - 44., cy - 9., 34., 18.);
                if *settings {
                    parts::sign(c, Icon::Gear, Rect::new(toggle.x - 25., cy - 8., 16., 16.), d.ink_soft);
                }
                c.switch(toggle, u8::from(*on) as f32, d);
            }
            Face::Action => {
                let force = matches!(action, Some(Act::End(_) | Act::Confirm(_)));
                c.text(&item.label, r, parts::bold(12.5).aligned(Align::Center), if force { d.warm } else { d.ink });
            }
            Face::Message => {
                c.text(&item.label, r, parts::fact(dark).aligned(Align::Center), d.ink_soft);
            }
        }
    }

    pub(super) fn draw(&self, c: &mut Canvas, v: &View) {
        parts::floating(c, v);
        let d = v.desk;
        self.header(c, v);
        let body = self.body();
        for y in [body.y - 1., body.bottom()] {
            c.fill(Rect::new(body.x + 16., y, body.w - 32., 1.), d.line);
        }
        c.clipped(body, |c| {
            for item in &self.layout.items {
                let r = self.at(item.area);
                if r.y >= body.bottom() {
                    break;
                }
                if r.bottom() > body.y {
                    self.row(c, v, item, r);
                }
            }
            if self.limit() > 0. {
                let h = (body.h * body.h / self.layout.height).max(12.);
                let y = body.y + (body.h - h) * self.scroll / self.limit();
                c.round(Rect::new(body.right() - 6., y, 2.5, h), 1.25, d.ink_faint.fade(0.7));
            }
        });
        let r = self.windows();
        self.touch(c, v, &Act::Windows, r);
        let icon = if self.page == Page::Running { Icon::Monitor } else { Icon::Gear };
        parts::sign(c, icon, Rect::new(r.x + 11., r.center().y - 9., 18., 18.), d.ink_soft);
        c.text(self.footer(), r.inset(40., 0.), parts::strong(), d.ink_soft);
    }
}
