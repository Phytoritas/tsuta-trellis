use super::*;

fn title() -> &'static str {
    either("실행", "Run")
}

fn remove() -> &'static str {
    either("기록 삭제", "Remove")
}

impl Run {
    pub(super) fn button(&self) -> Rect {
        let pane = self.places.pane;
        let width = 76.0;
        Rect::new(pane.right() - L.left - width, pane.y + L.line.0, width, L.line.1)
    }

    pub(super) fn field_area(&self) -> Rect {
        let line = self.places.field();
        Rect { w: (self.button().x - L.left - line.x).max(0.0), ..line }
    }

    fn header(&self) -> Rect {
        let pane = self.places.pane;
        Rect::new(pane.x + L.left, self.field_area().bottom() + 12.0, pane.w - 2.0 * L.left, L.head)
    }

    pub(super) fn capacity(&self) -> usize {
        ((self.places.foot.y - self.header().bottom() - 4.0) / PITCH).floor().max(1.0) as usize
    }

    pub(super) fn visible(&self) -> Range<usize> {
        self.top..(self.top + self.capacity()).min(self.rows.len())
    }

    pub(super) fn row(&self, index: usize) -> Rect {
        let y = self.header().bottom() + (index - self.top) as f32 * PITCH;
        let pane = self.places.pane;
        Rect::new(pane.x + L.list_left, y, pane.w - L.list_left * 2.0, L.row)
    }

    pub(super) fn cut(&self, index: usize) -> Rect {
        let row = self.row(index);
        let w = if self.remove == Some(index) { 85.0 } else { L.row };
        Rect { x: row.right() - w - 3.0, w, ..row }
    }

