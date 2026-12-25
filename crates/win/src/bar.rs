//! The glass bar along the edge of the screen. It lays its parts out again after every change and paints only those
//! that look different.

use crate::menu::{Item as Entry, Menu};
use crate::panel::*;
use crate::parts::{bold, sign, text};
use crate::screens::Screen;
use crate::settings::ThemeChoice;
use crate::state::{App, Command, Hint, Part, State, What};
use crate::weather::CITIES;
use crate::words;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tsuta_shell::system::media::MediaWish;
use tsuta_shell::system::network::{Reach, Way};
use tsuta_shell::system::quiet::Quiet;
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::desk::ROW_RADIUS;
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::figures::{Figures, Number};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion, Ring};
use tsuta_ui::motion::Curve;

/// Parts of the bar.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    Weather,
    Song,
    PlayPause,
    Resume,
    Notes,
    Clips,
    Capture,
    Start,
    /// By the key of the program.
    App(String),
    /// Programs there is no room for.
    Rest,
    Sharing,
    Processor,
    Memory,
    Graphics,
    More,
    Typing,
    Network,
    Battery,
    Sound,
    Clock,
    Alerts,
}

struct Spot {
    piece: Piece,
    /// What reacts to the pointer.
    area: Rect,
    /// What is seen.
    body: Rect,
    /// Changes when it looks different.
    look: u64,
}

const ICON: f32 = 27.0;
const GAP: f32 = 15.0;
const NARROW: f32 = 6.0;
/// The pointer rests so long before a preview comes, and is away so long before it goes.
const LINGER: Duration = Duration::from_millis(350);
const LEAVES: Duration = Duration::from_millis(250);
/// A program is moved, once the pointer went so far.
const DRAG: f32 = 6.0;
/// One notch of the wheel.
const NOTCH: f32 = 0.02;

/// Between the time and the day.
const DAY_GAP: f32 = 8.0;
const GAUGES: [Piece; 3] = [Piece::Processor, Piece::Memory, Piece::Graphics];

/// What changes while nobody touches the bar. It lies above the painted picture, and Windows moves it, so that a new
/// minute or another load paints nothing.
struct Dials {
    small: Figures,
    large: Figures,
    gauges: Vec<Dial>,
    clock: Number,
}

struct Dial {
    ring: Layer,
    number: Number,
    /// The middle and how full the ring is.
    shown: Option<(Point, f32)>,
}

pub struct Bar {
    /// Only windows, clock and bell, for the other monitors.
    slim: bool,
    spots: Vec<Spot>,
    /// Programs that did not fit.
    rest: Vec<String>,
    over: Option<Piece>,
    touch: Option<Layer>,
    dials: Option<Dials>,
    /// Where the touch lies and whether it is pressed.
    touched: Option<(Rect, bool)>,
    pressed: Option<(Piece, Button)>,
    from: Point,
    moved: bool,
    /// When the preview should change to what is under the pointer.
    hint_at: Option<Instant>,
    /// Part of a notch that a touch pad has sent so far.
    turned: f32,
    watching: bool,
}

impl Bar {
    pub fn new(slim: bool) -> Bar {
        Bar {
            slim,
            spots: Vec::new(),
            rest: Vec::new(),
            over: None,
            touch: None,
            dials: None,
            touched: None,
            pressed: None,
            from: Point::default(),
            moved: false,
            hint_at: None,
            turned: 0.0,
            watching: false,
        }
    }

    pub fn spot(&self, piece: &Piece) -> Option<Rect> {
        self.spots.iter().find(|spot| spot.piece == *piece).map(|spot| spot.area)
    }

    /// Every part with its place, for examples.
    pub fn pieces(&self) -> impl Iterator<Item = (&Piece, Rect)> {
        self.spots.iter().map(|spot| (&spot.piece, spot.area))
    }

    fn piece_at(&self, at: Point) -> Option<Piece> {
        self.spots.iter().find(|spot| spot.area.contains(at)).map(|spot| spot.piece.clone())
    }

