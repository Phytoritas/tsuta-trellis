use super::*;
use layout::Face;
use tsuta_ui::{canvas::Align, desk::BUTTON_RADIUS};

impl Pane {
    pub(super) fn draw(&mut self, canvas: &mut Canvas, view: &View) {
        parts::floating(canvas, view);
        let (d, p, body) = (view.desk, self.pane, self.body());
        let dark = d.theme.dark;
        let head = Rect::new(p.x + 16., p.y, p.w - 32., HEAD);
        canvas.text(words::calendars(), head, parts::bold(16.), d.ink);
        let close = self.close_button();
        parts::touch(canvas, close, 7., self.hover == Some(Act::Close), self.down == Some(Act::Close), view);
        parts::sign(canvas, Icon::Close, close.centered(14., 14.), d.ink_soft);
        if self.by_keys && self.focus == Some(Act::Close) {
            canvas.outline(close, 7., 1.4, d.accent);
        }
        canvas.fill(Rect::new(head.x, body.y - 1., head.w, 1.), d.line);
        canvas.clipped(body, |c| {
            for card in &self.layout.cards {
                c.round(self.at(*card), 9., d.band_soft);
            }
            for row in &self.layout.rows {
                let r = self.at(row.area);
                if r.overlap(body).is_empty() {
                    continue;
                }
                let hover = row.act.is_some() && row.act == self.hover;
                let down = hover && row.act == self.down;
                let focus = row.act.is_some() && row.act == self.focus;
                let label = &row.label;
                let center = Align::Center;
                match &row.face {
                    Face::Title(s, expanded, text) => {
                        parts::touch(c, r.inset(0., 3.), 7., hover, down, view);
                        let badge = Rect::new(r.x + 7., r.center().y - 14., 28., 28.);
                        c.round(badge, 7., d.band);
                        parts::sign(c, Icon::Calendar, badge.centered(17., 17.), d.ink);
                        let account = view.state.calendars.account(*s);
                        let ink = if matches!(account.status, Status::On { .. }) { d.accent } else { d.ink_soft };
                        let mut right = r.right() - 7.;
                        if let Some(open) = expanded {
                            let arrow = if *open { Icon::Up } else { Icon::Down };
                            parts::sign(c, arrow, Rect::new(right - 14., r.center().y - 7., 14., 14.), d.ink_soft);
                            right -= 20.;
                        }
                        let width = c.width(text, parts::small(dark)) + 4.;
                        let status = Rect { x: right - width, w: width, ..r };
                        c.text(text, status, parts::small(dark).aligned(Align::Right), ink);
                        let name = Rect { x: badge.right() + 10., w: (status.x - badge.right() - 16.).max(1.), ..r };
                        c.text(label, name, parts::bold(14.5), d.ink);
                    }
                    Face::Paragraph(alert) => {
                        c.paragraph(label, r, parts::fact(dark), if *alert { d.warm } else { d.ink_soft });
                    }
                    Face::Step(n) => {
                        let number = Rect::new(r.x, r.y + 0.5, 18., 18.);
                        c.round(number, 9., d.band);
                        c.text(&n.to_string(), number, parts::bold(11.).aligned(center), d.ink_soft);
                        let text = Rect { x: r.x + 25., w: (r.w - 25.).max(1.), ..r };
                        c.paragraph(label, text, parts::fact(dark), d.ink);
                    }
                    Face::Account => {
                        c.text(label, r, parts::fact(dark), d.ink_soft);
                    }
                    Face::Switch(shown, colour) => {
                        parts::touch(c, r, 7., hover, down, view);
                        let toggle = Rect::new(r.right() - 40., r.center().y - 9., 34., 18.);
                        c.switch(toggle, u8::from(*shown) as f32, d);
                        let dot = crate::calendars::colour(d, *colour);
                        c.circle(Point { x: r.x + 11., y: r.center().y }, 4., if *shown { dot } else { dot.fade(0.45) });
                        let text = Rect { x: r.x + 24., w: (r.w - 74.).max(1.), ..r };
                        c.text(label, text, parts::body(dark), if *shown { d.ink } else { d.ink_soft });
                    }
                    Face::Address => {
                        c.round(r, BUTTON_RADIUS, d.fill);
                        c.text(label, r.inset(8., 0.), parts::fact(dark), d.ink);
                    }
                    Face::Icon(icon) => {
                        parts::touch(c, r, BUTTON_RADIUS, hover, down, view);
                        parts::sign(c, *icon, r.centered(17., 17.), d.ink_soft);
                    }
                    Face::Button(main) => {
                        let fill = if *main {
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
                        c.round(r, BUTTON_RADIUS, fill);
                        if !main {
                            c.outline(r, BUTTON_RADIUS, 0.8, d.line);
                        }
                        c.text(label, r, parts::bold(12.5).aligned(center), if *main { d.chosen_ink } else { d.ink });
                    }
                    Face::Field => {
                        if let Some(Act::Field(service, kind)) = row.act {
                            let field = &mut self.fields[service as usize][kind as usize];
                            c.round(r, BUTTON_RADIUS, d.fill);
                            c.outline(r, BUTTON_RADIUS, 1., d.line);
                            parts::credential(c, field, r.inset(9., 0.), label, kind == Field::Id, focus, view);
                        }
                    }
                }
                if focus && (self.by_keys || matches!(row.act, Some(Act::Field(..)))) {
                    c.outline(r.inset(0.5, 1.), BUTTON_RADIUS, 1.4, d.accent);
                }
            }
            if self.limit() > 0. {
                let h = (body.h * body.h / self.layout.height).max(12.);
                let y = body.y + (body.h - h) * self.scroll / self.limit();
                c.round(Rect::new(p.right() - 6., y, 2.5, h), 1.25, d.ink_faint.fade(0.7));
            }
        });
    }
}
