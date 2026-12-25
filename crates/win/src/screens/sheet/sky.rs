//! 날씨. The cities to choose from, the hours to come as a line and as rows, and the day in figures.

use super::Sheet;
use super::columns::{Branch, Card};
use super::pen::{self, Button, Look};
use super::places::{Deed, Section};
use crate::panel::View;
use crate::parts;
use crate::state::State;
use crate::weather::{CITIES, City, Hour, Weather};
use crate::words::{self, either};
use std::time::Duration;
use tsuta_shell::system::network::Reach;
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::desk::ROW_HEIGHT;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::outline::Corner;

/// The keys rest this long on a city before its weather is asked for.
pub(super) const REST: Duration = Duration::from_millis(450);
/// The present weather above the line, and the line with its figures.
const NOW: f32 = 76.0;
const LINE: f32 = 122.0;
/// The highest and the lowest point of the line, from its top.
const HIGH: f32 = 34.0;
const LOW: f32 = 82.0;
/// A smaller range of degrees is not drawn as large as this one.
const RANGE: f32 = 4.0;

/// 지금, 자정, 9시.
pub(super) fn hour_name(index: usize, hour: &Hour) -> String {
    match (index, hour.hour % 24) {
        (0, _) => words::now().to_owned(),
        (_, 0) if words::is_korean() => "자정".to_owned(),
        (_, hour) => words::hour(hour),
    }
}

fn is_same(one: &City, other: &City) -> bool {
    (one.latitude, one.longitude) == (other.latitude, other.longitude)
}

/// The cities of the first column. One that was written into the settings by hand comes first.
fn cities(state: &State) -> Vec<City> {
    let known = CITIES.iter().map(|known| known.city());
    let own = state.settings.city.iter().filter(|city| !CITIES.iter().any(|known| is_same(&known.city(), city))).cloned();
    own.chain(known).collect()
}

/// The city of a row, unless it is the chosen one.
pub(super) fn city_at(state: &State, branch: usize) -> Option<City> {
    let city = cities(state).into_iter().nth(branch)?;
    let chosen = state.settings.city.as_ref().is_some_and(|chosen| is_same(chosen, &city));
    (!chosen).then_some(city)
}

