//! 날씨. The chosen city now and in the hours to come, or a way to choose one.

use super::Sheet;
use super::layout::*;
use super::places::{Section, Spot};
use crate::menu::{Item, Menu};
use crate::panel::View;
use crate::parts::{self, text};
use crate::state::{Command, State};
use crate::weather::{CITIES, Hour, Sky, Weather};
use crate::words::{self, either};
use tsuta_shell::system::network::Reach;
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::outline::Corner;

/// A smaller range of degrees is not drawn as large as this one.
const RANGE: f32 = 4.0;

/// The colours of the sun and the rain belong to the sky and not to the theme.
fn color_of(sky: Sky, view: &View) -> Color {
    match (sky, view.desk.theme.dark) {
        (Sky::Clear, true) => Color::rgb(0xF2A93B),
        (Sky::Clear, false) => Color::rgb(0xC97A0A),
        (Sky::Rain | Sky::Storm | Sky::Snow, true) => Color::rgb(0x6FB4E8),
        (Sky::Rain | Sky::Storm | Sky::Snow, false) => Color::rgb(0x2077B3),
        _ => view.desk.ink_soft,
    }
}

pub(super) fn city_menu(state: &State) -> Menu {
    let chosen = state.settings.city.as_ref();
    let item = |known: &crate::weather::Known| {
        let city = known.city();
        let ticked = chosen.is_some_and(|chosen| (chosen.latitude, chosen.longitude) == (city.latitude, city.longitude));
        Item::new(known.name(), None, Command::City(Some(city))).ticked(ticked)
    };
    let mut items: Vec<Item> = CITIES.iter().map(item).collect();
    if chosen.is_some() {
        items.push(Item::new(words::no_weather(), None, Command::City(None)).apart());
    }
    items.push(Item::note(words::weather_source()));
    Menu { items }
}

/// 지금, 자정, 9시.
fn hour_name(index: usize, hour: &Hour) -> String {
    match (index, hour.hour % 24) {
        (0, _) => words::now().to_owned(),
        (_, 0) if words::is_korean() => "자정".to_owned(),
        (_, hour) => words::hour(hour),
    }
}

/// The places of the hours on the line, counted from the column.
fn points(weather: &Weather, width: f32) -> Vec<Point> {
    let degrees = || weather.hours.iter().map(|hour| hour.degrees as f32);
    let (least, most) = (degrees().fold(f32::MAX, f32::min), degrees().fold(f32::MIN, f32::max));
    let step = (width - 47.0) / (weather.hours.len().max(2) - 1) as f32;
    let place = |(index, degrees): (usize, f32)| Point {
        x: 24.0 + index as f32 * step,
        y: HOURS + LOW - (degrees - least) * (LOW - HIGH) / (most - least).max(RANGE),
    };
    degrees().enumerate().map(place).collect()
}

/// The line through the hours, level at every one of them.
fn line(points: &[Point]) -> Vec<Point> {
    const STEPS: usize = 16;
    let mut line = points[..1].to_vec();
    for pair in points.windows(2) {
        let middle = (pair[0].x + pair[1].x) / 2.0;
        for step in 1..=STEPS {
            let part = step as f32 / STEPS as f32;
            let rest = 1.0 - part;
            let near = rest * rest * (1.0 + 2.0 * part);
            line.push(Point {
                x: rest.powi(3) * pair[0].x + 3.0 * rest * part * middle + part.powi(3) * pair[1].x,
                y: near * pair[0].y + (1.0 - near) * pair[1].y,
            });
        }
    }
    line
}

/// A line of some width as a shape.
fn thick(line: &[Point], width: f32) -> Vec<Corner> {
    let side = |sign: f32| {
        move |index: usize| {
            let (before, behind) = (line[index.saturating_sub(1)], line[(index + 1).min(line.len() - 1)]);
            let (x, y) = (behind.x - before.x, behind.y - before.y);
            let length = x.hypot(y).max(0.001) / (width / 2.0) * sign;
            Corner { at: Point { x: line[index].x - y / length, y: line[index].y + x / length }, radius: 0.0 }
        }
    };
    (0..line.len()).map(side(1.0)).chain((0..line.len()).rev().map(side(-1.0))).collect()
}

