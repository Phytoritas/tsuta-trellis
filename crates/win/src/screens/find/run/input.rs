use super::*;

impl Run {
    fn choose(&mut self, index: usize, cx: &mut Cx) {
        self.chosen = (index < self.rows.len()).then_some(index);
        self.remove = None;
        self.tab = false;
        self.follow();
        cx.orders.repaint_area(self.places.pane);
    }

    pub(super) fn follow(&mut self) {
        let count = self.capacity();
        if let Some(index) = self.chosen {
            self.top = self.top.min(index).max((index + 1).saturating_sub(count));
        }
        self.top = self.top.min(self.rows.len().saturating_sub(count));
    }

    pub(super) fn complete(&mut self, cx: &mut Cx) {
        let first = self.rows.iter().position(|row| row.kind != Kind::Recent).unwrap_or(0);
        let Some(row) = self.rows.get(self.chosen.unwrap_or(first)) else {
            self.tab = self.waiting;
            return;
        };
        let (text, folder) = (row.line.clone(), row.kind == Kind::Folder);
        self.write(&text, cx);
        if folder && text.ends_with('"') {
            self.field.select(text.len() - 1..text.len() - 1);
        }
    }

    fn remove(&mut self, index: usize, cx: &mut Cx) {
        let Some(row) = self.rows.get(index).filter(|row| row.kind == Kind::Recent) else { return };
        if self.remove == Some(index) {
            let text = row.line.clone();
            self.remove = None;
            self.chosen = None;
            if self.real {
                self.work(cx, move || What::History(run::history(&crate::settings::home(), Change::Remove(&text))));
            } else {
                self.history.commands.retain(|s| *s != text);
                self.filter();
            }
        } else {
            self.choose(index, cx);
            if self.note != Note::Opening {
                self.note = Note::None;
            }
            self.remove = Some(index);
        }
        cx.orders.repaint_area(self.places.pane);
    }

    pub fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let last = self.rows.len().saturating_sub(1);
        match key {
            Key::Escape if self.remove.is_some() => {
                self.remove = None;
                cx.orders.repaint_area(self.places.pane);
            }
            Key::Escape if !self.field.text().is_empty() => self.write("", cx),
            Key::Enter if !mods.alt => {
                if let Some(index) = self.remove {
                    self.remove(index, cx);
                } else {
                    self.open(mods.ctrl && mods.shift, cx);
                }
            }
            Key::Tab if !mods.alt && !mods.ctrl => self.complete(cx),
            Key::Delete if mods.shift && self.chosen.is_some() => {
                if let Some(index) = self.chosen {
                    self.remove(index, cx);
                }
            }
            Key::Down | Key::PageDown => {
                let step = if key == Key::Down { 1 } else { self.capacity() };
                self.choose(self.chosen.map_or(0, |i| (i + step).min(last)), cx);
            }
            Key::Up | Key::PageUp => {
                let step = if key == Key::Up { 1 } else { self.capacity() };
                self.choose(self.chosen.map_or(last, |i| i.saturating_sub(step)), cx);
            }
            Key::Home if mods.ctrl => self.choose(0, cx),
            Key::End if mods.ctrl => self.choose(last, cx),
            _ => return false,
        }
        true
    }

    fn at(&self, at: Point) -> Option<Spot> {
        if self.button().contains(at) {
            return Some(Spot::Open);
        }
        let index = self.visible().find(|&i| self.row(i).contains(at))?;
        if self.rows[index].kind == Kind::Recent && self.cut(index).contains(at) {
            Some(Spot::Remove(index))
        } else {
            Some(Spot::Row(index))
        }
    }

    pub fn pointer(&mut self, event: Pointer, cx: &mut Cx) {
        match event {
            Pointer::Move(at) => {
                let spot = self.at(at);
                if spot.is_some() {
                    cx.orders.cursor(Cursor::Hand);
                }
                if self.hovering == spot {
                    return;
                }
                self.hovering = spot;
            }
            Pointer::Down(at, Button::Left, clicks) => {
                self.held = self.at(at);
                self.clicks = clicks;
                if self.held.is_none() {
                    self.remove = None;
                }
            }
            Pointer::Up(at, Button::Left) => {
                if let Some(spot) = self.held.take().filter(|spot| Some(*spot) == self.at(at)) {
                    match spot {
                        Spot::Open => {
                            self.remove = None;
                            self.open(false, cx);
                        }
                        Spot::Remove(index) => self.remove(index, cx),
                        Spot::Row(index) => {
                            self.choose(index, cx);
                            if self.clicks > 1 {
                                self.open(false, cx);
                            }
                        }
                    }
                }
            }
            Pointer::Wheel(at, amount) if self.places.pane.contains(at) => {
                self.wheel -= amount * 3.0;
                let steps = self.wheel.trunc();
                self.wheel -= steps;
                self.top = self.top.saturating_add_signed(steps as isize).min(self.rows.len().saturating_sub(self.capacity()));
                self.hovering = self.at(at);
                self.remove = None;
                self.held = None;
            }
            Pointer::Leave => {
                self.held = None;
                self.hovering = None;
            }
            _ => return,
        }
        cx.orders.repaint_area(self.places.pane);
    }
}
