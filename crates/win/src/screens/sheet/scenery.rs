//! 풍경 소리. The five landscapes and how loud each of their sounds is. The picture in full has a screen of its own.

use super::Sheet;
use super::columns::{Branch, Card, Top};
use super::layout::*;
use super::pen::{self, Button};
use super::places::{Deed, Spot, Zone};
use crate::assets;
use crate::panel::{Cx, View};
use crate::parts;
use crate::scenery::Scene;
use crate::words::{self, either};
use std::sync::Arc;
use trellis_files::api::Picture;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::desk::ROW_HEIGHT;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;

/// A picture at the size of the details, from a worker.
pub struct Drawn(pub Scene, pub Option<Arc<Picture>>);

/// Where the sliders begin, and the room for the number at the right.
const TRACK: f32 = 150.0;
const NUMBER: f32 = 50.0;
/// Between the first row and the sounds, and between the sounds and the switches.
const APART: f32 = 8.0;

impl Sheet {
    pub(super) fn scene_kinds(&mut self, view: &View) -> Vec<Branch> {
        let scenery = &view.state.scenery;
        let index = Scene::ALL.iter().position(|scene| *scene == scenery.scene).unwrap_or(0);
        self.branch[super::places::Section::Scenery.index()] = index;
        let branch = |scene: Scene| {
            let icon = match scene {
                Scene::Hill => Icon::Waves,
                Scene::Greenhouse => Icon::Glasshouse,
                Scene::Crossing => Icon::Tram,
                Scene::Rooftop => Icon::City,
                Scene::Alley => Icon::LeafLine,
            };
            let plays = scenery.playing && scene == scenery.scene;
            Branch::new(icon, scene.name(), if plays { either("재생 중", "On") } else { "" })
        };
        Scene::ALL.into_iter().map(branch).collect()
    }

    fn mixer_rows(&self, view: &View) -> (Rect, Vec<Rect>, [Rect; 2]) {
        let list = self.frame.list;
        let row = |y: f32, h: f32| Rect::new(list.x, y, list.w, h);
        let first = row(list.y, BRANCH);
        let count = view.state.scenery.spots().len();
        let sounds: Vec<Rect> = (0..count).map(|index| row(first.bottom() + APART + SOUND * index as f32, SOUND)).collect();
        let below = sounds.last().unwrap_or(&first).bottom() + APART;
        (first, sounds, [row(below, ROW_HEIGHT), row(below + ROW_HEIGHT, ROW_HEIGHT)])
    }

    pub(super) fn lay_mixer(&mut self, view: &View) {
        let (first, sounds, [sleep, duck]) = self.mixer_rows(view);
        let play = Rect::new(first.x + 24.0, first.center().y, 0.0, 0.0).centered(FOOT_PLAY, FOOT_PLAY);
        self.put(Zone::List, Spot::PlayScenery, play);
        self.put(Zone::List, Spot::SceneryVolume, track(first));
        for (index, row) in sounds.into_iter().enumerate() {
            self.put(Zone::List, Spot::SoundOn(index), Rect::new(row.x, row.y + INSET, TRACK - 12.0, row.h - INSET * 2.0));
            self.put(Zone::List, Spot::Sound(index), track(row));
        }
        self.put(Zone::List, Spot::Sleep, sleep);
        self.put(Zone::List, Spot::Duck, duck);
    }

