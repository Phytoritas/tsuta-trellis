//! The table of all panels. A new screen gets a line in [Screen], one in [Screen::panel] and a file here.

pub mod find;
pub mod resume;
pub mod sheet;
pub mod sound;
pub mod tidy;

use crate::panel::Panel;
use crate::{menu, notice, preview, volume};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    /// 가득 펼침.
    Sheet,
    /// 풍경 소리.
    Sound,
    /// 한 줄 찾기.
    Find,
    /// 창 정리.
    Tidy,
    /// The frames in which windows would land, over the whole screen.
    Landing,
    /// 두고 간 책상 and 오늘의 덩굴.
    Resume,
    /// Small panels that belong to the bar.
    Preview,
    Menu,
    Volume,
    /// A short message at the lower edge.
    Notice,
}

impl Screen {
    pub const ALL: [Screen; 10] = [
        Screen::Sheet,
        Screen::Sound,
        Screen::Find,
        Screen::Tidy,
        Screen::Landing,
        Screen::Resume,
        Screen::Preview,
        Screen::Menu,
        Screen::Volume,
        Screen::Notice,
    ];

    pub fn panel(self) -> Box<dyn Panel> {
        match self {
            Screen::Sheet => Box::new(sheet::Sheet::default()),
            Screen::Sound => Box::new(sound::Sound::default()),
            Screen::Find => Box::new(find::Find::default()),
            Screen::Tidy => Box::new(tidy::Tidy::default()),
            Screen::Landing => Box::new(tidy::Landing::default()),
            Screen::Resume => Box::new(resume::Resume::default()),
            Screen::Preview => Box::new(preview::Preview::default()),
            Screen::Menu => Box::new(menu::Popup::default()),
            Screen::Volume => Box::new(volume::Display::default()),
            Screen::Notice => Box::new(notice::Notice::default()),
        }
    }

    /// The name for switches and examples.
    pub fn name(self) -> &'static str {
        match self {
            Screen::Sheet => "sheet",
            Screen::Sound => "sound",
            Screen::Find => "find",
            Screen::Tidy => "tidy",
            Screen::Landing => "landing",
            Screen::Resume => "resume",
            Screen::Preview => "preview",
            Screen::Menu => "menu",
            Screen::Volume => "volume",
            Screen::Notice => "notice",
        }
    }

    pub fn from_name(name: &str) -> Option<Screen> {
        Screen::ALL.into_iter().find(|screen| screen.name() == name)
    }
}