    fn message(&self) -> &'static str {
        match self.note {
            Note::Failed => either("열 수 없어요. 이름이나 경로를 확인해 주세요.", "Couldn’t open it. Check the name or path."),
            Note::Trial => either("시험 실행 중에는 명령을 실행할 수 없어요", "Commands are unavailable in a trial"),
            Note::History => history_error(),
            Note::Opening => either("여는 중", "Opening"),
            Note::None if self.remove.is_some() => either("이 기록을 지울까요?", "Remove this entry?"),
            Note::None if self.text.is_empty() => either("최근 실행", "Recent commands"),
            Note::None if self.rows.is_empty() => "",
            Note::None => either("자동 완성", "Suggestions"),
        }
    }

    fn empty(&self) -> &'static str {
        if self.text.is_empty() {
            either("아직 실행한 명령이 없어요", "No recent commands")
        } else if self.waiting && self.note == Note::None {
            either("폴더를 읽는 중", "Reading the folder")
        } else if self.note == Note::None {
            either("Enter 키를 눌러 실행하세요", "Press Enter to run")
        } else {
            ""
        }
    }

    fn list_row(&self, canvas: &mut Canvas, view: &View, index: usize) {
        let (desk, row, entry) = (view.desk, self.row(index), &self.rows[index]);
        let chosen = self.chosen == Some(index);
        let here = |spot| matches!(spot, Some(Spot::Row(i) | Spot::Remove(i)) if i == index);
        let (ink, soft) = if chosen {
            canvas.round(row, L.row_radius, desk.chosen);
            (desk.chosen_ink, desk.chosen_ink.fade(0.9))
        } else {
            parts::touch(canvas, row, L.row_radius, here(self.hovering), here(self.held), view);
            (desk.ink, desk.ink_soft)
        };
        let icon = match entry.kind {
            Kind::Recent => Icon::Clock,
            Kind::Folder => Icon::FolderLine,
            Kind::File => Icon::Page,
        };
        let sign = Rect { x: row.x + L.row_pad, w: L.line_icon, ..row };
        parts::sign(canvas, icon, sign.centered(L.row_sign, L.row_sign), soft);
        let cut = self.cut(index);
        let start = sign.right() + L.row_gap;
        let end = if entry.kind == Kind::Recent { cut.x } else { row.right() };
        let style = if chosen { parts::strong() } else { parts::body(desk.theme.dark) };
        canvas.text(&entry.line, Rect { x: start, w: end - start - L.row_end, ..row }, flat(style).keeping(Keep::Ends), ink);
        if entry.kind == Kind::Recent {
            let hot = self.hovering == Some(Spot::Remove(index));
            let down = self.held == Some(Spot::Remove(index));
            parts::touch(canvas, cut.inset(2.0, 2.0), L.button_radius, hot, down, view);
            if self.remove == Some(index) {
                canvas.text(remove(), cut, parts::strong().aligned(Align::Center), ink);
            } else {
                let color = if chosen || hot { ink } else { desk.ink_faint };
                parts::sign(canvas, Icon::Close, cut.centered(L.chip_close, L.chip_close), color);
            }
        }
    }

    pub fn paint(&mut self, canvas: &mut Canvas, view: &View) {
        let desk = view.desk;
        let field = self.field_area();
        let sign = Rect { x: self.places.pane.x + L.left, w: L.line_icon, ..field };
        parts::sign(canvas, Icon::Terminal, sign.centered(L.line_icon, L.line_icon), desk.accent);
        let hint = either("프로그램 이름, 폴더 또는 웹 주소를 입력하세요", "Enter a program, folder or web address");
        parts::edit(canvas, &mut self.field, field, Style::new(L.letters, Weight::Medium), hint, view);
        let button = self.button();
        let active = !self.field.text().trim().is_empty() || self.chosen.is_some();
        let color = if active { desk.chosen_ink } else { desk.ink_soft };
        canvas.round(button, L.button_radius, if active { desk.chosen } else { desk.fill });
        parts::touch(canvas, button, L.button_radius, self.hovering == Some(Spot::Open), self.held == Some(Spot::Open), view);
        parts::sign(canvas, Icon::Play, Rect { w: 32.0, x: button.x + 3.0, ..button }.centered(15.0, 15.0), color);
        canvas.text(title(), Rect { x: button.x + 32.0, w: button.w - 34.0, ..button }, parts::strong(), color);

        let (head, foot) = (self.header(), self.places.foot);
        for y in [head.y - 6.0, foot.y - 2.0] {
            canvas.fill(Rect::new(foot.x, canvas.snap(y), foot.w, 1.0), desk.theme.line);
        }
        let warning = matches!(self.note, Note::Failed | Note::History);
        canvas.text(self.message(), head, parts::bold(12.5), if warning { desk.theme.danger } else { desk.ink_soft });
        if self.rows.is_empty() {
            let area = Rect { y: head.bottom(), h: foot.y - head.bottom(), ..head };
            let at = area.centered(area.w, L.row);
            if self.text.is_empty() {
                parts::sign(canvas, Icon::Clock, at.centered(28.0, 28.0).moved(0.0, -32.0), desk.ink_faint);
            }
            canvas.text(self.empty(), at, parts::body(desk.theme.dark).aligned(Align::Center), desk.ink_soft);
        }
        for index in self.visible() {
            self.list_row(canvas, view, index);
        }
        let count = self.capacity();
        if self.rows.len() > count {
            let unit = count as f32 * PITCH / self.rows.len() as f32;
            let track = Rect::new(foot.right() + 9.0, head.bottom() + unit * self.top as f32, 3.0, count as f32 * unit);
            canvas.round(track, 1.5, desk.ink_faint);
        }
        let left = either("Tab  자동 완성", "Tab  Complete");
        let middle = either("Shift+Delete  기록 삭제", "Shift+Delete  Remove entry");
        let right = either("Ctrl+Shift+Enter  관리자 권한으로 실행", "Ctrl+Shift+Enter  Run as administrator");
        let style = flat(parts::fact(desk.theme.dark));
        let width = (foot.w * 0.56).min(canvas.width(right, style) + 3.0);
        let block = Rect { x: foot.right() - width, w: width, ..foot };
        canvas.text(right, block, style.aligned(Align::Right), desk.ink_soft);
        let room = block.x - foot.x - 8.0;
        let start = canvas.width(left, style) + 4.0;
        canvas.text(left, Rect { w: room, ..foot }, style, desk.ink_soft);
        if self.rows.iter().any(|row| row.kind == Kind::Recent) && room > start + 24.0 + canvas.width(middle, style) {
            canvas.text(middle, Rect { x: foot.x + start + 24.0, w: room - start - 24.0, ..foot }, style, desk.ink_soft);
        }
    }

    pub fn names(&self) -> Vec<Named> {
        let mut items = vec![
            Named { area: self.field.area, name: title().to_owned(), role: Role::Field(self.field.text().to_owned()) },
            Named { area: self.button(), name: title().to_owned(), role: Role::Button },
        ];
        if !self.message().is_empty() {
            items.push(Named { area: self.header(), name: self.message().to_owned(), role: Role::Text });
        }
        if self.rows.is_empty() && !self.empty().is_empty() {
            let head = self.header();
            let area = Rect { y: head.bottom(), h: self.places.foot.y - head.bottom(), ..head };
            items.push(Named { area: area.centered(area.w, L.row), name: self.empty().to_owned(), role: Role::Text });
        }
        for i in self.visible() {
            let entry = &self.rows[i];
            items.push(Named { area: self.row(i), name: entry.line.clone(), role: Role::Entry(self.chosen == Some(i)) });
            if entry.kind == Kind::Recent {
                items.push(Named { area: self.cut(i), name: format!("{}  {}", remove(), entry.line), role: Role::Button });
            }
        }
        items
    }
}