impl Sheet {
    pub(super) fn lay_weather(&mut self, canvas: &mut Canvas, view: &View, column: Rect) {
        let state = view.state;
        let button = |canvas: &mut Canvas, words: &str| {
            Rect::new(column.x, column.y + BODY + 66.0, canvas.width(words, LABEL) + 36.0, 40.0)
        };
        match (&state.settings.city, &state.weather) {
            (None, _) => {
                let area = button(canvas, words::pick_city());
                self.put(Spot::City, area);
            }
            (Some(city), None) => {
                let area = Rect::new(column.x - 6.0, column.y + BODY, city_width(canvas, &city.name) + 30.0, 24.0);
                self.put(Spot::City, area);
                if self.weather_failed(view) {
                    let area = button(canvas, again());
                    self.put(Spot::Again, area);
                }
            }
            (Some(_), Some(weather)) => {
                self.hour = self.hour.min(weather.hours.len().saturating_sub(1));
                if self.hour == 0 {
                    let left = column.x + number_width(canvas, weather.now.degrees, column.w) + 22.0;
                    let width = city_width(canvas, &weather.city).min(column.right() - left - 24.0);
                    self.put(Spot::City, Rect::new(left - 6.0, column.y + BODY + SKY_LINES[2] - 12.0, width + 30.0, 24.0));
                }
                for (index, point) in points(weather, column.w).iter().enumerate() {
                    let half = ((column.w - 47.0) / 10.0).min(24.0);
                    self.put(Spot::Hour(index), Rect::new(column.x + point.x - half, column.y + HOURS, half * 2.0, HOURS_HIGH));
                }
            }
        }
    }

    /// Whether nothing can be expected any more.
    pub(super) fn weather_failed(&self, view: &View) -> bool {
        let state = view.state;
        state.settings.city.is_some()
            && state.weather.is_none()
            && (state.network.reach != Reach::Internet || self.weather_until.is_none_or(|until| until <= view.now))
    }

    pub(super) fn paint_weather(&mut self, canvas: &mut Canvas, view: &View, column: Rect) {
        self.paint_heading(canvas, view, column, Section::Weather, words::weather());
        let desk = view.desk;
        let state = view.state;
        let Some(weather) = state.weather.as_ref().filter(|weather| !weather.hours.is_empty()) else {
            let (first, second) = match &state.settings.city {
                None => (either("어느 하늘이 궁금한가요", "No city chosen yet"), pick_first()),
                Some(_) if !self.weather_failed(view) => ("", either("날씨를 불러오고 있어요", "Reading the weather")),
                Some(_) if state.network.reach != Reach::Internet => {
                    ("", either("인터넷에 연결되면 보여 드려요", "It comes back with the internet"))
                }
                Some(_) => ("", words::no_weather_now()),
            };
            canvas.text(first, Rect::new(column.x, column.y + BODY, column.w, 24.0), STRONG, desk.ink);
            canvas.text(second, Rect::new(column.x, column.y + BODY + 28.0, column.w, 24.0), WORDS, desk.ink_soft);
            if let Some(city) = &state.settings.city {
                self.paint_city(canvas, view, &city.name);
            } else {
                self.paint_button(canvas, view, &Spot::City, words::pick_city());
            }
            self.paint_button(canvas, view, &Spot::Again, again());
            return;
        };
        let chosen = weather.hours[self.hour.min(weather.hours.len() - 1)];
        let number = format!("{}°", chosen.degrees);
        let style = number_style(canvas, chosen.degrees, column.w);
        canvas.text(&number, Rect::new(column.x, column.y + BODY + 1.0, column.w, DEGREES_HIGH), style, desk.ink);
        let left = column.x + number_width(canvas, chosen.degrees, column.w) + 22.0;
        let row = |y: f32| Rect::new(left, column.y + BODY + y - 15.0, column.right() - left, 30.0);
        fitted(canvas, chosen.sky.name(), row(SKY_LINES[0]), SKY, 14.0, desk.ink);
        fitted(canvas, &words::feels(chosen.feels), row(SKY_LINES[1]), WORDS, 11.0, desk.ink_soft);
        if self.hour == 0 {
            self.paint_city(canvas, view, &weather.city);
        } else {
            canvas.text(&hour_name(self.hour, &chosen), row(SKY_LINES[2]), WORDS, desk.ink_soft);
        }
        let outlook = Rect::new(column.x, column.y + OUTLOOK, column.w, 28.0);
        fitted(canvas, &weather.outlook, outlook, text(15.0), 12.0, desk.ink_soft);
        self.paint_hours(canvas, view, column, weather);
    }

