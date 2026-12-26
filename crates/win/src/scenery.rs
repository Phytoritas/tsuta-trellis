//! The pictures of 풍경 소리 with the sounds that live in them.

use crate::words::{self, either};
use serde::{Deserialize, Serialize};
use tsuta_audio::Sound;
use tsuta_ui::icons::Icon;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scene {
    #[default]
    Hill,
    Greenhouse,
    Crossing,
    Rooftop,
    Alley,
}

/// Where a sound lives in its picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub sound: Sound,
    pub icon: Icon,
    /// Place on a picture of 1600 by 900.
    pub x: f32,
    pub y: f32,
    /// Radius of the ring at full volume.
    pub most: f32,
    korean: &'static str,
    english: &'static str,
    volume: u8,
    on: bool,
}

impl Place {
    pub fn name(&self) -> &'static str {
        either(self.korean, self.english)
    }

    /// Radius of the ring at a volume from 0 to 100.
    pub fn radius(&self, volume: u8) -> f32 {
        SMALLEST + f32::from(volume) * (self.most - SMALLEST) / 100.0
    }

    /// The volume that a radius stands for.
    pub fn volume_at(&self, radius: f32) -> u8 {
        ((radius - SMALLEST) * 100.0 / (self.most - SMALLEST)).round().clamp(0.0, 100.0) as u8
    }
}

/// Radius of a ring at volume 0.
const SMALLEST: f32 = 38.0;

impl Scene {
    pub const ALL: [Scene; 5] = [Scene::Hill, Scene::Greenhouse, Scene::Crossing, Scene::Rooftop, Scene::Alley];

    pub fn title(self) -> &'static str {
        match self {
            Scene::Hill => either("초여름 담쟁이 언덕", "Ivy hill in early summer"),
            Scene::Greenhouse => either("비 오는 담쟁이 온실", "Ivy greenhouse in the rain"),
            Scene::Crossing => either("비 갠 뒤 건널목", "Crossing after the rain"),
            Scene::Rooftop => either("한낮의 옥상", "Rooftop at noon"),
            Scene::Alley => either("해 질 녘 북문 골목", "North gate alley toward dusk"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Scene::Hill => either("언덕", "Hill"),
            Scene::Greenhouse => either("온실", "Greenhouse"),
            Scene::Crossing => either("건널목", "Crossing"),
            Scene::Rooftop => either("옥상", "Rooftop"),
            Scene::Alley => either("골목", "Alley"),
        }
    }

    /// The panel over a dark picture is dark, whatever the theme is.
    pub fn is_dark(self) -> bool {
        matches!(self, Scene::Greenhouse | Scene::Crossing | Scene::Alley)
    }

    pub fn places(self) -> Vec<Place> {
        let place = |sound, icon, (korean, english), (x, y), volume, on, most| Place {
            sound,
            icon,
            x,
            y,
            most,
            korean,
            english,
            volume,
            on,
        };
        match self {
            Scene::Hill => vec![
                place(Sound::Birds, Icon::Bird, ("새", "Birds"), (706.0, 142.0), 36, true, 90.0),
                place(Sound::Waves, Icon::Waves, ("파도", "Waves"), (263.0, 528.0), 74, true, 108.0),
                place(Sound::Tram, Icon::Tram, ("전차", "Tram"), (1090.0, 510.0), 52, true, 108.0),
                place(Sound::Leaves, Icon::LeafLine, ("담쟁이 잎", "Ivy leaves"), (1396.0, 418.0), 40, false, 108.0),
            ],
            Scene::Greenhouse => vec![
                place(Sound::Glass, Icon::Glasshouse, ("유리 지붕", "Glass roof"), (800.0, 190.0), 64, true, 108.0),
                place(Sound::Leaves, Icon::LeafLine, ("젖은 잎", "Wet leaves"), (800.0, 490.0), 38, true, 108.0),
                place(Sound::City, Icon::City, ("먼 도시", "Distant city"), (300.0, 506.0), 30, false, 108.0),
                place(Sound::Rain, Icon::Rain, ("빗길", "Wet road"), (716.0, 742.0), 56, true, 108.0),
            ],
            Scene::Crossing => vec![
                place(Sound::Tram, Icon::Tram, ("철길", "Railway"), (1304.0, 510.0), 50, true, 108.0),
                place(Sound::Rain, Icon::Rain, ("빗길", "Wet road"), (905.0, 752.0), 34, true, 108.0),
                place(Sound::City, Icon::City, ("먼 도시", "Distant city"), (745.0, 560.0), 46, true, 108.0),
            ],
            Scene::Rooftop => vec![
                place(Sound::Leaves, Icon::Wind, ("구름 바람", "Wind"), (1230.0, 226.0), 66, true, 108.0),
                place(Sound::Birds, Icon::Bird, ("새", "Birds"), (802.0, 354.0), 32, true, 108.0),
                place(Sound::City, Icon::City, ("먼 도시", "Distant city"), (883.0, 742.0), 44, true, 108.0),
            ],
            Scene::Alley => vec![
                place(Sound::Birds, Icon::Bird, ("새", "Birds"), (740.0, 162.0), 36, true, 90.0),
                place(Sound::Leaves, Icon::LeafLine, ("담쟁이 잎", "Ivy leaves"), (210.0, 420.0), 48, true, 104.0),
                place(Sound::City, Icon::City, ("골목 소리", "Alley hum"), (910.0, 525.0), 44, true, 108.0),
            ],
        }
    }