    fn lay_out(&self, canvas: &mut Canvas, view: &View) -> (Vec<Spot>, Vec<String>) {
        let room = view.area;
        // When it gets narrow, the parts that say the least go first.
        for less in 0..5 {
            let left = if self.slim { Vec::new() } else { self.left(canvas, view.state, less) };
            let right = self.right(canvas, view, less);
            let begin = left.last().map_or(room.x + 14.0, |(_, area)| area.right());
            let end = right.first().map_or(room.right() - 16.0, |(_, area)| area.x);
            let apps = self.apps(view);
            let fixed = usize::from(!self.slim);
            let count = apps.len() + fixed;
            let width = |gap: f32, count: usize| ICON * count as f32 + gap * count.saturating_sub(1) as f32;
            let free = end - begin - 40.0;
            let gap = if count < 2 { GAP } else { ((free - ICON * count as f32) / (count - 1) as f32).clamp(NARROW, GAP) };
            let fits = ((free + gap) / (ICON + gap)).max(0.0) as usize;
            if less < 4 && fits < count.min(6) {
                continue;
            }
            // One place is for the sign that opens the rest.
            let seen = if fits >= count { apps.len() } else { fits.saturating_sub(fixed + 1) };
            let rest = apps[seen..].iter().map(|app| app.key.clone()).collect::<Vec<_>>();
            let shown = seen + fixed + usize::from(!rest.is_empty());
            let whole = width(gap, shown);
            let middle = room.x + (room.w - 2.0) / 2.0;
            let x = (middle - whole / 2.0).min(end - 20.0 - whole).max(begin + 20.0);
            let mut pieces = Vec::new();
            pieces.extend((!self.slim).then_some(Piece::Start));
            pieces.extend(apps[..seen].iter().map(|app| Piece::App(app.key.clone())));
            pieces.extend((!rest.is_empty()).then_some(Piece::Rest));
            let top = room.y + (room.h - ICON) / 2.0;
            let mut spots = Vec::new();
            for (piece, area) in left {
                spots.push(self.spot_of(piece, area, area, view));
            }
            for (index, piece) in pieces.into_iter().enumerate() {
                let body = Rect::new(x + index as f32 * (ICON + gap), top, ICON, ICON);
                let area = Rect::new(body.x - gap / 2.0, room.y, ICON + gap, room.h);
                spots.push(self.spot_of(piece, area, body, view));
            }
            for (piece, body) in right {
                // The space between two parts belongs to both, so there is no dead place.
                let area = Rect::new(body.x - 6.5, room.y, body.w + 13.0, room.h);
                spots.push(self.spot_of(piece, area, body, view));
            }
            if let Some(last) = spots.last_mut() {
                last.area.w = room.right() - last.area.x;
            }
            return (spots, rest);
        }
        (Vec::new(), Vec::new())
    }

    fn left(&self, canvas: &mut Canvas, state: &State, less: usize) -> Vec<(Piece, Rect)> {
        let mut sizes = Vec::new();
        let weather = match weather_words(state) {
            (Some(degrees), name) => canvas.width(&degrees, bold(13.0)) + 8.0 + canvas.width(&name, text(13.0)),
            (None, name) => canvas.width(&name, text(13.0)),
        };
        sizes.push((Piece::Weather, 18.0 + 8.0 + weather));
        if let Some(song) = &state.song {
            let title = canvas.width(&song.title, bold(13.0)).min(180.0);
            sizes.push((Piece::Song, if less >= 3 { 24.0 } else { 24.0 + 8.0 + title }));
            sizes.push((Piece::PlayPause, 15.0));
        }
        let resume = if less >= 2 { 0.0 } else { 8.0 + canvas.width(words::resume(), bold(13.0)) };
        sizes.push((Piece::Resume, 17.0 + resume));
        sizes.extend([Piece::Notes, Piece::Clips, Piece::Capture].map(|piece| (piece, 17.0)));
        let mut x = 14.0;
        let place = |(piece, width): (Piece, f32)| {
            let area = Rect::new(x, 5.0, width + 20.0, 34.0);
            x = area.right() + 4.0;
            (piece, area)
        };
        sizes.into_iter().map(place).collect()
    }

    fn right(&self, canvas: &mut Canvas, view: &View, less: usize) -> Vec<(Piece, Rect)> {
        let state = view.state;
        let mut sizes = Vec::new();
        if !self.slim {
            if state.tidying.sharing {
                sizes.push((Piece::Sharing, 15.0 + 7.0 + canvas.width(words::sharing(), bold(13.0)) + 22.0));
            }
            if state.settings.gauges && less < 1 {
                for piece in GAUGES {
                    if let Some(gauge) = gauge(&piece, state) {
                        let words = canvas.width(&gauge.name, text(12.0)) + canvas.width(gauge.room(), text(12.0));
                        sizes.push((piece, 22.0 + 7.0 + words));
                    }
                }
            }
            sizes.push((Piece::More, 13.0));
            if let Some(typing) = typing(state) {
                sizes.push((Piece::Typing, canvas.width(&typing, bold(13.0)).max(13.0)));
            }
            sizes.push((Piece::Network, 17.0));
            if let Some(battery) = state.power.as_ref().and_then(|power| power.battery.as_ref()) {
                let words = format!("{}%", battery.percent);
                sizes.push((Piece::Battery, 17.0 + 5.0 + canvas.width(&words, text(12.0))));
            }
            sizes.push((Piece::Sound, 17.0));
        }
        let clock = Clock::of(state);
        let day = if less >= 4 { 0.0 } else { DAY_GAP + canvas.width(&clock.day, text(13.0)) };
        sizes.push((Piece::Clock, clock.width(canvas) + day));
        sizes.push((Piece::Alerts, 17.0));
        let mut x = view.area.right() - 16.0;
        let mut areas = Vec::new();
        for (piece, width) in sizes.into_iter().rev() {
            x -= width;
            areas.push((piece, Rect::new(x, 0.0, width, view.area.h)));
            x -= 13.0;
        }
        areas.reverse();
        areas
    }

