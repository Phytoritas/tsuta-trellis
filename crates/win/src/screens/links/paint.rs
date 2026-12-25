use super::*;
use layout::Face;
use tsuta_ui::{canvas::Align, desk::BUTTON_RADIUS};

impl Connections {
    pub(super) fn draw(&mut self, c: &mut Canvas, v: &View) {
        parts::floating(c, v);
        let p = self.pane;
        let d = v.desk;
        let dark = d.theme.dark;
        let head = Rect::new(p.x + 16., p.y, p.w - 32., HEAD);
        c.text(either("연결", "Connections"), head, parts::bold(16.), d.ink);
        let close = self.close_button();
        self.touch(c, v, &Act::Close, close);
        parts::sign(c, Icon::Close, close.centered(14., 14.), d.ink_soft);
        let footer = self.settings();
        self.touch(c, v, &Act::Settings, footer);
        parts::sign(c, Icon::Gear, Rect::new(footer.x + 13., footer.center().y - 9., 18., 18.), d.ink_soft);
        c.text(either("Windows 설정", "Windows Settings"), footer.inset(46., 0.), parts::strong(), d.ink_soft);
        let body = self.body();
        for y in [body.y - 1., body.bottom()] {
            c.fill(Rect::new(head.x, y, head.w, 1.), d.line);
        }
        c.clipped(body, |c| {
            for item in &self.layout.items {
                let r = self.at(item.rect);
                if r.overlap(body).is_empty() {
                    continue;
                }
                let a = item.a.as_ref();
                let hover = a.is_some() && a == self.hover.as_ref();
                let down = hover && a == self.pressed.as_ref();
                let focus = a.is_some() && a == self.focus.as_ref();
                let label = &item.label;
                let inner = r.inset(8., 0.);
                let right = Rect::new(inner.right() - 34., r.center().y - 9., 34., 18.);
                let icon = Rect::new(inner.x, r.center().y - 14., 28., 28.);
                let sign = |c: &mut Canvas, i| parts::sign(c, i, icon.centered(17., 17.), d.ink);
                let box_area = r.inset(0., 1.);
                match &item.face {
                    Face::Switch(on) => {
                        if item.a == Some(Act::Bluetooth) && item.rect.y > 0. {
                            c.fill(Rect::new(inner.x, r.y, inner.w, 1.), d.line);
                        }
                        parts::touch(c, box_area, 8., hover, down, v);
                        c.text(label, inner, parts::bold(14.5), d.ink);
                        c.switch(right, u8::from(*on) as f32, d);
                    }
                    Face::Action(i) => {
                        parts::touch(c, box_area, 8., hover, down, v);
                        sign(c, *i);
                        c.text(label, r.inset(46., 0.), parts::strong(), d.ink_soft);
                    }
                    Face::Row(i, info, battery, connected, expanded) => {
                        if *expanded || *connected {
                            c.round(box_area, 8., d.band_soft);
                        }
                        parts::touch(c, box_area, 8., hover, down, v);
                        c.round(icon, 7., d.band);
                        sign(c, *i);
                        let line =
                            Rect::new(icon.right() + 10., r.y + 4., inner.w - if battery.is_some() { 105. } else { 64. }, 20.);
                        c.text(label, line, parts::strong(), d.ink);
                        c.text(info, line.moved(0., 18.), parts::small(dark), d.ink_soft);
                        if let Some(n) = battery {
                            c.text(
                                &format!("{n}%"),
                                Rect { w: inner.w - 24., ..inner },
                                parts::small(dark).aligned(Align::Right),
                                d.ink_soft,
                            );
                        }
                        parts::sign(
                            c,
                            if *expanded { Icon::Up } else { Icon::Down },
                            right.centered(14., 14.).moved(10., 0.),
                            d.ink_soft,
                        );
                    }
                    Face::Note(alert) => {
                        c.text(label, r, parts::fact(dark), if *alert { d.warm } else { d.ink_soft });
                    }
                    Face::Tick(on) => {
                        parts::touch(c, box_area, 8., hover, down, v);
                        c.tick(icon.centered(16., 16.), *on, d);
                        c.text(label, r.inset(46., 0.), parts::fact(dark), d.ink);
                    }
                    Face::Button(primary) => {
                        let bg = if *primary {
                            d.chosen.mix(
                                d.chosen_ink,
                                if down {
                                    0.22
                                } else if hover {
                                    0.11
                                } else {
                                    0.
                                },
                            )
                        } else if down {
                            d.band
                        } else if hover {
                            d.fill_strong
                        } else {
                            d.fill
                        };
                        c.round(r, BUTTON_RADIUS, bg);
                        if !primary {
                            c.outline(r, BUTTON_RADIUS, 0.8, d.line);
                        }
                        c.text(label, r, parts::bold(12.5).aligned(Align::Center), if *primary { d.chosen_ink } else { d.ink });
                    }
                    Face::Field => {
                        c.round(r, BUTTON_RADIUS, d.fill);
                        c.outline(r, BUTTON_RADIUS, 1., d.line);
                        secret(c, &mut self.secret, r.inset(8., 0.), label, self.show, focus, v);
                    }
                    Face::Eye => {
                        if self.show {
                            c.round(r, 7., d.band);
                        }
                        parts::touch(c, r, 7., hover, down, v);
                        parts::sign(c, Icon::Eye, r.centered(18., 18.), d.ink);
                    }
                }
                if focus {
                    c.outline(r.inset(1., 2.), BUTTON_RADIUS, 1.4, d.accent);
                }
            }
            if self.limit() > 0. {
                let h = (body.h * body.h / self.layout.y).max(12.);
                let y = body.y + (body.h - h) * self.scroll / self.limit();
                c.round(Rect::new(p.right() - 6., y, 2.5, h), 1.25, d.ink_faint.fade(0.7));
            }
        });
    }
    fn touch(&self, c: &Canvas, v: &View, a: &Act, r: Rect) {
        let over = self.hover.as_ref() == Some(a);
        parts::touch(c, r, 7., over, over && self.pressed.as_ref() == Some(a), v);
        if self.focus.as_ref() == Some(a) {
            c.outline(r, 7., 1.4, v.desk.accent);
        }
    }
}

// The field indexes UTF-8 byte boundaries. The dots have different lengths,
// so use the original character offsets with the painted advances.
fn secret(c: &mut Canvas, field: &mut TextField, r: Rect, hint: &str, show: bool, focused: bool, v: &View) {
    let style = parts::body(v.desk.theme.dark);
    let text = if show { field.text().to_owned() } else { "•".repeat(field.text().chars().count()) };
    field.area = r;
    let mut stops = c.stops_of(&text, style);
    for ((offset, _), (i, ch)) in stops.iter_mut().skip(1).zip(field.text().char_indices()) {
        *offset = i + ch.len_utf8();
    }
    field.stops = stops;
    field.follow_caret();
    let left = r.x - field.scroll;
    c.clipped(r, |c| {
        if focused {
            let range = field.selection();
            let from = field.x_of(range.start);
            let width = field.x_of(range.end) - from;
            if width > 0. {
                c.round(Rect::new(left + from, r.y + 5., width, r.h - 10.), 3., v.desk.band);
            }
            c.fill(Rect::new(left + field.caret_x(), r.y + 6., 1.3, r.h - 12.), v.desk.accent);
        }
        if text.is_empty() {
            c.text(hint, r, style, v.desk.ink_faint);
        } else {
            let width = c.width(&text, style) + 4.;
            c.text(&text, Rect { x: left, w: width, ..r }, style, v.desk.ink);
        }
    });
}