    fn number(self) -> usize {
        Scene::ALL.iter().position(|scene| *scene == self).unwrap_or(0)
    }
}

/// How loud a sound is, from 0 to 100, in the order of [Scene::places].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub volume: u8,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scenery {
    pub scene: Scene,
    #[serde(skip)]
    pub playing: bool,
    /// The user paused it, so another landscape stays silent as well.
    pub quiet: bool,
    pub volume: u8,
    /// Fade out an hour after the start. The sounds repeat until someone asks for this. Older files hold an
    /// earlier usual value under the name "sleep", which nobody chose.
    #[serde(rename = "fade_after_an_hour")]
    pub sleep: bool,
    /// Minutes since midnight at which it falls silent, while it plays.
    #[serde(skip)]
    pub sleeps_at: Option<u16>,
    /// Quieter while music plays.
    pub duck: bool,
    /// By the order of [Scene::ALL].
    spots: Vec<Vec<Spot>>,
}

impl Default for Scenery {
    fn default() -> Scenery {
        let usual = |scene: Scene| scene.places().iter().map(|place| Spot { volume: place.volume, on: place.on }).collect();
        Scenery {
            scene: Scene::Hill,
            playing: false,
            quiet: false,
            volume: 70,
            sleep: false,
            sleeps_at: None,
            duck: true,
            spots: Scene::ALL.map(usual).to_vec(),
        }
    }
}

impl Scenery {
    /// What is heard now, named after the landscape.
    pub fn name(&self) -> String {
        words::sounds_of(self.scene.name())
    }

    pub fn spots(&self) -> &[Spot] {
        self.spots.get(self.scene.number()).map_or(&[], Vec::as_slice)
    }

    pub fn spot(&mut self, index: usize) -> Option<&mut Spot> {
        self.spots.get_mut(self.scene.number())?.get_mut(index)
    }

    /// What the player should play, with volumes from 0 to 1.
    pub fn sounds(&self) -> Vec<(Sound, f32)> {
        let places = self.scene.places().into_iter().zip(self.spots());
        places.filter(|(_, spot)| spot.on).map(|(place, spot)| (place.sound, f32::from(spot.volume) / 100.0)).collect()
    }

    /// A file by hand or from another version may lack something.
    pub fn mended(mut self) -> Scenery {
        let usual = Scenery::default();
        self.volume = self.volume.min(100);
        for (number, spots) in usual.spots.into_iter().enumerate() {
            match self.spots.get_mut(number) {
                Some(own) if own.len() == spots.len() => own.iter_mut().for_each(|spot| spot.volume = spot.volume.min(100)),
                Some(own) => *own = spots,
                None => self.spots.push(spots),
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_radius_and_a_volume_stand_for_each_other() {
        for place in Scene::ALL.into_iter().flat_map(Scene::places) {
            assert!((0..=100).all(|volume| place.volume_at(place.radius(volume)) == volume));
            assert_eq!((place.volume_at(0.0), place.volume_at(500.0)), (0, 100));
        }
    }

    #[test]
    fn a_broken_file_is_mended() {
        let broken = r#"{"scene":"crossing","volume":180,"spots":[[{"volume":10,"on":true}]]}"#;
        let scenery = serde_json::from_str::<Scenery>(broken).unwrap().mended();
        assert_eq!((scenery.scene, scenery.volume, scenery.spots().len()), (Scene::Crossing, 100, 3));
        assert_eq!(scenery.sounds()[0], (Sound::Tram, 0.5));
    }

    #[test]
    fn sounds_repeat_until_someone_asks_for_an_end() {
        let older = serde_json::from_str::<Scenery>(r#"{"scene":"rooftop","sleep":true}"#).unwrap();
        assert!(!older.sleep && !Scenery::default().sleep);
        let chosen = serde_json::to_string(&Scenery { sleep: true, ..Scenery::default() }).unwrap();
        assert!(serde_json::from_str::<Scenery>(&chosen).unwrap().sleep);
    }

    #[test]
    fn settings_from_before_the_alley_keep_their_volumes() {
        let mut own = Scenery { scene: Scene::Rooftop, volume: 35, sleep: false, duck: false, ..Scenery::default() };
        for (number, spot) in own.spots.iter_mut().flatten().enumerate() {
            *spot = Spot { volume: 5 + number as u8 * 3, on: number % 2 == 0 };
        }
        own.spots.truncate(4);
        let file = serde_json::to_string(&own).unwrap();
        let mut scenery = serde_json::from_str::<Scenery>(&file).unwrap().mended();
        assert_eq!((scenery.scene, scenery.volume, scenery.sleep, scenery.duck), (Scene::Rooftop, 35, false, false));
        assert_eq!(scenery.spots[..4], own.spots[..]);
        scenery.scene = Scene::Alley;
        let usual = [36, 48, 44].map(|volume| Spot { volume, on: true });
        assert_eq!((scenery.spots.len(), scenery.spots()), (Scene::ALL.len(), &usual[..]));
        assert_eq!(serde_json::to_string(&Scene::Alley).unwrap(), r#""alley""#);
    }
}