    /// The programs of this bar.
    fn apps<'a>(&self, view: &View<'a>) -> Vec<&'a App> {
        let here = |app: &&App| !self.slim || app.windows.iter().any(|window| window.monitor == view.room.monitor);
        view.state.apps.iter().filter(here).collect()
    }

    fn spot_of(&self, piece: Piece, area: Rect, body: Rect, view: &View) -> Spot {
        let state = view.state;
        let mut look = DefaultHasher::new();
        let hash = &mut look;
        [body.x, body.w].map(f32::to_bits).hash(hash);
        match &piece {
            Piece::Weather => {
                weather_words(state).hash(hash);
                state.weather.as_ref().map(|weather| weather.now.sky.icon() as usize).hash(hash);
                self.is_lit(&piece, state).hash(hash);
            }
            Piece::Song => {
                let song = state.song.as_ref();
                song.map(|song| (&song.title, song.cover.as_ref().map(address))).hash(hash);
            }
            Piece::PlayPause => state.song.as_ref().map(|song| song.playing).hash(hash),
            Piece::App(key) => {
                if let Some(app) = state.app(key) {
                    (app.icon.as_ref().map(address), app.windows.len().min(1), app.is_active(), app.wants_attention()).hash(hash);
                }
            }
            Piece::Processor | Piece::Memory | Piece::Graphics => gauge(&piece, state).map(|gauge| gauge.name).hash(hash),
            Piece::Typing => typing(state).hash(hash),
            Piece::Network => (network(state) as usize).hash(hash),
            Piece::Battery => {
                let battery = state.power.as_ref().and_then(|power| power.battery.as_ref());
                battery.map(|battery| (battery.percent, battery.charging)).hash(hash);
            }
            Piece::Sound => (state.sounds.muted, self.is_lit(&piece, state)).hash(hash),
            Piece::Clock => {
                let clock = Clock::of(state);
                (clock.before, clock.figures.len(), clock.after, clock.day).hash(hash);
            }
            Piece::Alerts => is_quiet(state).hash(hash),
            _ => self.is_lit(&piece, state).hash(hash),
        }
        Spot { piece, area, body, look: look.finish() }
    }

    /// The ground of a part that is lit or touched.
    fn ground(spot: &Spot, height: f32) -> Rect {
        let body = spot.body;
        if body.h == height {
            // Parts on the right have no ground of their own until they are touched.
            Rect::new(body.x - 7.0, (height - 31.0) / 2.0, body.w + 14.0, 31.0)
        } else if matches!(spot.piece, Piece::App(_) | Piece::Start | Piece::Rest) {
            body.inset(-4.0, -4.0)
        } else {
            body
        }
    }

    /// Lays the touch over the part under the pointer. It is a layer, so pointing at the bar paints nothing.
    fn touch(&mut self, cx: &mut Cx) {
        let over = self.over.as_ref().filter(|piece| **piece != Piece::Sharing);
        let spot = over.and_then(|over| self.spots.iter().find(|spot| spot.piece == *over));
        let pressed = over.is_some_and(|over| self.pressed.as_ref().is_some_and(|(pressed, _)| pressed == over));
        let wanted = spot.map(|spot| (Self::ground(spot, cx.area.h), pressed));
        let Some(touch) = self.touch.as_ref().filter(|_| wanted != self.touched) else { return };
        if let Some((area, pressed)) = wanted {
            if self.touched.is_none_or(|(known, _)| known != area) {
                touch.move_to(Point { x: area.x, y: area.y }, Motion::AT_ONCE);
                touch.size_to(area.w, area.h, Motion::AT_ONCE);
            }
            let strength = if pressed { 1.0 } else { cx.desk.fill.a / cx.desk.fill_strong.a };
            touch.fade_to(strength, Motion::AT_ONCE);
        } else {
            touch.fade_to(0.0, Motion::new(120, Curve::EVEN));
        }
        self.touched = wanted;
    }

    /// Whether the screen behind a part is open.
    fn is_lit(&self, piece: &Piece, state: &State) -> bool {
        match piece {
            Piece::Resume => state.is_open(Screen::Resume),
            Piece::Sound => state.is_open(Screen::Sound),
            _ => false,
        }
    }

    /// Lays out again and asks to paint what looks different now.
    fn settle(&mut self, cx: &mut Cx) {
        let view = cx.view;
        let (spots, rest) = self.lay_out(cx.canvas, &view);
        let differs =
            |one: &Spot, others: &[Spot]| !others.iter().any(|other| other.piece == one.piece && other.look == one.look);
        let whole = |spot: &Spot| {
            let area = if spot.area.h < view.area.h { spot.area } else { around(spot.area, spot.body.inset(-9.0, 0.0)) };
            Rect::new(area.x, 0.0, area.w, view.area.h)
        };
        for area in spots.iter().filter(|spot| differs(spot, &self.spots)).map(whole) {
            cx.orders.repaint_area(area);
        }
        for area in self.spots.iter().filter(|spot| differs(spot, &spots)).map(whole) {
            cx.orders.repaint_area(area);
        }
        (self.spots, self.rest) = (spots, rest);
        self.touch(cx);
        self.turn_dials(cx);
    }

    fn turn_dials(&mut self, cx: &mut Cx) {
        let Some(mut dials) = self.dials.take() else { return };
        let body = |piece: &Piece| self.spots.iter().find(|spot| spot.piece == *piece).map(|spot| spot.body);
        let area = cx.area;
        let top = |size: f32| area.y + (area.h - text(size).line_height()) / 2.0;
        // While somebody watches, the numbers come every second and the rings glide.
        let motion = if self.watching { Motion::new(400, Curve::EVEN) } else { Motion::AT_ONCE };
        for (dial, piece) in dials.gauges.iter_mut().zip(&GAUGES) {
            let (Some(body), Some(gauge)) = (body(piece), gauge(piece, cx.state)) else {
                if dial.shown.take().is_some() {
                    dial.ring.fade_to(0.0, Motion::AT_ONCE);
                    dial.number.hide();
                }
                continue;
            };
            let middle = Point { x: body.x + 11.0, y: area.center().y };
            if dial.shown.is_none_or(|(known, _)| known != middle) {
                dial.ring.move_to(middle, Motion::AT_ONCE);
            }
            if dial.shown.is_none_or(|(_, known)| known != gauge.part) {
                dial.ring.part_to(gauge.part, motion);
                // Its round ends would leave a dot.
                dial.ring.fade_to(if gauge.part > 0.0 { 1.0 } else { 0.0 }, Motion::AT_ONCE);
            }
            dial.shown = Some((middle, gauge.part));
            let x = body.x + 29.0 + cx.canvas.width(&gauge.name, text(12.0));
            dials.small.show(cx.stage, &mut dial.number, &gauge.number, Point { x, y: top(12.0) });
        }
        match body(&Piece::Clock) {
            Some(body) => {
                let clock = Clock::of(cx.state);
                let x = body.x + cx.canvas.width(&clock.before, bold(13.0));
                dials.large.show(cx.stage, &mut dials.clock, &clock.figures, Point { x, y: top(13.0) });
            }
            None => dials.clock.hide(),
        }
        self.dials = Some(dials);
    }

    fn point_to(&mut self, piece: Option<Piece>, cx: &mut Cx) {
        if self.over == piece {
            return;
        }
        self.over = piece;
        let gauges = matches!(self.over, Some(Piece::Processor | Piece::Memory | Piece::Graphics));
        if gauges != self.watching {
            self.watching = gauges;
            cx.send(Command::WatchLoad(gauges));
        }
        let wait = match self.over.as_ref().and_then(|piece| self.hint(piece, cx.state)) {
            // The next preview comes at once while one is there.
            Some(_) if cx.state.hint.is_some() => Duration::ZERO,
            Some(_) => LINGER,
            None => LEAVES,
        };
        self.hint_at = Some(cx.now + wait);
        cx.wake_in(wait);
        self.touch(cx);
    }

    fn hint(&self, piece: &Piece, state: &State) -> Option<Hint> {
        let words = match piece {
            Piece::App(key) => return Some(Hint::App(key.clone())),
            Piece::Start => format!("{}  Alt+Space", words::start()),
            Piece::Weather => return None,
            Piece::Song => {
                let song = state.song.as_ref()?;
                if song.artist.is_empty() { song.title.clone() } else { format!("{}  {}", song.title, song.artist) }
            }
            Piece::Network if !state.network.name.is_empty() => state.network.name.clone(),
            Piece::Sound => words::volume(state.sounds.volume, state.sounds.muted),
            Piece::Resume | Piece::Sharing | Piece::Clock | Piece::Typing | Piece::Rest => return None,
            Piece::Processor | Piece::Memory | Piece::Graphics => return None,
            other => self.name(other, state),
        };
        Some(Hint::Words(words))
    }

    fn click(&mut self, piece: &Piece, button: Button, cx: &mut Cx) {
        if let Some(area) = self.spot(piece) {
            cx.orders.from(area);
        }
        self.hint_at = None;
        let sheet = |part| Command::Toggle(Screen::Sheet, part);
        let command = match (piece, button) {
            (Piece::App(key), _) => {
                let Some(app) = cx.state.app(key) else { return };
                match button {
                    Button::Left => press_app(app),
                    Button::Middle => Command::NewWindow(key.clone()),
                    Button::Right => Command::Menu(app_menu(app)),
                }
            }
            (Piece::Sound, Button::Right) => Command::Mute(!cx.state.sounds.muted),
            (_, Button::Right) => Command::Menu(own_menu(cx.state)),
            (_, Button::Middle) => return,
            (Piece::Weather, _) if cx.state.settings.city.is_none() => Command::Menu(city_menu(cx.state)),
            (Piece::Weather, _) => sheet(Part::Weather),
            (Piece::Song, _) => sheet(Part::Music),
            (Piece::PlayPause, _) => Command::Media(MediaWish::PlayPause),
            (Piece::Resume, _) => Command::Toggle(Screen::Resume, Part::Desks),
            (Piece::Notes, _) => sheet(Part::Notes),
            (Piece::Clips, _) => sheet(Part::Clips),
            (Piece::Capture, _) => Command::Capture,
            (Piece::Start, _) => Command::Toggle(Screen::Find, Part::Usual),
            (Piece::Rest, _) => Command::Menu(self.rest_menu(cx.state)),
            (Piece::Sharing, _) => Command::Share(false),
            (Piece::More, _) => Command::Menu(own_menu(cx.state)),
            (Piece::Network, _) => Command::NetworkSettings,
            (Piece::Sound, _) => Command::Toggle(Screen::Sound, Part::Usual),
            (Piece::Clock, _) => sheet(Part::Usual),
            (Piece::Alerts, _) => Command::Alerts,
            (Piece::Typing | Piece::Battery | Piece::Processor | Piece::Memory | Piece::Graphics, _) => return,
        };
        cx.send(Command::Hint(None));
        cx.send(command);
    }

    /// While a pinned program is dragged, it changes places with the one under the pointer.
    fn drag(&mut self, at: Point, cx: &mut Cx) {
        let Some((Piece::App(key), Button::Left)) = &self.pressed else { return };
        self.moved |= (at.x - self.from.x).abs() > DRAG;
        let Some(Piece::App(other)) = self.piece_at(at).filter(|_| self.moved) else { return };
        let pin = |key: &str| cx.state.app(key).and_then(|app| app.pin);
        if let (Some(from), Some(to)) = (pin(key), pin(&other))
            && from != to
        {
            cx.send(Command::MovePin { from, to });
        }
    }

    fn rest_menu(&self, state: &State) -> Menu {
        let apps = self.rest.iter().filter_map(|key| state.app(key));
        Menu { items: apps.map(|app| Entry::new(&*app.name, None, press_app(app)).ticked(app.is_active())).collect() }
    }

    fn name(&self, piece: &Piece, state: &State) -> String {
        let plain = match piece {
            Piece::Weather => {
                let (degrees, name) = weather_words(state);
                return degrees.map_or(name.clone(), |degrees| format!("{degrees} {name}"));
            }
            Piece::Song => return state.song.as_ref().map_or(String::new(), |song| song.title.clone()),
            Piece::App(key) => return state.app(key).map_or(String::new(), |app| app.name.clone()),
            Piece::Processor | Piece::Memory | Piece::Graphics => {
                return gauge(piece, state).map_or(String::new(), |gauge| gauge.name + &gauge.number);
            }
            Piece::Clock => {
                return format!("{} {}", words::clock(state.now.minute), words::day_short(state.now.date));
            }
            Piece::Battery => {
                let battery = state.power.as_ref().and_then(|power| power.battery.as_ref());
                return format!("{} {}%", words::battery(), battery.map_or(0, |battery| battery.percent));
            }
            Piece::PlayPause if state.song.as_ref().is_some_and(|song| song.playing) => words::pause(),
            Piece::PlayPause => words::play(),
            Piece::Resume => words::resume(),
            Piece::Notes => words::notes(),
            Piece::Clips => words::clipboard(),
            Piece::Capture => words::capture(),
            Piece::Start => words::start(),
            Piece::Rest | Piece::More => words::menu(),
            Piece::Sharing => words::sharing(),
            Piece::Typing => words::typing(),
            Piece::Network => words::network(),
            Piece::Sound => words::sound(),
            Piece::Alerts => words::alerts(),
        };
        plain.to_owned()
    }

    fn paint_spot(&self, canvas: &mut Canvas, spot: &Spot, view: &View) {
        let (state, desk, body) = (view.state, view.desk, spot.body);
        if self.is_lit(&spot.piece, state) {
            canvas.round(Self::ground(spot, view.area.h), ROW_RADIUS, desk.band);
        }
        let middle = view.area.center().y;
        let square = |x: f32, side: f32| Rect::new(x, middle - side / 2.0, side, side);
        let line = |x: f32, width: f32| Rect::new(x, view.area.y, width + 3.0, view.area.h);
        let inside = Rect::new(body.x + 10.0, body.y, body.w - 20.0, body.h);
        match &spot.piece {
            Piece::Weather => {
                let icon = state.weather.as_ref().map_or(Icon::Sunny, |weather| weather.now.sky.icon());
                sign(canvas, icon, square(inside.x, 18.0), desk.ink);
                let (degrees, name) = weather_words(state);
                let mut x = inside.x + 26.0;
                if let Some(degrees) = degrees {
                    let width = canvas.width(&degrees, bold(13.0));
                    canvas.text(&degrees, line(x, width), bold(13.0), desk.ink);
                    x += width + 8.0;
                }
                canvas.text(&name, line(x, inside.right() - x), text(13.0), desk.ink_soft);
            }
            Piece::Song => {
                let Some(song) = &state.song else { return };
                let cover = square(inside.x, 24.0);
                match &song.cover {
                    Some(picture) => canvas.picture(picture, cover, 5.0, 1.0),
                    None => {
                        canvas.round(cover, 5.0, desk.fill_strong);
                        sign(canvas, Icon::Note, cover.inset(4.5, 4.5), desk.ink);
                    }
                }
                let x = cover.right() + 8.0;
                if inside.right() > x {
                    canvas.text(&song.title, line(x, inside.right() - x), bold(13.0), desk.ink);
                }
            }
            Piece::PlayPause => {
                let playing = state.song.as_ref().is_some_and(|song| song.playing);
                sign(canvas, if playing { Icon::Pause } else { Icon::Play }, square(inside.x, 15.0), desk.ink);
            }
            Piece::Resume => {
                sign(canvas, Icon::Flow, square(inside.x, 17.0), desk.ink);
                let x = inside.x + 25.0;
                if inside.right() > x {
                    canvas.text(words::resume(), line(x, inside.right() - x), bold(13.0), desk.ink);
                }
            }
            Piece::Notes => sign(canvas, Icon::Edit, square(inside.x, 17.0), desk.ink),
            Piece::Clips => sign(canvas, Icon::Clipboard, square(inside.x, 17.0), desk.ink),
            Piece::Capture => sign(canvas, Icon::Capture, square(inside.x, 17.0), desk.ink),
            Piece::Start => canvas.emblem(if state.dark { Emblem::MarkDusk } else { Emblem::Mark }, body, 1.0),
            Piece::App(key) => {
                let Some(app) = state.app(key) else { return };
                if app.is_trellis() {
                    canvas.emblem(Emblem::Folder(Tone::Jade), body.inset(-0.5, -0.5), 1.0);
                } else if let Some(icon) = &app.icon {
                    canvas.picture(icon, body, 0.0, 1.0);
                } else {
                    canvas.round(body, 7.0, desk.fill_strong);
                    let first = app.name.chars().next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
                    canvas.text(&first, body, bold(13.0).aligned(Align::Center), desk.ink_soft);
                }
                if !app.windows.is_empty() {
                    let width = if app.is_active() { 17.0 } else { 9.0 };
                    let mark = Rect::new(body.center().x - width / 2.0, body.bottom() + 3.0, width, 3.0);
                    canvas.round(mark, 1.5, if app.wants_attention() { desk.warm } else { desk.accent });
                }
            }
            Piece::Rest => {
                sign(canvas, if view.room.at_bottom { Icon::Up } else { Icon::Down }, body.inset(6.0, 6.0), desk.ink_soft)
            }
            Piece::Sharing => {
                let chip = Rect::new(body.x, middle - 14.0, body.w, 28.0);
                canvas.round(chip, 7.0, desk.chosen);
                sign(canvas, Icon::Computer, square(chip.x + 11.0, 15.0), desk.chosen_ink);
                canvas.text(words::sharing(), line(chip.x + 33.0, chip.w - 41.0), bold(13.0), desk.chosen_ink);
            }
            Piece::Processor | Piece::Memory | Piece::Graphics => {
                // The rest of it moves, see [Dials].
                let Some(gauge) = gauge(&spot.piece, state) else { return };
                canvas.gauge(Point { x: body.x + 11.0, y: middle }, 0.0, desk);
                canvas.text(&gauge.name, line(body.x + 29.0, body.w - 29.0), text(12.0), desk.ink_soft);
            }
            Piece::More => {
                sign(canvas, if view.room.at_bottom { Icon::Down } else { Icon::Up }, square(body.x, 13.0), desk.ink_soft)
            }
            Piece::Typing => {
                let words = typing(state).unwrap_or_default();
                canvas.text(&words, line(body.x, body.w), bold(13.0), desk.ink);
            }
            Piece::Network => sign(canvas, network(state), square(body.x, 17.0), desk.ink),
            Piece::Battery => {
                let Some(battery) = state.power.as_ref().and_then(|power| power.battery.as_ref()) else { return };
                let low = battery.percent <= 15 && !battery.charging;
                sign(canvas, Icon::Battery, square(body.x, 17.0), if low { desk.warm } else { desk.ink });
                let words = format!("{}%", battery.percent);
                canvas.text(&words, line(body.x + 22.0, body.w - 22.0), text(12.0), desk.ink_soft);
            }
            Piece::Sound => {
                let icon = if state.sounds.muted { Icon::SpeakerOff } else { Icon::Speaker };
                sign(canvas, icon, square(body.x, 17.0), desk.ink);
            }
            Piece::Clock => {
                let clock = Clock::of(state);
                let width = clock.width(canvas);
                let after = canvas.width(&clock.after, bold(13.0));
                canvas.text(&clock.before, line(body.x, width), bold(13.0), desk.ink);
                canvas.text(&clock.after, line(body.x + width - after, after), bold(13.0), desk.ink);
                let x = body.x + width + DAY_GAP;
                if body.right() > x {
                    canvas.text(&clock.day, line(x, body.right() - x), text(13.0), desk.ink_soft);
                }
            }
            Piece::Alerts => {
                let icon = if is_quiet(state) { Icon::BellOff } else { Icon::Bell };
                sign(canvas, icon, square(body.x, 17.0), desk.ink);
            }
        }
    }
}