/// The places of the hours on the line.
fn points(weather: &Weather, area: Rect) -> Vec<Point> {
    let degrees = || weather.hours.iter().map(|hour| hour.degrees as f32);
    let (least, most) = (degrees().fold(f32::MAX, f32::min), degrees().fold(f32::MIN, f32::max));
    let step = (area.w - 60.0) / (weather.hours.len().max(2) - 1) as f32;
    let place = |(index, degrees): (usize, f32)| Point {
        x: area.x + 30.0 + index as f32 * step,
        y: area.y + LOW - (degrees - least) * (LOW - HIGH) / (most - least).max(RANGE),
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
    /// Whether nothing can be expected any more.
    pub(super) fn weather_failed(&self, view: &View) -> bool {
        let state = view.state;
        state.settings.city.is_some()
            && state.weather.is_none()
            && (state.network.reach != Reach::Internet || self.weather_until.is_none_or(|until| until <= view.now))
    }

    /// The rows of the cities. The outline is at the chosen one, unless the keys went on just now.
    pub(super) fn cities(&mut self, view: &View) -> Vec<Branch> {
        let state = view.state;
        let cities = cities(state);
        let chosen = state.settings.city.as_ref().and_then(|city| cities.iter().position(|known| is_same(known, city)));
        if self.city_at.is_none() {
            self.branch[Section::Sky.index()] = chosen.unwrap_or(0);
        }
        let row = |(index, city): (usize, City)| match state.weather.as_ref().filter(|_| Some(index) == chosen) {
            Some(weather) => Branch::new(weather.now.sky.icon(), city.name, format!("{}°", weather.now.degrees)),
            None => Branch::new(Icon::City, city.name, ""),
        };
        cities.into_iter().enumerate().map(row).collect()
    }

    fn weather<'a>(&self, view: &View<'a>) -> Option<&'a Weather> {
        view.state.weather.as_ref().filter(|weather| !weather.hours.is_empty())
    }

    pub(super) fn hours_shown(&self, view: &View) -> Vec<u64> {
        self.weather(view).map_or(Vec::new(), |weather| (0..weather.hours.len() as u64).collect())
    }

    /// Everything above the rows of the hours. A low pane has no room for the line.
    pub(super) fn sky_high(&self, view: &View) -> f32 {
        let list = self.frame.list.h;
        match self.weather(view) {
            Some(_) if list >= NOW + LINE + ROW_HEIGHT * 3.0 => NOW + LINE,
            Some(_) => NOW,
            None => list,
        }
    }

    pub(super) fn paint_sky(&self, canvas: &mut Canvas, view: &View, above: Rect) {
        let desk = view.desk;
        let Some(weather) = self.weather(view) else {
            let (words, hint) = self.missing_sky(view);
            return pen::nothing(canvas, view, above, words, hint);
        };
        let index = self.chosen().map_or(0, |key| key as usize).min(weather.hours.len() - 1);
        let hour = &weather.hours[index];
        let large = Style::new(44.0, Weight::Semibold).tabular().tracked(-0.03);
        let degrees = format!("{}°", hour.degrees);
        let place = Rect::new(above.x + 14.0, above.y - 2.0, above.w - 28.0, 52.0);
        pen::label(canvas, &degrees, place, large, desk.ink);
        let left = place.x + canvas.width(&degrees, large) + 14.0;
        let beside = Rect::new(left, above.y + 5.0, place.right() - left, 20.0);
        let name =
            if index == 0 { hour.sky.name().to_owned() } else { format!("{} {}", hour_name(index, hour), hour.sky.name()) };
        canvas.text(&name, beside, Style { size: 15.0, ..parts::strong() }, desk.ink);
        canvas.text(&words::feels(hour.feels), beside.moved(0.0, 20.0), pen::fact(view), desk.ink_soft);
        let outlook = Rect::new(place.x, above.y + 50.0, place.w, 20.0);
        canvas.text(&weather.outlook, outlook, pen::body(view), desk.ink_soft);
        if above.h >= NOW + LINE {
            self.paint_line(canvas, view, weather, Rect { y: above.y + NOW, h: LINE, ..above }, index);
        }
    }

    fn paint_line(&self, canvas: &mut Canvas, view: &View, weather: &Weather, area: Rect, chosen: usize) {
        let desk = view.desk;
        let points = points(weather, area);
        if points.len() > 1 {
            let line = line(&points);
            let ground = area.y + LOW + 12.0;
            let ends = [line[line.len() - 1], line[0]].map(|end| Point { x: end.x, y: ground });
            let hill: Vec<Corner> = line.iter().chain(&ends).map(|at| Corner { at: *at, radius: 0.0 }).collect();
            if let Some(hill) = canvas.shape_of(&hill) {
                canvas.fill_shape(&hill, desk.theme.open.fade(0.55));
            }
            if let Some(line) = canvas.shape_of(&thick(&line, 3.0)) {
                canvas.fill_shape(&line, desk.accent);
            }
        }
        for (index, (point, hour)) in points.iter().zip(&weather.hours).enumerate() {
            let on = index == chosen;
            canvas.circle(*point, if on { 5.5 } else { 3.0 }, desk.accent);
            if on {
                canvas.circle(*point, 2.6, desk.sheet);
            }
            let middle = |style: Style| style.aligned(Align::Center);
            let style = if on { parts::strong() } else { pen::fact(view) };
            let degrees = Rect::new(point.x - 22.0, point.y - 26.0, 46.0, 18.0);
            pen::label(canvas, &format!("{}°", hour.degrees), degrees, middle(style), desk.ink);
            let name = Rect::new(point.x - 28.0, area.y + LOW + 15.0, 56.0, 18.0);
            pen::label(
                canvas,
                &hour_name(index, hour),
                name,
                middle(pen::small(view)),
                if on { desk.ink } else { desk.ink_soft },
            );
        }
    }

    pub(super) fn paint_hour_row(&self, canvas: &mut Canvas, view: &View, key: u64, row: Rect, look: Look) {
        let Some((weather, hour)) = self.weather(view).and_then(|weather| Some((weather, weather.hours.get(key as usize)?)))
        else {
            return;
        };
        let middle = row.center().y;
        let color = if look.chosen { look.ink } else { pen::color_of(hour.sky, view) };
        pen::sign(canvas, hour.sky.icon(), Point { x: row.x + 24.0, y: middle }, 17.0, color);
        let name = Rect::new(row.x + 49.0, row.y, 62.0, row.h);
        pen::label(canvas, &hour_name(key as usize, hour), name, look.style(view), look.ink);
        let from_now = hour.hour.saturating_sub(weather.now.hour);
        let sky = Rect::new(name.right() + 6.0, row.y, row.w - 240.0, row.h);
        let words = if key > 0 && hour.hour >= 24 && from_now > 0 {
            format!("{}, {}", hour.sky.name(), either("내일", "tomorrow"))
        } else {
            hour.sky.name().to_owned()
        };
        canvas.text(&words, sky, pen::fact(view), look.soft);
        let degrees = Rect::new(row.x, row.y, row.w - 14.0, row.h);
        pen::ending(canvas, &format!("{}°", hour.degrees), degrees, look.style(view), look.ink);
        pen::ending(canvas, &words::feels(hour.feels), Rect { w: degrees.w - 44.0, ..degrees }, pen::small(view), look.soft);
    }

    pub(super) fn sky_card(&self, view: &View) -> Option<Card> {
        let state = view.state;
        let city = state.settings.city.as_ref()?;
        let mut facts = Vec::new();
        if let Some(day) = state.weather.as_ref().and_then(|weather| weather.day) {
            facts.push((either("최고", "High"), format!("{}°", day.high)));
            facts.push((either("최저", "Low"), format!("{}°", day.low)));
            facts.push((either("습도", "Humidity"), format!("{}%", day.humidity)));
            facts.push((either("바람", "Wind"), format!("{} km/h", day.wind)));
            facts.push((either("해 뜸", "Sunrise"), words::clock(day.sunrise)));
            facts.push((either("해 짐", "Sunset"), words::clock(day.sunset)));
        }
        facts.push((either("자료", "Data"), "Open-Meteo.com, CC BY 4.0".to_owned()));
        Some(Card { title: city.name.clone(), facts, ..Card::default() })
    }

    pub(super) fn sky_deeds(&self, view: &View) -> Vec<(Deed, Button)> {
        if view.state.settings.city.is_none() {
            return Vec::new();
        }
        let again = Button::main(either("새로고침", "Refresh"));
        vec![(Deed::Again, again), (Deed::Remove, Button::new(words::no_weather()))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmer_hours_lie_higher_on_the_line() {
        let state = crate::demo::state_of(Some(crate::screens::Screen::Sheet), crate::state::Part::Usual, false);
        let area = Rect::new(368.0, 90.0, 392.0, LINE);
        let weather = state.weather.as_ref().unwrap();
        let points = points(weather, area);
        let warmest = (0..points.len()).max_by_key(|index| weather.hours[*index].degrees).unwrap();
        assert_eq!(points[warmest].y, area.y + HIGH);
        assert!(points[0].x == area.x + 30.0 && points[points.len() - 1].x == area.right() - 30.0);
        let line = line(&points);
        assert!(line.windows(2).all(|pair| pair[1].x > pair[0].x));
        assert!(thick(&line, 3.0).len() == line.len() * 2);
    }

    #[test]
    fn an_own_city_comes_first() {
        let mut state = crate::demo::state(false);
        assert_eq!(cities(&state).len(), CITIES.len());
        assert!(city_at(&state, 0).is_none() && city_at(&state, 1).is_some());
        state.settings.city = Some(City { name: "거제".to_owned(), latitude: 34.88, longitude: 128.62 });
        assert_eq!((cities(&state).len(), &*cities(&state)[0].name), (CITIES.len() + 1, "거제"));
    }
}
