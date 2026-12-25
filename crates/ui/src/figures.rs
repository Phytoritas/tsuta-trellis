//! Numbers that change all the time, such as a clock. Every figure is painted once, and from then on Windows shows
//! another one at the same place. So a new number paints nothing.

use crate::canvas::{Canvas, Style};
use crate::geometry::{Color, Point, Rect};
use crate::layers::{Layer, Motion, Stage};

/// Everything a number is written with.
const LETTERS: [char; 13] = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', ':', '–', '%'];
/// Letters begin between two pixels, so each is painted at so many places within one.
const PHASES: usize = 4;

/// The painted figures of one style and colour.
pub struct Figures {
    sheet: Layer,
    /// A cell of the sheet, in pixels.
    cell: (f32, f32),
    advances: [f32; LETTERS.len()],
    scale: f32,
}

/// A number in a window. It appears with the first [Figures::show].
pub struct Number {
    all: Layer,
    places: Vec<Place>,
}

struct Place {
    window: Layer,
    sheet: Layer,
    /// The pixel it begins at, and the cell of the sheet that is seen.
    at: Option<(f32, f32)>,
    cell: Option<(usize, usize)>,
    seen: bool,
}

impl Figures {
    /// Paints them, so not to be called while a window is being painted.
    pub fn new(stage: &Stage, canvas: &mut Canvas, style: Style, color: Color) -> Figures {
        let scale = stage.scale();
        let style = style.tabular();
        let advances = LETTERS.map(|letter| canvas.advance(letter, style));
        let widest = advances.iter().copied().fold(0.0, f32::max);
        let cell = ((widest * scale).ceil() + 3.0, (style.line_height() * scale).ceil());
        let (width, height) = (cell.0 / scale, cell.1 / scale);
        let whole = (width * LETTERS.len() as f32, height * PHASES as f32);
        let sheet = stage.painted(canvas, whole.0, whole.1, |canvas| {
            for phase in 0..PHASES {
                for (index, letter) in LETTERS.into_iter().enumerate() {
                    let area = Rect::new(index as f32 * width, phase as f32 * height, width, height);
                    let x = area.x + (1.0 + phase as f32 / PHASES as f32) / scale;
                    // The font raises the colon only where it stands between two figures, which are cut off.
                    let (text, x, seen) = match letter {
                        ':' => {
                            let seen = Rect::new(x, area.y, advances[index], height);
                            ("0:0".to_owned(), x - advances[0], seen)
                        }
                        letter => (letter.to_string(), x, area),
                    };
                    let line = Rect::new(x, area.y, widest * 4.0, height);
                    canvas.clipped(seen, |canvas| canvas.text(&text, line, style, color));
                }
            }
        });
        Figures { sheet, cell, advances, scale }
    }

    /// How much room a number takes. Letters it cannot write take none.
    pub fn width(&self, text: &str) -> f32 {
        indexes(text).map(|index| self.advances[index]).sum()
    }

    pub fn number(&self, stage: &Stage) -> Number {
        Number { all: stage.group(), places: Vec::new() }
    }

    /// Writes the number with its upper left corner at this place.
    pub fn show(&self, stage: &Stage, number: &mut Number, text: &str, at: Point) {
        let (width, height) = (self.cell.0 / self.scale, self.cell.1 / self.scale);
        let mut x = at.x;
        let mut count = 0;
        for index in indexes(text) {
            // In steps of a part of a pixel.
            let steps = (x * self.scale * PHASES as f32).round();
            let pixel = (steps / PHASES as f32).floor();
            let phase = (steps - pixel * PHASES as f32) as usize;
            x += self.advances[index];
            if number.places.len() == count {
                let (window, sheet) = (stage.group(), stage.twin(&self.sheet));
                window.size_to(width, height, Motion::AT_ONCE);
                window.cut_to([0.0; 4], Motion::AT_ONCE);
                window.add(&sheet);
                number.all.add(&window);
                number.places.push(Place { window, sheet, at: None, cell: None, seen: true });
            }
            let place = &mut number.places[count];
            count += 1;
            let corner = (pixel - 1.0, (at.y * self.scale).round());
            if place.at.replace(corner) != Some(corner) {
                let corner = Point { x: corner.0 / self.scale, y: corner.1 / self.scale };
                place.window.move_to(corner, Motion::AT_ONCE);
            }
            if place.cell.replace((index, phase)) != Some((index, phase)) {
                let shift = Point { x: -(index as f32) * width, y: -(phase as f32) * height };
                place.sheet.move_to(shift, Motion::AT_ONCE);
            }
            place.see(true);
        }
        number.places[count..].iter_mut().for_each(|place| place.see(false));
    }
}

impl Number {
    /// To be added to one of the layers of the stage.
    pub fn layer(&self) -> &Layer {
        &self.all
    }

    pub fn hide(&mut self) {
        self.places.iter_mut().for_each(|place| place.see(false));
    }
}

impl Place {
    fn see(&mut self, seen: bool) {
        if self.seen != seen {
            self.seen = seen;
            self.window.fade_to(f32::from(seen), Motion::AT_ONCE);
        }
    }
}

fn indexes(text: &str) -> impl Iterator<Item = usize> {
    text.chars().filter_map(|letter| LETTERS.iter().position(|known| *known == letter))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Weight;
    use crate::graphics::Device;
    use std::time::Instant;

    /// Where the letters are, and which ones are seen.
    fn cells(number: &Number) -> Vec<(f32, usize)> {
        let seen = number.places.iter().filter(|place| place.seen);
        seen.map(|place| (place.window.place(Instant::now()).x, place.cell.unwrap().0)).collect()
    }

    #[test]
    fn a_number_changes_only_its_figures() {
        let device = Device::quick().unwrap();
        let mut canvas = Canvas::new(device.clone()).unwrap();
        let stage = Stage::without_window(&device, 1.5);
        let figures = Figures::new(&stage, &mut canvas, Style::new(13.0, Weight::Semibold), Color::rgb(0));
        let mut number = figures.number(&stage);
        let at = Point { x: 20.0, y: 10.0 };
        figures.show(&stage, &mut number, "12:41", at);
        let before = cells(&number);
        assert_eq!(before.iter().map(|(_, index)| *index).collect::<Vec<_>>(), [1, 2, 10, 4, 1]);
        assert!(before.windows(2).all(|pair| pair[0].0 < pair[1].0));
        // Whole pixels.
        assert!(before.iter().all(|(x, _)| ((x * 1.5).round() - x * 1.5).abs() < 0.001));
        figures.show(&stage, &mut number, "12:42", at);
        let after = cells(&number);
        assert_eq!((&after[..4], after[4]), (&before[..4], (before[4].0, 2)));
        figures.show(&stage, &mut number, "9", at);
        assert_eq!(cells(&number).len(), 1);
        assert_eq!(figures.width("88"), figures.width("11"));
        assert!(figures.width("8%") > figures.width("8"));
        assert_eq!(figures.width("8x"), figures.width("8"));
    }
}