impl Panel for Bar {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        room.bar
    }

    fn manners(&self) -> Manners {
        Manners::QUIET
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        if view.state.melts(view.room.monitor) { Backdrop::None } else { Backdrop::Whole }
    }

    fn layers(&mut self, cx: &mut Cx) {
        self.spots.clear();
        let touch = cx.stage.plate(ICON, ICON, ROW_RADIUS, cx.desk.fill_strong);
        touch.fade_to(0.0, Motion::AT_ONCE);
        cx.stage.above.add(&touch);
        (self.touch, self.touched) = (Some(touch), None);
        let (stage, desk) = (cx.stage, cx.desk);
        let small = Figures::new(stage, cx.canvas, text(12.0), desk.ink_soft);
        let large = Figures::new(stage, cx.canvas, bold(13.0), desk.ink);
        let dial = |_: &Piece| {
            let (ring, number) = (stage.ring(Ring::new(8.0, 3.0, desk.accent)), small.number(stage));
            ring.fade_to(0.0, Motion::AT_ONCE);
            stage.above.add(&ring);
            stage.above.add(number.layer());
            Dial { ring, number, shown: None }
        };
        let gauges = if self.slim { Vec::new() } else { GAUGES.iter().map(dial).collect() };
        let clock = large.number(stage);
        stage.above.add(clock.layer());
        self.dials = Some(Dials { small, large, gauges, clock });
        self.settle(cx);
        cx.orders.repaint();
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            // The bar changes its ground when a sheet opens, and all colours with the theme.
            What::Screens | What::Settings => {
                self.settle(cx);
                cx.orders.repaint();
            }
            What::Clock
            | What::Windows
            | What::Icons
            | What::Song
            | What::Sounds
            | What::Network
            | What::Power
            | What::Input
            | What::Load
            | What::Quiet
            | What::Weather
            | What::Tidying => self.settle(cx),
            _ => {}
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        if !view.state.melts(view.room.monitor) {
            canvas.bar_ground(view.area, view.desk, view.state.ground, !view.room.at_bottom);
            if view.room.at_bottom {
                let height = 1.0f32.max(1.0 / canvas.scale());
                canvas.fill(Rect::new(view.area.x, view.area.y, view.area.w, height), view.desk.line);
            }
        }
        if self.spots.is_empty() {
            (self.spots, self.rest) = self.lay_out(canvas, view);
        }
        for spot in self.spots.iter().filter(|spot| !spot.area.inset(-9.0, 0.0).overlap(area).is_empty()) {
            self.paint_spot(canvas, spot, view);
        }
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(at) => {
                self.drag(at, cx);
                self.point_to(self.piece_at(at), cx);
            }
            Pointer::Down(at, button, _) => {
                self.over = self.piece_at(at);
                self.pressed = self.over.clone().map(|piece| (piece, button));
                (self.from, self.moved) = (at, false);
                self.touch(cx);
            }
            Pointer::Up(at, button) => {
                let pressed = self.pressed.take();
                self.over = self.piece_at(at);
                self.touch(cx);
                if let Some((piece, _)) =
                    pressed.filter(|(piece, first)| *first == button && !self.moved && self.over.as_ref() == Some(piece))
                {
                    self.click(&piece, button, cx);
                }
            }
            Pointer::Wheel(at, notches) if matches!(self.piece_at(at), Some(Piece::Sound)) => {
                self.turned += notches;
                let steps = self.turned.trunc();
                if steps != 0.0 {
                    self.turned -= steps;
                    if let Some(area) = self.spot(&Piece::Sound) {
                        cx.orders.from(area);
                    }
                    cx.send(Command::Hint(None));
                    cx.send(Command::VolumeBy(steps * NOTCH));
                }
            }
            Pointer::Wheel(..) => {}
            Pointer::Leave => {
                self.pressed = None;
                self.point_to(None, cx);
            }
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        match self.hint_at {
            Some(time) if time > cx.now => cx.orders.wake_at(time),
            Some(_) => {
                self.hint_at = None;
                let piece = self.over.as_ref().filter(|_| self.pressed.is_none());
                let hint = piece.and_then(|piece| self.hint(piece, cx.state));
                if hint.is_none() && cx.state.hint_held || hint == cx.state.hint {
                    return;
                }
                if let Some(area) = piece.and_then(|piece| self.spot(piece)) {
                    cx.orders.from(area);
                }
                cx.send(Command::Hint(hint));
            }
            None => {}
        }
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let name = |spot: &Spot| Named { area: spot.area, name: self.name(&spot.piece, view.state), role: Role::Button };
        self.spots.iter().map(name).collect()
    }

    /// Hovers over a part, by its name in the state or by the key of a program, like hover:word.
    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        let Some(wanted) = step.strip_prefix("hover:") else { return false };
        let piece = self.spots.iter().map(|spot| &spot.piece).find(|piece| match piece {
            Piece::App(key) => key == wanted,
            piece => format!("{piece:?}").eq_ignore_ascii_case(wanted),
        });
        let piece = piece.cloned();
        let found = piece.is_some();
        self.point_to(piece, cx);
        found
    }
}

