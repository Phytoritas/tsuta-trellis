//! Only new, single-tab Explorer windows of the desktop shell are candidates.
mod look;
mod trellis;
pub(super) use trellis::Trellis;

use crate::WindowId;
use crate::pump::{WM_SEEN, Watch, lock};
use crate::windows::{process_of, top_windows};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

const CHECK: usize = 1;
const LIMIT: Duration = Duration::from_secs(2);
const AFTER: [u64; 6] = [25, 50, 100, 200, 400, 700];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    Home,
    Folder {
        path: PathBuf,
        selected: Vec<PathBuf>,
    },
}

static EXPECTED: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(Vec::new());

/// The user asked for Explorer explicitly, or Trellis could not be started.
pub fn leave_in_explorer(folder: &Path) {
    let mut expected = lock(&EXPECTED);
    let now = Instant::now();
    expected.retain(|(_, until)| *until > now);
    expected.push((folder.to_owned(), now + LIMIT));
}

fn expected(place: &Place) -> bool {
    let Place::Folder { path, .. } = place else {
        return false;
    };
    let mut expected = lock(&EXPECTED);
    let now = Instant::now();
    expected.retain(|(_, until)| *until > now);
    if let Some(index) = expected
        .iter()
        .position(|(known, _)| known.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    {
        expected.remove(index);
        return true;
    }
    false
}

#[derive(Debug, PartialEq)]
enum Decision {
    Wait,
    Leave,
    Open(Place),
}

struct New {
    began: Instant,
    due: Instant,
    attempt: usize,
    first: Option<Place>,
}

impl New {
    fn at(now: Instant) -> Self {
        Self {
            began: now,
            due: now + Duration::from_millis(AFTER[0]),
            attempt: 0,
            first: None,
        }
    }

    fn read(&mut self, now: Instant, seen: Option<Place>) -> Decision {
        if now >= self.began + LIMIT {
            return Decision::Leave;
        }
        let Some(place) = seen else {
            if self.first.is_some() || self.attempt + 1 >= AFTER.len() {
                return Decision::Leave;
            }
            self.attempt += 1;
            self.due = now + Duration::from_millis(AFTER[self.attempt]);
            return Decision::Wait;
        };
        if let Some(first) = &self.first {
            return match (first, &place) {
                (Place::Home, Place::Home) => Decision::Open(place),
                (Place::Folder { path: a, .. }, Place::Folder { path: b, .. }) if a == b => {
                    Decision::Open(place)
                }
                _ => Decision::Leave,
            };
        }
        // Show in folder sets the selection just after navigation. Home may still be a temporary view.
        self.due = now + Duration::from_millis(if place == Place::Home { 200 } else { 55 });
        self.first = Some(place);
        Decision::Wait
    }
}

pub(super) struct Explorer {
    window: HWND,
    process: u32,
    known: HashSet<WindowId>,
    pending: HashMap<WindowId, New>,
    native: Vec<Instant>,
    _watch: Watch,
}

fn cabinet(window: HWND, process: u32) -> bool {
    let mut name = [0u16; 32];
    unsafe {
        process_of(window) == process
            && GetAncestor(window, GA_ROOT) == window
            && GetWindow(window, GW_OWNER).is_err()
            && GetClassNameW(window, &mut name) == 13
            && name[..13]
                .iter()
                .copied()
                .eq("CabinetWClass".encode_utf16())
    }
}

impl Explorer {
    pub fn new(window: HWND) -> Option<Self> {
        let process = process_of(unsafe { GetShellWindow() });
        if process == 0 {
            return None;
        }
        let ranges = [
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW),
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
        ];
        let watch = Watch::new(window, process, &ranges);
        if !watch.is_complete(ranges.len()) {
            return None;
        }
        let known = top_windows()
            .into_iter()
            .filter(|&w| cabinet(w, process))
            .map(WindowId::from)
            .collect();
        Some(Self {
            window,
            process,
            known,
            pending: HashMap::new(),
            native: Vec::new(),
            _watch: watch,
        })
    }

    /// Win+E was left to Windows even though other new folders go to Trellis.
    pub fn leave_next(&mut self) {
        let now = Instant::now();
        self.native.retain(|until| *until > now);
        self.native.push(now + LIMIT);
    }

    pub fn message(&mut self, message: u32, w: WPARAM, l: LPARAM, trellis: &Trellis) {
        let now = Instant::now();
        if message == WM_SEEN {
            let id = WindowId(l.0);
            match w.0 as u32 {
                EVENT_OBJECT_DESTROY => {
                    self.known.remove(&id);
                    if self.pending.remove(&id).is_none() {
                        return;
                    }
                }
                EVENT_OBJECT_CREATE
                    if cabinet(id.handle(), self.process) && self.known.insert(id) =>
                {
                    self.native.retain(|until| *until > now);
                    if self.native.is_empty() {
                        self.pending.insert(id, New::at(now));
                    } else {
                        self.native.remove(0);
                    }
                }
                EVENT_OBJECT_SHOW | EVENT_OBJECT_NAMECHANGE => {
                    let Some(new) = self.pending.get_mut(&id) else {
                        return;
                    };
                    if new.first.is_none() {
                        new.due = new.due.min(now + Duration::from_millis(AFTER[0]));
                    }
                }
                _ => return,
            }
        } else if w.0 == CHECK {
            let due: Vec<_> = self
                .pending
                .iter()
                .filter(|(_, new)| new.due <= now)
                .map(|(&id, _)| id)
                .collect();
            for id in due {
                self.check(id, trellis);
            }
        }
        let _ = unsafe { KillTimer(Some(self.window), CHECK) };
        if let Some(next) = self.pending.values().map(|new| new.due).min() {
            let ms = next
                .saturating_duration_since(Instant::now())
                .as_millis()
                .max(1);
            unsafe { SetTimer(Some(self.window), CHECK, ms as u32, None) };
        }
    }

    fn check(&mut self, id: WindowId, trellis: &Trellis) {
        let Some(mut new) = self.pending.remove(&id) else {
            return;
        };
        let window = id.handle();
        if !cabinet(window, self.process) || new.began.elapsed() >= LIMIT {
            return;
        }
        let seen = match look::place(window) {
            Ok(None) => return,
            Ok(Some(place)) => Some(place),
            Err(_) => None,
        };
        match new.read(Instant::now(), seen) {
            Decision::Wait => {
                self.pending.insert(id, new);
            }
            Decision::Leave => {}
            Decision::Open(place) => {
                if !expected(&place)
                    && trellis.open(Some(&place))
                    && new.began.elapsed() < LIMIT
                    && cabinet(window, self.process)
                    && look::place(window).ok().flatten().as_ref() == Some(&place)
                    && new.began.elapsed() < LIMIT
                {
                    let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
        }
    }
}

impl Drop for Explorer {
    fn drop(&mut self) {
        let _ = unsafe { KillTimer(Some(self.window), CHECK) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_request_for_explorer_belongs_to_one_folder_and_one_window() {
        let place = |path: &str| Place::Folder {
            path: path.into(),
            selected: vec![],
        };
        leave_in_explorer(Path::new(r"C:\Test\open"));
        assert!(!expected(&place(r"C:\Test\different")));
        assert!(expected(&place(r"C:\Test\Open")));
        assert!(!expected(&place(r"C:\Test\open")));
    }

    #[test]
    fn two_new_windows_may_finish_in_either_order() {
        let now = Instant::now();
        let mut a = New::at(now);
        let mut b = New::at(now);
        let folder = |selected| Place::Folder {
            path: r"C:\Test".into(),
            selected,
        };
        assert_eq!(a.read(a.due, None), Decision::Wait);
        assert_eq!(b.read(b.due, Some(folder(vec![]))), Decision::Wait);
        assert_eq!(a.read(a.due, Some(Place::Home)), Decision::Wait);
        let with_file = folder(vec![r"C:\Test\a.txt".into()]);
        assert_eq!(
            b.read(b.due, Some(with_file.clone())),
            Decision::Open(with_file)
        );
        assert_eq!(
            a.read(a.due, Some(Place::Home)),
            Decision::Open(Place::Home)
        );
    }

    #[test]
    fn navigation_and_late_answers_stay() {
        let now = Instant::now();
        let mut new = New::at(now);
        assert_eq!(new.read(new.due, Some(Place::Home)), Decision::Wait);
        let moved = Place::Folder {
            path: r"C:\Test".into(),
            selected: vec![],
        };
        assert_eq!(new.read(new.due, Some(moved)), Decision::Leave);
        assert_eq!(new.read(now + LIMIT, Some(Place::Home)), Decision::Leave);
        let mut new = New::at(now);
        for _ in 1..AFTER.len() {
            assert_eq!(new.read(new.due, None), Decision::Wait);
        }
        assert_eq!(new.read(new.due, None), Decision::Leave);
    }
}
