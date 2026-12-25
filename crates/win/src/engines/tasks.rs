//! Slow drawer operations are serialized on the errands thread. Action progress arrives independently.
use super::*;
use crate::drawer::{self, Drawer, Thing};
use crate::moments::{Id, Moment, action_error};
use std::sync::Weak;
use trellis_actions::{
    Actions,
    api::{ActionEvent, ActionId, ActionKind, ActionState, ActionStatus, Answer, Choice, Deed, Request},
};
use tsuta_shell::workspace::link::{FromTrellis, ToTrellis, TrellisChange, Work, WorkState};
use tsuta_ui::store::Store;
use windows::Win32::Foundation::{CloseHandle, E_ABORT, ERROR_CANCELLED, HANDLE};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
use windows::Win32::{System::Com::*, UI::Shell::*};

#[derive(Default)]
pub(super) struct Tasks {
    question: Option<Question>,
    drawer: Arc<Mutex<Option<(Store, Drawer)>>>,
    actions: Option<Actions>,
    pending: HashMap<ActionId, PathBuf>,
    /// Collecting and packing, after which the drawer looks again at what is still there.
    gathering: Vec<ActionId>,
    /// Deeds of Trellis that the user wanted to take back.
    undoing: Vec<u64>,
}

pub(super) enum Update {
    Items(Vec<Thing>, bool),
    Error(&'static str),
    Ready { key: Option<Weak<String>>, request: Option<Request>, notice: Option<&'static str> },
    Status(Box<ActionStatus>),
    Read(Option<String>),
}

impl Tasks {
    fn answered(&mut self, key: &Weak<String>) -> bool {
        self.question.take_if(|q| Weak::ptr_eq(&Arc::downgrade(&q.key), key)).is_some()
    }

    pub(super) fn release_pictures(&self) {
        if let Ok(mut slot) = self.drawer.try_lock()
            && let Some((_, drawer)) = slot.as_mut()
        {
            for item in &mut drawer.things {
                item.pictures.clear();
            }
        }
    }
}

const FILE: &str = "drawer.json";

/// Only the UI thread owns this mutex. Replacing the question releases it, and even a crash
/// wakes Trellis. The worker keeps only a weak reference so a late answer cannot start work.
struct Question {
    key: Arc<String>,
    mutex: HANDLE,
}

impl Question {
    fn ask() -> windows::core::Result<Self> {
        let key = Arc::new(format!("Local\\TsutaWin-folder-{:?}", windows::core::GUID::new()?));
        let mutex = unsafe { CreateMutexW(None, true, &HSTRING::from(key.as_str()))? };
        Ok(Self { key, mutex })
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.mutex);
            let _ = CloseHandle(self.mutex);
        }
    }
}

// Only the fallback runs a modal Windows dialog. Close it from its own apartment.
thread_local! {
    static PICKER: std::cell::RefCell<Option<(Weak<String>, IFileOpenDialog)>> = const { std::cell::RefCell::new(None) };
}

extern "system" fn check_picker(_: HWND, _: u32, _: usize, _: u32) {
    let old = PICKER.with_borrow_mut(|picker| picker.take_if(|(key, _)| key.strong_count() == 0));
    if let Some((_, dialog)) = old {
        let _ = unsafe { dialog.Close(E_ABORT) };
    }
}

fn picker(title: &str, button: &str, key: &Weak<String>) -> windows::core::Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        dialog.SetOkButtonLabel(&HSTRING::from(button))?;
        let timer = SetTimer(None, 0, 250, Some(check_picker));
        if timer == 0 {
            return Err(windows::core::Error::from_thread());
        }
        PICKER.set(Some((key.clone(), dialog.clone())));
        let shown = dialog.Show(None);
        let _ = KillTimer(None, timer);
        PICKER.take();
        shown?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let result = name.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        Ok(result?)
    }
}

/// The button says what happens next, since nobody asks again.
fn choose_folder(title: &str, button: &str, key: &Weak<String>) -> windows::core::Result<Option<PathBuf>> {
    let Some(name) = key.upgrade().map(|name| name.as_str().to_owned()) else { return Ok(None) };
    if let Some(path) = tsuta_shell::windows::trellis_path()
        && let Ok(result) = std::process::Command::new(path)
            .env("TSUTA_FOLDER_QUESTION", name)
            .args(["--choose-folder", "--title", title, "--button", button])
            .output()
    {
        // Exit 1 means the user cancelled. Only an unavailable or failed picker needs the fallback.
        if result.status.code() == Some(1) {
            return Ok(None);
        }
        if result.status.success()
            && let Ok(text) = String::from_utf8(result.stdout)
            && std::path::Path::new(&text).is_absolute()
        {
            return Ok(Some(text.into()));
        }
    }
    if key.strong_count() == 0 {
        return Ok(None);
    }
    picker_answer(picker(title, button, key))
}