fn address<T: ?Sized>(shared: &Arc<T>) -> usize {
    Arc::as_ptr(shared).cast::<()>() as usize
}

/// 7° and 서울 맑음, or only a word when there is no weather.
fn weather_words(state: &State) -> (Option<String>, String) {
    match &state.weather {
        Some(weather) => (Some(format!("{}°", weather.now.degrees)), format!("{} {}", weather.city, weather.now.sky.name())),
        None => (None, words::weather().to_owned()),
    }
}

/// The time with its figures apart from the words, and the day.
struct Clock {
    before: String,
    figures: String,
    after: String,
    day: String,
}

impl Clock {
    fn of(state: &State) -> Clock {
        let time = words::clock(state.now.minute);
        let is_figure = |letter: char| letter.is_ascii_digit() || letter == ':';
        let begin = time.find(is_figure).unwrap_or(time.len());
        let end = time.rfind(is_figure).map_or(begin, |place| place + 1);
        let part = |range: std::ops::Range<usize>| time[range].to_owned();
        Clock {
            before: part(0..begin),
            figures: part(begin..end),
            after: part(end..time.len()),
            day: words::day_short(state.now.date),
        }
    }

    /// Without the day.
    fn width(&self, canvas: &mut Canvas) -> f32 {
        [&self.before, &self.figures, &self.after].map(|text| canvas.width(text, bold(13.0))).iter().sum()
    }
}

