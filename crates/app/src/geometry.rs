//! Rectangles, colours and smooth motion. All lengths are device independent pixels.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> Point {
        Point { x: self.x + self.w / 2.0, y: self.y + self.h / 2.0 }
    }

    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.x && point.x < self.right() && point.y >= self.y && point.y < self.bottom()
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w - dx * 2.0, self.h - dy * 2.0)
    }

    pub fn moved(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    pub fn overlap(&self, other: Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Rect::new(x, y, self.right().min(other.right()) - x, self.bottom().min(other.bottom()) - y)
    }

    /// A box of the given size in the middle of this one.
    pub fn centered(&self, w: f32, h: f32) -> Rect {
        Rect::new(self.x + (self.w - w) / 2.0, self.y + (self.h - h) / 2.0, w, h)
    }

    /// The largest box with the proportions of `w` by `h` that fits, never larger than `w` by `h`.
    pub fn fitted(&self, w: f32, h: f32) -> Rect {
        if w <= 0.0 || h <= 0.0 {
            return self.centered(0.0, 0.0);
        }
        let scale = (self.w / w).min(self.h / h).min(1.0);
        self.centered(w * scale, h * scale)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(hex: u32) -> Color {
        Color {
            r: ((hex >> 16) & 0xFF) as f32 / 255.0,
            g: ((hex >> 8) & 0xFF) as f32 / 255.0,
            b: (hex & 0xFF) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }

    /// The same colour, more see-through.
    pub fn fade(self, amount: f32) -> Color {
        Color { a: self.a * amount, ..self }
    }

    pub fn mix(self, other: Color, amount: f32) -> Color {
        let between = |a: f32, b: f32| a + (b - a) * amount;
        Color {
            r: between(self.r, other.r),
            g: between(self.g, other.g),
            b: between(self.b, other.b),
            a: between(self.a, other.a),
        }
    }
}

/// A value that glides towards its goal, independent of the frame rate. Double precision keeps
/// single pixels apart even at the end of very long folders.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glide {
    pub at: f64,
    pub to: f64,
}

impl Glide {
    pub fn still(value: f64) -> Glide {
        Glide { at: value, to: value }
    }

    /// Moves on by the time given in seconds. Jumps the last bit once it is smaller than
    /// the given remainder. Returns true while still moving.
    pub fn step(&mut self, seconds: f64, speed: f64, remainder: f64) -> bool {
        if self.at == self.to {
            return false;
        }
        self.at += (self.to - self.at) * (1.0 - (-seconds * speed).exp());
        if (self.to - self.at).abs() < remainder {
            self.at = self.to;
        }
        self.at != self.to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitted_keeps_proportions_and_never_enlarges() {
        let area = Rect::new(0.0, 0.0, 300.0, 400.0);
        let tall = area.fitted(3840.0, 4800.0);
        assert!((tall.w / tall.h - 0.8).abs() < 0.001);
        assert!(tall.w <= 300.0 && tall.h <= 400.0);
        assert_eq!(area.fitted(20.0, 10.0).w, 20.0);
    }

    #[test]
    fn glide_reaches_its_goal() {
        let mut value = Glide { at: 0.0, to: 100.0 };
        let mut frames = 0;
        while value.step(1.0 / 60.0, 18.0, 0.25) {
            frames += 1;
            assert!(frames < 120);
        }
        assert_eq!(value.at, 100.0);
    }
}