fn picker_answer(result: windows::core::Result<PathBuf>) -> windows::core::Result<Option<PathBuf>> {
    match result {
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() || error.code() == E_ABORT => Ok(None),
        other => other.map(Some),
    }
}

impl Engines {
    pub(super) fn drawer_change(&self, command: Command) {
        let (home, slot, post) = (self.home.clone(), self.tasks.drawer.clone(), self.post.clone());
        self.run(move || {
            let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
            let (store, drawer) = slot.get_or_insert_with(|| {
                let mut store = Store::open(Some(home.clone()), |_| {});
                let drawer = store.read(FILE).unwrap_or_default();
                if !store.troubles.is_empty() {
                    post.put(News::NotSaved)
                }
                (store, drawer)
            });
            let show = matches!(command, Command::AddContent(..) | Command::AddToDrawer(_));
            let read = matches!(command, Command::RefreshDrawer);
            match drawer.change(&home, command) {
                Ok(removed) => {
                    if !read {
                        store.write(FILE, drawer.clone());
                        if store.flush(Duration::from_secs(3)) {
                            for item in removed {
                                if !drawer.things.iter().any(|other| other.paths.iter().any(|p| item.paths.contains(p))) {
                                    item.discard(&home)
                                }
                            }
                        } else {
                            post.put(News::NotSaved)
                        }
                    }
                    post.put(News::Task(Update::Items(drawer.things.clone(), show)));
                }
                Err(e) => post.put(News::Task(Update::Error(match e.kind() {
                    std::io::ErrorKind::NotFound => words::missing_item(),
                    std::io::ErrorKind::StorageFull => words::no_space(),
                    _ => words::gather_failed(),
                }))),
            }
        });
    }