    pub(super) fn paint_mixer(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let desk = view.desk;
        let scenery = &view.state.scenery;
        let (first, sounds, [sleep, duck]) = self.mixer_rows(view);
        let number = |canvas: &mut Canvas, row: Rect, volume: u8| {
            pen::ending(canvas, &volume.to_string(), Rect { w: row.w - 14.0, ..row }, pen::fact(view), desk.ink_soft);
        };
        let center = Point { x: first.x + 24.0, y: first.center().y };
        let (hovered, held) = self.state_of(&Spot::PlayScenery);
        let ground = if hovered { desk.chosen.mix(desk.accent, 0.3) } else { desk.chosen };
        canvas.circle(center, FOOT_PLAY / 2.0 - if held { 1.0 } else { 0.0 }, ground);
        let icon = if scenery.playing { Icon::Pause } else { Icon::Play };
        pen::sign(canvas, icon, center, FOOT_PLAY * 0.5, desk.chosen_ink);
        let name = Rect::new(first.x + 49.0, first.y, TRACK - 58.0, first.h);
        canvas.text(either("전체", "All"), name, parts::strong(), desk.ink);
        pen::volume(canvas, view, track(first), f32::from(scenery.volume) / 100.0, !scenery.playing);
        number(canvas, first, scenery.volume);

        let places = scenery.scene.places();
        for (index, ((row, sound), place)) in sounds.into_iter().zip(scenery.spots()).zip(&places).enumerate() {
            if row.overlap(area).is_empty() {
                continue;
            }
            if index > 0 {
                pen::hairline(canvas, view, row.x + 14.0, row.y, row.w - 28.0);
            }
            let ink = if sound.on { desk.ink } else { desk.ink_faint };
            pen::sign(
                canvas,
                place.icon,
                Point { x: row.x + 24.0, y: row.center().y },
                18.0,
                if sound.on { desk.accent } else { ink },
            );
            let name = Rect::new(row.x + 49.0, row.y, TRACK - 58.0, row.h);
            canvas.text(place.name(), name, pen::body(view), ink);
            pen::volume(canvas, view, track(row), f32::from(sound.volume) / 100.0, !sound.on);
            number(canvas, row, sound.volume);
        }
        let sleeps = either("한 시간 뒤 천천히 끄기", "Fade out after an hour");
        self.paint_switch(canvas, view, sleep, Icon::Moon, sleeps, scenery.sleep);
        let quieter = either("노래가 나오면 작게", "Softer while music plays");
        self.paint_switch(canvas, view, duck, Icon::Note, quieter, scenery.duck);
    }

    pub(super) fn scene_card(&self, view: &View) -> Option<Card> {
        let scenery = &view.state.scenery;
        let places = scenery.scene.places();
        let heard: Vec<&str> =
            places.iter().zip(scenery.spots()).filter(|(_, sound)| sound.on).map(|(place, _)| place.name()).collect();
        let heard = if heard.is_empty() { either("모두 꺼져 있어요", "All are off").to_owned() } else { heard.join(", ") };
        let state = match (scenery.playing, scenery.sleeps_at) {
            (false, _) => super::desks::rests().to_owned(),
            (true, Some(minute)) if words::is_korean() => format!("{}에 꺼져요", words::clock(minute)),
            (true, Some(minute)) => format!("Until {}", words::clock(minute)),
            (true, None) => either("재생 중", "Playing").to_owned(),
        };
        let top = match self.scenes.get(&scenery.scene) {
            Some(Some(picture)) => Top::Photo(picture.clone()),
            _ => Top::Blank(None),
        };
        let facts = vec![(either("들리는 소리", "Sounds"), heard), (either("지금", "Now"), state)];
        Some(Card { top, title: scenery.scene.title().to_owned(), note: String::new(), facts })
    }

    pub(super) fn scene_deeds(&self) -> Vec<(Deed, Button)> {
        vec![(Deed::Enlarge, Button::main(either("풍경 전체로 보기", "Show the whole scenery")))]
    }

    pub(super) fn fetch_scene(&mut self, cx: &mut Cx) {
        let scene = cx.view.state.scenery.scene;
        if self.scenes.contains_key(&scene) || self.frame.flat {
            return;
        }
        self.scenes.insert(scene, None);
        let (scale, wide) = (cx.view.scale, self.frame.details.w);
        let (wide, high) = ((wide * scale).round() as u32, (PREVIEW * scale).round() as u32);
        cx.orders.work(move || Drawn(scene, assets::wallpaper(scene, wide, high).ok()));
    }
}

fn track(row: Rect) -> Rect {
    Rect::new(row.x + TRACK, row.y, row.w - TRACK - NUMBER, row.h)
}
