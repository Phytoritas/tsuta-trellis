//! Examples of what the line can do, at the lower end of the pane.

use super::*;

const SIGN_GAP: f32 = 9.0;
const WORDS_GAP: f32 = 9.0;
/// Around an example, for the ground under the pointer.
const AROUND: f32 = 8.0;

impl Find {
    pub(super) fn paint_foot(&mut self, canvas: &mut Canvas, places: &Places, view: &View) {
        let (desk, foot) = (view.desk, places.foot);
        let style = flat(parts::fact(desk.theme.dark));
        let line = desk.theme.line.fade(if desk.theme.dark { 1.2 } else { 1.35 });
        canvas.fill(Rect::new(foot.x, canvas.snap(foot.y - 2.0), foot.w, 1.0), line);
        let tips = Self::tips(view.state.dark);
        let widths = tips.map(|(_, words, about)| (canvas.width(words, style), canvas.width(about, style)));
        let full = |(words, about): (f32, f32)| L.tip_icon + SIGN_GAP + words + WORDS_GAP + about;
        let explain = widths.into_iter().map(full).sum::<f32>() + 4.0 * AROUND <= foot.w;
        let whole = |widths| if explain { full(widths) } else { L.tip_icon + SIGN_GAP + widths.0 };
        let apart = (foot.w - widths.into_iter().map(whole).sum::<f32>()) / (tips.len() - 1) as f32;
        let mut x = foot.x;
        self.tips.clear();
        for (index, ((icon, words, about), widths)) in tips.into_iter().zip(widths).enumerate() {
            let tip = Rect::new(x - AROUND, foot.y + 3.0, whole(widths) + 2.0 * AROUND, L.tip);
            parts::touch(canvas, tip, L.button_radius, self.over == Some(Spot::Tip(index)), false, view);
            let sign = Rect::new(x, tip.y, L.tip_icon, tip.h).centered(L.tip_icon, L.tip_icon);
            parts::sign(canvas, icon, sign, desk.accent);
            let words_area = Rect::new(sign.right() + SIGN_GAP, tip.y, widths.0 + 2.0, tip.h);
            canvas.text(words, words_area, style, desk.ink);
            if explain {
                canvas.text(
                    about,
                    Rect { x: words_area.x + widths.0 + WORDS_GAP, w: widths.1 + 2.0, ..words_area },
                    style,
                    desk.ink_soft,
                );
            }
            self.paint_focus(canvas, Spot::Tip(index), tip.inset(2.0, 2.0), L.button_radius - 2.0, view);
            self.tips.push(tip);
            x += whole(widths) + apart;
        }
    }
}