    pub(super) fn prepare_action(&mut self, command: Command, state: &State) {
        let needs_folder =
            matches!(command, Command::MoveDownload { into: None, .. } | Command::Collect(None) | Command::Pack(None));
        let key = if needs_folder {
            let Ok(question) = Question::ask() else {
                return self.post.put(News::Task(Update::Error(words::move_failed())));
            };
            Some(Arc::downgrade(&self.tasks.question.insert(question).key))
        } else {
            None
        };
        let items = state.drawer.clone();
        let date = state.now.date;
        let prompt = key.clone();
        let run = move |notice: &mut Option<&'static str>| {
            let mut choose = |title, button| match choose_folder(title, button, prompt.as_ref()?) {
                Ok(answer) => answer,
                Err(_) => {
                    *notice = Some(words::move_failed());
                    None
                }
            };
            let request = match command {
                Command::MoveDownload { path, into } => {
                    let into = into.or_else(|| choose(words::move_where(), words::move_here()))?;
                    if !path.is_file() || !into.is_dir() {
                        *notice = Some(words::missing_item());
                        return None;
                    }
                    Request::Move { sources: vec![path], into }
                }
                Command::Collect(ref to) | Command::Pack(ref to) => {
                    let ask = || match command {
                        Command::Pack(_) => choose(words::pack_where(), words::pack_here()),
                        _ => choose(words::collect_where(), words::collect_here()),
                    };
                    let into = to.clone().or_else(ask)?;
                    let Ok((sources, skipped)) = drawer::available(&items) else {
                        *notice = Some(words::missing_item());
                        return None;
                    };
                    if skipped {
                        *notice = Some(words::skipped_items());
                    }
                    if matches!(command, Command::Pack(_)) {
                        let name = words::either("모음", "Collection");
                        let archive = into.join(format!("{name} {:02}-{:02}.zip", date.month, date.day));
                        Request::Pack { sources, archive }
                    } else {
                        Request::Copy { sources, into }
                    }
                }
                _ => return None,
            };
            Some(request)
        };
        let post = self.post.clone();
        if std::thread::Builder::new()
            .name("choose folder".into())
            .spawn(move || {
                let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                let mut notice = None;
                let request = run(&mut notice);
                post.put(News::Task(Update::Ready { key, request, notice }));
                if entered {
                    unsafe { CoUninitialize() }
                }
            })
            .is_err()
        {
            if needs_folder {
                self.tasks.question = None;
            }
            self.post.put(News::Task(Update::Error(words::move_failed())))
        }
    }

    fn actions(&mut self) -> &Actions {
        let post = self.post.clone();
        self.tasks.actions.get_or_insert_with(|| {
            let updates = Mutex::new(HashMap::<ActionId, Instant>::new());
            Actions::start(
                move |event| {
                    if let ActionEvent::Status(status) = event {
                        let mut recent = updates.lock().unwrap_or_else(PoisonError::into_inner);
                        if matches!(status.state, ActionState::Running | ActionState::Preparing) {
                            if recent.get(&status.id).is_some_and(|time| time.elapsed() < Duration::from_millis(200)) {
                                return;
                            }
                            recent.insert(status.id, Instant::now());
                        } else {
                            recent.remove(&status.id);
                        }
                        post.put(News::Task(Update::Status(Box::new(status))));
                    }
                },
                |_| {},
                None,
            )
        })
    }

    pub(super) fn task(&mut self, update: Update, state: &mut State, reply: &mut Reply) {
        match update {
            Update::Items(items, show) => {
                state.drawer = items;
                reply.change(What::Drawer);
                if show && !state.is_open(Screen::Drawer) {
                    reply.commands.push(Command::Open(Screen::Drawer, Part::Usual))
                }
            }
            Update::Error(message) => reply.say(message),
            Update::Ready { key, request, notice } => {
                if let Some(key) = key
                    && !self.tasks.answered(&key)
                {
                    return;
                }
                if let Some(message) = notice {
                    reply.say(message);
                }
                let Some(request) = request else { return };
                let download = match &request {
                    Request::Move { sources, .. } => sources.first().cloned(),
                    _ => None,
                };
                if let Some(path) = &download
                    && self.tasks.pending.values().any(|p| p == path)
                {
                    return;
                }
                let gathers = matches!(request, Request::Copy { .. } | Request::Pack { .. });
                let id = self.actions().run(request);
                if gathers {
                    self.tasks.gathering.push(id);
                }
                if let Some(path) = download {
                    self.tasks.pending.insert(id, path);
                }
            }
            Update::Status(status) => self.status(*status, state, reply),
            Update::Read(text) => match text {
                Some(text) => {
                    state.moments.show(Moment::Reading(text));
                    reply.change(What::Moments);
                    reply.commands.push(Command::Open(Screen::Moments, Part::Usual));
                }
                None => reply.say(words::read_failed()),
            },
        }
    }

    fn status(&mut self, s: ActionStatus, state: &mut State, reply: &mut Reply) {
        let id = s.id;
        if matches!(s.state, ActionState::Asking(_)) {
            self.actions().answer(id, Answer { choice: Choice::KeepBoth, for_all: true });
            return;
        }
        let end = matches!(s.state, ActionState::Finished | ActionState::Cancelled);
        let title = match s.kind {
            ActionKind::Move => words::moving(),
            ActionKind::Undo => words::undoing(),
            _ if self.actions().deed(id) == Some(Deed::Pack) => words::packing(),
            _ => words::copying(),
        };
        let phase = if end {
            WorkState::Finished
        } else if s.state == ActionState::Paused {
            WorkState::Held
        } else {
            WorkState::Running
        };
        let text = s
            .current
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (done, total) = if s.bytes_total == 0 { (s.items_done, s.items_total) } else { (s.bytes_done, s.bytes_total) };
        state.moments.update(
            Id::Win(id.0),
            Work {
                id: id.0,
                title: title.into(),
                text,
                done,
                total,
                bytes_per_second: s.bytes_per_second,
                state: phase,
                window: 0,
            },
        );
        if end {
            let moved = self.tasks.pending.remove(&id);
            if let Some(error) = s.failures.first() {
                reply.say(action_error(error.reason))
            } else if !s.stayed.is_empty() || s.state == ActionState::Cancelled {
                reply.say(words::move_failed())
            } else if let Some(path) = moved
                && let Some(result) = s.results.first()
            {
                if state.moments.moved(&path, result) {
                    reply.say(words::both_kept());
                }
                self.kept.keep_folders(&state.moments.folders);
            }
            if let Some(at) = self.tasks.gathering.iter().position(|known| *known == id) {
                self.tasks.gathering.remove(at);
                if state.is_open(Screen::Drawer) {
                    self.drawer_change(Command::RefreshDrawer);
                }
            }
            state.moments.history(self.actions().history());
            if s.undoes.is_none() && state.moments.deeds.iter().any(|(key, _)| *key == Id::Win(id.0)) {
                state.moments.enqueue(Moment::Deeds)
            }
        }
        reply.change(What::Moments);
    }

    pub(super) fn control(&mut self, command: Command, reply: &mut Reply) {
        match command {
            Command::HoldWork(Id::Win(id), true) => self.actions().pause(ActionId(id)),
            Command::HoldWork(Id::Win(id), false) => self.actions().resume(ActionId(id)),
            Command::UndoDeed(Id::Win(id)) => {
                if self.actions().undo_record(ActionId(id)).is_err() {
                    reply.say(words::undo_failed())
                }
            }
            _ => {
                let undone = if let Command::UndoDeed(Id::Trellis(deed)) = command { Some(deed) } else { None };
                let message = match command {
                    Command::HoldWork(Id::Trellis(work), on) => ToTrellis::Hold { work, on },
                    Command::UndoDeed(Id::Trellis(deed)) => ToTrellis::Undo { deed },
                    _ => return,
                };
                if self.shell.trellis(|link| {
                    if !link.is_connected() {
                        return false;
                    }
                    link.say(message);
                    true
                }) != Some(true)
                {
                    reply.say(words::move_failed())
                } else {
                    self.tasks.undoing.extend(undone);
                }
            }
        }
    }

    // The taskbar's active window may still be one mailbox batch behind. Check the foreground
    // at completion, including additional Trellis windows but not the folder chooser.
    fn trellis_in_front(&self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};
        if self.shell.windows().is_none() {
            return false;
        }
        let mut name = [0; 32];
        let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut name) }.max(0) as usize;
        ["TsutaTrellisWindow", "TsutaTrellisExtra"].iter().any(|class| class.encode_utf16().eq(name[..n].iter().copied()))
    }

    pub(super) fn trellis_news(&mut self, change: TrellisChange, state: &mut State, reply: &mut Reply) {
        let moments = &mut state.moments;
        match change {
            TrellisChange::Gone => {
                moments.forget_trellis();
                self.tasks.undoing.clear();
            }
            TrellisChange::Said(FromTrellis::Work(work)) => {
                if work.state == WorkState::Failed {
                    reply.say(words::move_failed())
                }
                let id = Id::Trellis(work.id);
                let offer = moments.work(id).is_none() && !self.trellis_in_front();
                moments.report(id, work, offer);
            }
            TrellisChange::Said(FromTrellis::Done(deed)) => moments.trellis_deed(deed, self.trellis_in_front()),
            TrellisChange::Said(FromTrellis::Undone { deed, worked }) => {
                moments.deeds.retain(|(id, _)| *id != Id::Trellis(deed));
                moments.close_empty_history();
                // Trellis also says this about old deeds that nobody asked about.
                let asked = self.tasks.undoing.iter().position(|known| *known == deed);
                if let Some(at) = asked {
                    self.tasks.undoing.remove(at);
                }
                if !worked && asked.is_some() {
                    reply.say(words::undo_failed())
                }
            }
            TrellisChange::Said(FromTrellis::Gather { paths }) => {
                self.drawer_change(Command::AddToDrawer(paths));
                return;
            }
            _ => return,
        }
        reply.change(What::Moments);
    }

    pub(super) fn read_screen(&self, area: Pixels) {
        let post = self.post.clone();
        self.shell.reading().read_screen(area, move |result| {
            let text = result.ok().map(|lines| lines.into_iter().map(|line| line.text).collect::<Vec<_>>().join("\n"));
            post.put(News::Task(Update::Read(text)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject};

    #[test]
    fn a_picker_failure_is_not_a_cancellation() {
        use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
        let path = PathBuf::from(r"C:\Garden");
        assert_eq!(picker_answer(Ok(path.clone())).unwrap(), Some(path));
        assert_eq!(picker_answer(Err(ERROR_CANCELLED.into())).unwrap(), None);
        assert_eq!(picker_answer(Err(E_ABORT.into())).unwrap(), None);
        assert_eq!(picker_answer(Err(ERROR_ACCESS_DENIED.into())).unwrap_err().code(), ERROR_ACCESS_DENIED.to_hresult());
    }

    #[test]
    fn a_second_question_releases_the_first_and_ignores_its_late_answer() {
        let mut tasks = Tasks::default();
        let first = Arc::downgrade(&tasks.question.insert(Question::ask().unwrap()).key);
        let name = HSTRING::from(first.upgrade().unwrap().as_str());
        let (ready, start) = channel();
        let picker = std::thread::spawn(move || unsafe {
            let mutex = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name).unwrap();
            assert_eq!(WaitForSingleObject(mutex, 0), WAIT_TIMEOUT);
            ready.send(()).unwrap();
            assert_eq!(WaitForSingleObject(mutex, 2000), WAIT_OBJECT_0);
            CloseHandle(mutex).unwrap();
        });
        start.recv().unwrap();
        let next = Arc::downgrade(&tasks.question.insert(Question::ask().unwrap()).key);
        picker.join().unwrap();
        assert!(!tasks.answered(&first));
        assert!(tasks.answered(&next));
        assert!(!tasks.answered(&next));
    }
}