/// A ring with its words.
struct Gauge {
    /// How full it is.
    part: f32,
    /// With the space behind it.
    name: String,
    number: String,
}

impl Gauge {
    /// The widest number of this length. One figure takes the room of two, so that the parts beside it stand still.
    fn room(&self) -> &str {
        if self.number.chars().count() < 3 { "00" } else { &self.number }
    }
}

fn gauge(piece: &Piece, state: &State) -> Option<Gauge> {
    let load = state.load.as_ref();
    let (name, part) = match piece {
        Piece::Processor => (words::processor(), load.map(|load| load.processor)),
        Piece::Memory => (words::memory(), load.map(|load| load.memory_used as f32 / load.memory.max(1) as f32)),
        // Not every PC tells how busy its graphics card is.
        Piece::Graphics if load.is_some_and(|load| load.graphics.is_none()) => return None,
        _ => (words::graphics(), load.and_then(|load| load.graphics)),
    };
    let part = part.map(words::percent);
    let number = part.map_or("–".to_owned(), |percent| percent.to_string());
    Some(Gauge { part: part.unwrap_or(0) as f32 / 100.0, name: format!("{name} "), number })
}

/// 가 or A, and for languages without the two states their short name.
fn typing(state: &State) -> Option<String> {
    let input = state.input.as_ref()?;
    Some(match input.hangul {
        Some(true) => "가".to_owned(),
        Some(false) => "A".to_owned(),
        None if input.language.starts_with("en") => "A".to_owned(),
        None => input.language.get(..2)?.to_uppercase(),
    })
}

