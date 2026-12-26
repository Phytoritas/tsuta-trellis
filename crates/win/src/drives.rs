//! The menu of the sign for drives. Windows is asked anew each time it opens.

use crate::menu::{Item, Menu};
use crate::state::Command;
use crate::words::{either, is_korean};
use tsuta_shell::system::drives::{Busy, Device};
use tsuta_ui::icons::Icon;

#[derive(Clone, Debug)]
pub enum Wish {
    Eject { id: String, name: String },
    Settings,
}

/// The part that is there at once. What is plugged in follows above it.
pub(crate) fn menu() -> Menu {
    let settings = Item::new(either("장치 설정", "Device settings"), Some(Icon::Gear), Command::Drives(Wish::Settings));
    Menu { items: vec![settings] }
}

pub(crate) fn asks(menu: &Menu) -> bool {
    menu.items.iter().any(|item| matches!(item.command, Some(Command::Drives(Wish::Settings))))
}

pub(crate) fn entries(devices: Vec<Device>) -> Vec<Item> {
    let mut items = Vec::new();
    if devices.is_empty() {
        items.push(Item::note(either("지금 꺼낼 장치가 없어요", "Nothing to eject right now")));
    }
    for device in devices {
        let name = match device.name.as_str() {
            "" => either("이동식 장치", "Removable device"),
            name => name,
        };
        let title = Item::note(name);
        items.push(if items.is_empty() { title } else { title.apart() });
        for drive in &device.drives {
            let place = match drive.label.as_str() {
                "" => format!("{}:", drive.letter),
                label => format!("{label} ({}:)", drive.letter),
            };
            let words = if is_korean() { format!("{place} 열기") } else { format!("Open {place}") };
            items.push(Item::new(words, Some(Icon::Folder), Command::OpenFile(format!(r"{}:\", drive.letter).into())));
        }
        let eject = Wish::Eject { name: name.to_owned(), id: device.id };
        items.push(Item::new(either("꺼내기", "Eject"), Some(Icon::Eject), Command::Drives(eject)));
    }
    items
}

pub(crate) fn answer(name: &str, result: Result<(), Busy>) -> String {
    let words = match &result {
        Ok(()) => either("이제 뽑아도 돼요", "Safe to unplug"),
        Err(Busy { program: Some(_) }) => either("아직 쓰는 프로그램이 있어요", "A program still uses it"),
        Err(Busy { program: None }) => either("아직 쓰는 중이라 꺼내지 못했어요", "Still in use, so it stays"),
    };
    let what = result.as_ref().err().and_then(|busy| busy.program.as_deref()).unwrap_or(name);
    format!("{words}  ·  {what}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words;
    use trellis_words::Language;
    use tsuta_shell::system::drives::Drive;

    #[test]
    fn every_device_opens_its_drives_and_ejects_as_a_whole() {
        let _turn = words::speak(Language::Korean);
        let device = |id: &str, name: &str, letters: &str| Device {
            id: id.into(),
            name: name.into(),
            drives: letters.chars().map(|letter| Drive { letter, label: String::new() }).collect(),
        };
        let items = entries(vec![device("a", "Ultra", "EF"), device("b", "", "")]);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["Ultra", "E: 열기", "F: 열기", "꺼내기", "이동식 장치", "꺼내기"]);
        assert!(matches!(&items[2].command, Some(Command::OpenFile(path)) if path.as_os_str() == r"F:\"));
        assert!(matches!(&items[5].command, Some(Command::Drives(Wish::Eject { id, .. })) if id == "b"));
        assert!(items[4].apart && items[4].command.is_none());
        assert!(entries(Vec::new()).iter().all(|item| item.command.is_none()));
        assert!(asks(&menu()) && !asks(&Menu { items }));
    }
}