    fn paint_hours(&self, canvas: &mut Canvas, view: &View, column: Rect, weather: &Weather) {
        let desk = view.desk;
        let points: Vec<Point> =
            points(weather, column.w).iter().map(|point| Point { x: point.x + column.x, y: point.y + column.y }).collect();
        for index in 0..points.len() {
            let spot = Spot::Hour(index);
            if index != self.hour
                && let Some(place) = self.place_of(&spot)
            {
                parts::touch(canvas, place.area, RADIUS, self.is_hovered(&spot), self.is_held(&spot), view);
            }
        }
        if points.len() > 1 {
            let line = line(&points);
            let ground = column.y + HOURS + HILL;
            let ends = [line[line.len() - 1], line[0]].map(|end| Point { x: end.x, y: ground });
            let hill: Vec<Corner> = line.iter().chain(&ends).map(|at| Corner { at: *at, radius: 0.0 }).collect();
            if let Some(hill) = canvas.shape_of(&hill) {
                canvas.fill_shape(&hill, desk.band.fade(HILL_COVER));
            }
            if let Some(line) = canvas.shape_of(&thick(&line, STEM)) {
                canvas.fill_shape(&line, desk.accent);
            }
        }
        for (index, (point, hour)) in points.iter().zip(&weather.hours).enumerate() {
            let on = index == self.hour;
            if on {
                canvas.circle(*point, 7.75, desk.accent);
                canvas.circle(*point, 4.25, desk.sheet);
            } else {
                canvas.circle(*point, 3.5, desk.accent);
            }
            let strong = if on { Weight::Bold } else { Weight::Semibold };
            let style = Style { weight: strong, ..WORDS.aligned(Align::Center) };
            let degrees = Rect::new(point.x - 22.0, point.y - 33.3, 48.0, 22.0);
            canvas.text(&format!("{}°", hour.degrees), degrees, style, desk.ink);
            let sign = Rect::new(point.x - 11.0, column.y + HOURS + HOUR_SIGN, 21.0, 21.0);
            parts::sign(canvas, hour.sky.icon(), sign, color_of(hour.sky, view));
            let name = Rect::new(point.x - 24.0, column.y + HOURS + HOUR_NAME, 48.0, 20.0);
            let (weight, ink) = if on { (Weight::Bold, desk.ink) } else { (Weight::Regular, desk.ink_soft) };
            let style = Style { weight, ..SMALL.aligned(Align::Center) };
            canvas.text(&hour_name(index, hour), name, style, ink);
        }
    }

    /// The name of the city, which opens the list of cities.
    fn paint_city(&self, canvas: &mut Canvas, view: &View, name: &str) {
        let Some(area) = self.place_of(&Spot::City).map(|place| place.area) else { return };
        let hovered = self.is_hovered(&Spot::City);
        parts::touch(canvas, area, SMALL_RADIUS, hovered, self.is_held(&Spot::City), view);
        let name_area = Rect::new(area.x + 6.0, area.y, area.w - 24.0, area.h);
        canvas.text(name, name_area, WORDS, if hovered { view.desk.ink } else { view.desk.ink_soft });
        if self.is_hot(Section::Weather) {
            let sign = Rect::new(area.right() - 20.0, area.y + 6.0, 13.0, 13.0);
            parts::sign(canvas, Icon::Down, sign, view.desk.ink_soft);
        }
    }

    /// A button with words, when it is there.
    fn paint_button(&self, canvas: &mut Canvas, view: &View, spot: &Spot, words: &str) {
        let Some(place) = self.place_of(spot).filter(|place| place.area.h > 30.0) else { return };
        let ground = if self.is_hovered(spot) { view.desk.band } else { view.desk.fill_strong };
        canvas.round(place.area, 9.0, ground);
        canvas.text(words, place.area, LABEL.aligned(Align::Center), view.desk.ink);
    }
}

fn again() -> &'static str {
    either("다시 불러오기", "Try again")
}

fn pick_first() -> &'static str {
    either("도시를 고르면 날씨가 여기에 보여요", "Choose a city to see its weather here")
}

fn city_width(canvas: &mut Canvas, name: &str) -> f32 {
    canvas.width(name, WORDS)
}

/// The large number, smaller in a narrow column.
fn number_style(canvas: &mut Canvas, degrees: i32, column: f32) -> Style {
    let style = |size| Style::new(size, Weight::Semibold).tracked(-0.065).tabular();
    let width = canvas.width(&format!("{degrees}°"), style(DEGREES));
    style(DEGREES * ((column - 112.0) / width).clamp(0.4, 1.0))
}

fn number_width(canvas: &mut Canvas, degrees: i32, column: f32) -> f32 {
    let style = number_style(canvas, degrees, column);
    canvas.width(&format!("{degrees}°"), style)
}

/// One line that becomes smaller, down to a size, before it is cut.
fn fitted(canvas: &mut Canvas, words: &str, area: Rect, style: Style, least: f32, ink: Color) {
    let width = canvas.width(words, style);
    let size = if width > area.w { (style.size * area.w / width * 0.99).max(least) } else { style.size };
    canvas.text(words, area, Style { size, ..style }, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_lie_as_in_the_picture() {
        let state = crate::demo::state_of(Some(crate::screens::Screen::Sheet), crate::state::Part::Usual, true);
        let points = points(state.weather.as_ref().unwrap(), 282.0);
        let near = |index: usize, x: f32, y: f32| (points[index].x - x).abs() < 0.1 && (points[index].y - HOURS - y).abs() < 0.1;
        assert!(near(0, 24.0, HIGH) && near(3, 165.0, LOW) && near(5, 259.0, HIGH + (LOW - HIGH) * 0.2), "{points:?}");
        let line = line(&points);
        assert!(line.windows(2).all(|pair| pair[1].x > pair[0].x));
        assert!(thick(&line, 3.0).len() == line.len() * 2);
    }
}