fn network(state: &State) -> Icon {
    match (state.network.reach, state.network.way) {
        (Reach::Nothing, _) => Icon::Offline,
        (_, Way::Cable) => Icon::Cable,
        _ => Icon::Wifi,
    }
}

fn is_quiet(state: &State) -> bool {
    state.tidying.sharing || state.quiet != Quiet::Off
}

/// One window comes to the front or goes away. Several take turns.
fn press_app(app: &App) -> Command {
    let windows = &app.windows;
    match (windows.iter().position(|window| window.active), windows.len()) {
        (_, 0) => Command::NewWindow(app.key.clone()),
        (Some(at), 1) => Command::Minimize(windows[at].id),
        (Some(at), count) => Command::Bring(windows[(at + 1) % count].id),
        (None, _) => {
            let first = windows.iter().find(|window| window.attention).or(windows.iter().find(|window| !window.minimized));
            Command::Bring(first.unwrap_or(&windows[0]).id)
        }
    }
}

fn app_menu(app: &App) -> Menu {
    let mut items: Vec<Entry> = Vec::new();
    if app.windows.len() > 1 {
        let window = |open: &crate::state::Open| {
            let title = if open.title.is_empty() { words::untitled() } else { &open.title };
            Entry::new(title, None, Command::Bring(open.id)).ticked(open.active)
        };
        items.extend(app.windows.iter().map(window));
    }
    let new = Entry::new(words::new_window(), Some(Icon::Plus), Command::NewWindow(app.key.clone()));
    items.push(if items.is_empty() { new } else { new.apart() });
    items.push(match app.pin {
        Some(_) => Entry::new(words::unpin(), Some(Icon::Pin), Command::Unpin(app.key.clone())),
        None => Entry::new(words::pin(), Some(Icon::Pin), Command::Pin(app.key.clone())),
    });
    match &app.windows[..] {
        [] => {}
        [window] => items.push(Entry::new(words::close(), Some(Icon::Close), Command::CloseWindow(window.id)).apart()),
        _ => items.push(Entry::new(words::close_all(), Some(Icon::Close), Command::CloseApp(app.key.clone())).apart()),
    }
    Menu { items }
}

