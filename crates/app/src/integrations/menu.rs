use crate::app::{App, Command, Context, MenuEntry};
use crate::geometry::Point;
use crate::icons::Icon;
use crate::system::places::{Places, disk};
use std::path::Path;
use trellis_files::api::DriveKind;
use trellis_words::words;
use tsuta_ui::emblems::Tone;

#[derive(Debug, Default, PartialEq)]
struct Offers {
    admin: bool,
    code: bool,
    colours: bool,
}

fn offers(context: &Context, places: Option<&Places>, drive: impl Fn(&Path) -> Option<DriveKind>) -> Offers {
    let background = context.items.is_empty();
    let folder = context.items.first().map_or(context.folder.as_path(), |item| &item.path);
    let admin = (background || context.one_folder())
        && disk(folder)
        && matches!(drive(folder), Some(DriveKind::System | DriveKind::Fixed | DriveKind::Removable));
    let eligible = |path: &Path| {
        matches!(drive(path), Some(DriveKind::System | DriveKind::Fixed))
            && places.is_some_and(|places| places.protected.allows(path, &places.clouds))
    };
    let colours =
        if background { eligible(folder) } else { context.items.iter().all(|item| item.folder && eligible(&item.path)) };
    Offers { admin, code: places.is_some_and(|p| p.code.is_some()), colours }
}

impl App {
    pub(crate) fn add_programs(&self, entries: &mut Vec<MenuEntry>, context: &Context) {
        use Command::*;
        let offered = offers(context, self.integrations.places.as_ref(), |folder| {
            self.drive_of(folder).filter(|drive| drive.ready).map(|drive| drive.kind)
        });
        let terminal = entries.iter().position(|e| e.command == OpenTerminal);
        let mut position = terminal.map_or(1, |at| at + 1);
        if offered.admin && terminal.is_some() {
            entries.insert(position, self.entry(AdminTerminal, words().terminal_admin, Icon::Terminal, ""));
            position += 1;
        }
        if offered.code {
            entries.insert(position, self.entry(OpenCode, words().open_code, Icon::Code, ""));
        }
        if offered.colours {
            let near = entries.iter().position(|e| matches!(e.command, Tags | SpaceMap)).unwrap_or(position);
            entries.insert(near + 1, self.entry(FolderColour, words().folder_colour, Icon::FolderLine, ""));
        }
    }

    pub(crate) fn colour_menu(&mut self, at: Point, context: Context) {
        let mut entries: Vec<_> = Tone::ALL
            .into_iter()
            .zip(words().folder_tones)
            .map(|(tone, name)| self.entry(Command::Colour(Some(tone)), name, Icon::FolderLine, ""))
            .collect();
        entries.push(MenuEntry { line_before: true, ..self.entry(Command::Colour(None), words().original, Icon::Undo, "") });
        self.show_menu(at, entries, Some(context));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Chosen;

    #[test]
    fn selection_location_and_installed_programs_decide() {
        let places = Places { clouds: vec![r"C:\Sync".into()], code: Some("Code.exe".into()), ..Default::default() };
        let fixed = |_: &Path| Some(DriveKind::Fixed);
        let mut context = Context { pane: 0, folder: r"C:\".into(), parent: r"C:\".into(), items: vec![] };
        assert_eq!(offers(&context, None, fixed), Offers { admin: true, ..Default::default() });
        assert_eq!(offers(&context, Some(&places), fixed), Offers { admin: true, code: true, colours: false });
        let folder = |p: &str| Chosen { path: p.into(), folder: true, created: None };
        context.items.push(folder(r"C:\Here"));
        assert_eq!(offers(&context, Some(&places), fixed), Offers { admin: true, code: true, colours: true });
        for kind in [DriveKind::Network, DriveKind::Cloud, DriveKind::Linked] {
            assert_eq!(offers(&context, Some(&places), |_| Some(kind)), Offers { code: true, ..Default::default() });
        }
        context.items.push(folder(r"C:\There"));
        assert_eq!(offers(&context, Some(&places), fixed), Offers { admin: false, code: true, colours: true });
        context.items[1].folder = false;
        assert!(!offers(&context, Some(&places), fixed).colours);
        context.items[1] = folder(r"C:\sync\sub");
        assert!(!offers(&context, Some(&places), fixed).colours);
        context.items = vec![folder(r"\\wsl.localhost\Test\work")];
        assert_eq!(offers(&context, Some(&places), fixed), Offers { code: true, ..Default::default() });
    }
}
