//! Slow drawer operations are serialized on the errands thread. Action progress arrives independently.
use super::*;
use crate::drawer::{self, Drawer, Thing};
use crate::moments::{Id, Moment, action_error};
use trellis_actions::{
    Actions,
    api::{ActionEvent, ActionId, ActionKind, ActionState, ActionStatus, Answer, Choice, Deed, Request},
};
use tsuta_shell::workspace::link::{FromTrellis, ToTrellis, TrellisChange, Work, WorkState};
use tsuta_ui::store::Store;
use windows::Win32::{System::Com::*, UI::Shell::*};

#[derive(Default)]
pub(super) struct Tasks {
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
    Start(Request),
    Status(Box<ActionStatus>),
    Read(Option<String>),
}

impl Tasks {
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

fn picker(title: &str, button: &str) -> windows::core::Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        dialog.SetOkButtonLabel(&HSTRING::from(button))?;
        dialog.Show(None)?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let result = name.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        Ok(result?)
    }
}

/// The button says what happens next, since nobody asks again.
fn choose_folder(title: &str, button: &str) -> Option<PathBuf> {
    if let Some(path) = tsuta_shell::windows::trellis_path()
        && let Ok(result) =
            std::process::Command::new(path).args(["--choose-folder", "--title", title, "--button", button]).output()
    {
        // Exit 1 means the user cancelled. Only an unavailable or failed picker needs the fallback.
        if result.status.code() == Some(1) {
            return None;
        }
        if result.status.success() {
            let path = PathBuf::from(String::from_utf8(result.stdout).ok()?);
            return path.is_absolute().then_some(path);
        }
    }
    picker(title, button).ok()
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

    pub(super) fn prepare_action(&self, command: Command, state: &State) {
        let post = self.post.clone();
        let items = state.drawer.clone();
        let date = state.now.date;
        let run = move || {
            let error = |message| post.put(News::Task(Update::Error(message)));
            let request = match command {
                Command::MoveDownload { path, into } => {
                    let choose = || choose_folder(words::move_where(), words::move_here());
                    let Some(into) = into.or_else(choose) else { return };
                    if !path.is_file() || !into.is_dir() {
                        return error(words::missing_item());
                    }
                    Request::Move { sources: vec![path], into }
                }
                Command::Collect(ref to) | Command::Pack(ref to) => {
                    let choose = || match command {
                        Command::Pack(_) => choose_folder(words::pack_where(), words::pack_here()),
                        _ => choose_folder(words::collect_where(), words::collect_here()),
                    };
                    let Some(into) = to.clone().or_else(choose) else { return };
                    let Ok((sources, skipped)) = drawer::available(&items) else { return error(words::missing_item()) };
                    if skipped {
                        error(words::skipped_items());
                    }
                    if matches!(command, Command::Pack(_)) {
                        let name = words::either("모음", "Collection");
                        let archive = into.join(format!("{name} {:02}-{:02}.zip", date.month, date.day));
                        Request::Pack { sources, archive }
                    } else {
                        Request::Copy { sources, into }
                    }
                }
                _ => return,
            };
            post.put(News::Task(Update::Start(request)));
        };
        let post = self.post.clone();
        if std::thread::Builder::new()
            .name("choose folder".into())
            .spawn(move || {
                let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                run();
                if entered {
                    unsafe { CoUninitialize() }
                }
            })
            .is_err()
        {
            post.put(News::Task(Update::Error(words::move_failed())))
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
            Update::Start(request) => {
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
                moments.update(Id::Trellis(work.id), work);
            }
            TrellisChange::Said(FromTrellis::Done(deed)) => {
                moments.done(Id::Trellis(deed.id), deed);
                moments.enqueue(Moment::Deeds);
            }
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
