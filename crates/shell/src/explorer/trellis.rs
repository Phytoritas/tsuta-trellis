use super::Place;
use crate::pump::lock;
use crate::workspace::link::{ToTrellis, TrellisLink};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

pub(crate) struct Trellis {
    program: PathBuf,
    link: Option<Arc<Mutex<TrellisLink>>>,
}

impl Trellis {
    pub fn new(program: PathBuf, link: Option<Arc<Mutex<TrellisLink>>>) -> Self {
        Self { program, link }
    }

    /// None is a direct press of Win+E, without an Explorer window to close.
    pub(crate) fn open(&self, place: Option<&Place>) -> bool {
        let direct = place.is_none();
        let place = place.unwrap_or(&Place::Home);
        if let Some(link) = &self.link {
            let link = lock(link);
            if link.is_connected() {
                link.foreground();
                link.say(request(place));
                if direct {
                    return true;
                }
                // A reply on this pipe follows the open request in order. Never hold the link while waiting.
                let answer = link.ask_windows();
                drop(link);
                return answer
                    .recv_timeout(Duration::from_millis(700))
                    .is_ok_and(|windows| {
                        windows.into_iter().any(|window| {
                            let Some(tab) = window.tabs.get(window.active) else {
                                return false;
                            };
                            match place {
                                Place::Folder { path, selected } if !selected.is_empty() => {
                                    tab.folder == *path && tab.selected == *selected
                                }
                                _ => true,
                            }
                        })
                    });
            }
        }
        let mut launch = Command::new(&self.program);
        match place {
            Place::Home => launch.arg("--new-tab"),
            Place::Folder { path, selected } if selected.is_empty() => launch.arg(path),
            Place::Folder { selected, .. } => launch.arg("--select").args(selected),
        };
        let Ok(child) = launch.spawn() else {
            return false;
        };
        let _ = unsafe { AllowSetForegroundWindow(child.id()) };
        true
    }
}

fn request(place: &Place) -> ToTrellis {
    match place {
        Place::Home => ToTrellis::Show { paths: Vec::new() },
        Place::Folder { path, selected } if selected.is_empty() => ToTrellis::Show {
            paths: vec![path.clone()],
        },
        Place::Folder { selected, .. } => ToTrellis::Select {
            paths: selected.clone(),
        },
    }
}

#[test]
fn a_selected_directory_is_shown_in_its_parent() {
    let mut place = Place::Folder {
        path: r"C:\Test".into(),
        selected: vec![],
    };
    assert_eq!(
        request(&place),
        ToTrellis::Show {
            paths: vec![r"C:\Test".into()]
        }
    );
    let Place::Folder { selected, .. } = &mut place else {
        panic!()
    };
    selected.push(r"C:\Test\Photos".into());
    assert_eq!(
        request(&place),
        ToTrellis::Select {
            paths: vec![r"C:\Test\Photos".into()]
        }
    );
}
