//! Things that can be done by writing them into the one line, like 어두운 테마로.

use crate::screens::Screen;
use crate::settings::ThemeChoice;
use crate::state::{Command, Part};
use crate::words::either;
use tsuta_index::{CommandId, Commands};
use tsuta_shell::system::media::MediaWish;
use tsuta_shell::tidy::Layout;
use tsuta_ui::icons::Icon;

pub struct Deed {
    korean: &'static str,
    english: &'static str,
    pub icon: Icon,
    pub command: Command,
}

impl Deed {
    /// 어두운 테마로 바꾸기.
    pub fn name(&self) -> &'static str {
        either(self.korean, self.english)
    }
}

/// All of them. The place in the list is their number for the index.
pub fn all() -> Vec<Deed> {
    let deed = |korean, english, icon, command| Deed { korean, english, icon, command };
    let open = |screen, part| Command::Open(screen, part);
    vec![
        deed("밝은 테마로 바꾸기", "Light theme", Icon::Sunny, Command::Theme(ThemeChoice::Light)),
        deed("어두운 테마로 바꾸기", "Dark theme", Icon::Moon, Command::Theme(ThemeChoice::Dark)),
        deed("Windows 테마 따르기", "Follow the theme of Windows", Icon::Sunny, Command::Theme(ThemeChoice::Follow)),
        deed("가득 펼침 열기", "Open the full sheet", Icon::Down, open(Screen::Sheet, Part::Usual)),
        deed("날씨 보기", "Show the weather", Icon::Sunny, open(Screen::Sheet, Part::Weather)),
        deed("클립보드 열기", "Open the clipboard", Icon::Clipboard, open(Screen::Sheet, Part::Clips)),
        deed("메모 열기", "Open the notes", Icon::Edit, open(Screen::Sheet, Part::Notes)),
        deed("달력 열기", "Open the calendar", Icon::Calendar, open(Screen::Sheet, Part::Calendar)),
        deed("풍경 소리 열기", "Open scenery sounds", Icon::Waves, open(Screen::Sound, Part::Usual)),
        deed("풍경 소리 재생", "Play scenery sounds", Icon::Play, Command::PlayScenery(true)),
        deed("풍경 소리 멈추기", "Pause scenery sounds", Icon::Pause, Command::PlayScenery(false)),
        deed("작업 이어하기", "Pick up work", Icon::Flow, open(Screen::Resume, Part::Desks)),
        deed("오늘 하루 보기", "Show the day", Icon::Flow, open(Screen::Resume, Part::Day)),
        deed("창 정리 열기", "Tidy windows", Icon::Desktops, open(Screen::Tidy, Part::Usual)),
        deed("창 반반 나누기", "Windows in halves", Icon::Split, Command::Arrange(Layout::Halves)),
        deed("창 넓게 펼치기", "One wide window", Icon::Split, Command::Arrange(Layout::Wide)),
        deed("창 세 칸 배치", "Windows in three columns", Icon::Columns, Command::Arrange(Layout::Columns)),
        deed("창 가운데로 모으기", "Gather windows in the middle", Icon::Desktops, Command::Arrange(Layout::Middle)),
        deed("창 배치 되돌리기", "Take the window layout back", Icon::Undo, Command::UndoArrange),
        deed("화면 공유 모드 켜기", "Turn screen sharing mode on", Icon::Computer, Command::Share(true)),
        deed("화면 공유 모드 끄기", "Turn screen sharing mode off", Icon::Computer, Command::Share(false)),
        deed("노래 재생하거나 멈추기", "Play or pause the music", Icon::Play, Command::Media(MediaWish::PlayPause)),
        deed("다음 노래", "Next song", Icon::Next, Command::Media(MediaWish::Next)),
        deed("소리 끄기", "Mute the sound", Icon::SpeakerOff, Command::Mute(true)),
        deed("소리 켜기", "Unmute the sound", Icon::Speaker, Command::Mute(false)),
        deed("화면 캡처", "Capture the screen", Icon::Capture, Command::Capture),
        deed("알림 센터 열기", "Open notifications", Icon::Bell, Command::Alerts),
        deed("네트워크 설정 열기", "Open the network settings", Icon::Wifi, Command::NetworkSettings),
        deed("소리 설정 열기", "Open the sound settings", Icon::Speaker, Command::SoundSettings),
        deed("Tsuta Win 끝내기", "Quit Tsuta Win", Icon::Power, Command::Quit),
        deed("실행 중인 프로그램", "Running programs", Icon::Monitor, open(Screen::Load, Part::Processor)),
        deed("시작 프로그램", "Startup programs", Icon::Windows, open(Screen::Load, Part::Startup)),
    ]
}

/// The deed with a number the index gave back.
pub fn deed(id: CommandId) -> Option<Deed> {
    all().into_iter().nth(id as usize)
}

/// For the reader of the one line, which knows them in both languages.
pub fn commands() -> Commands {
    let mut commands = Commands::default();
    for (id, deed) in all().iter().enumerate() {
        commands.add(id as CommandId, &[deed.korean, deed.english]);
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_index::{Date, Moment, Reader, Reading};

    #[test]
    fn the_line_of_the_picture_changes_the_theme() {
        let now = Moment { date: Date { year: 2026, month: 12, day: 24 }, minute: 1104 };
        let commands = commands();
        let reader = Reader { now, folder: &|_| None, commands: &commands };
        for (text, wanted) in [("밝은 테마로", ThemeChoice::Light), ("dark theme", ThemeChoice::Dark)] {
            let line = reader.read(text);
            assert_eq!(line.reading, Reading::Command, "{text}");
            let found = deed(line.commands[0].id).unwrap();
            assert!(matches!(found.command, Command::Theme(theme) if theme == wanted), "{text}");
        }
    }
}