/// What can be chosen about Tsuta Win itself.
pub fn own_menu(state: &State) -> Menu {
    let theme = |name, choice| Entry::new(name, None, Command::Theme(choice)).ticked(state.settings.theme == choice);
    let share = state.tidying.sharing;
    let mut items = vec![
        theme(words::follow(), ThemeChoice::Follow),
        theme(words::light(), ThemeChoice::Light),
        theme(words::dark(), ThemeChoice::Dark),
        Entry::new(words::gauges(), None, Command::Gauges(!state.settings.gauges)).ticked(state.settings.gauges).apart(),
        Entry::new(words::share(), None, Command::Share(!share)).ticked(share),
        Entry::new(words::tidy(), Some(Icon::Desktops), Command::Open(Screen::Tidy, Part::Usual)).apart(),
        Entry::new(words::pick_city(), Some(Icon::Sunny), Command::Menu(city_menu(state))),
    ];
    if state.settings.city.is_some() {
        items.push(Entry::note(words::weather_source()));
    }
    items.push(Entry::new(words::quit(), Some(Icon::Power), Command::Quit).apart());
    Menu { items }
}

fn city_menu(state: &State) -> Menu {
    let chosen = state.settings.city.as_ref();
    let entry = |known: &crate::weather::Known| {
        let city = known.city();
        let ticked = chosen.is_some_and(|chosen| (chosen.latitude, chosen.longitude) == (city.latitude, city.longitude));
        Entry::new(known.name(), None, Command::City(Some(city))).ticked(ticked)
    };
    let mut items: Vec<Entry> = CITIES.iter().map(entry).collect();
    if chosen.is_some() {
        items.push(Entry::new(words::no_weather(), None, Command::City(None)).apart());
    }
    items.push(Entry::note(words::weather_source()));
    Menu { items }
}
