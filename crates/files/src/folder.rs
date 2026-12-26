use crate::{
    Sink,
    api::*,
    gate::{Gate, Lease, Wake},
    scan,
};
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::*,
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Globalization::*,
        Storage::FileSystem::*,
        System::Threading::{INFINITE, WaitForMultipleObjects},
    },
    core::{PCWSTR, w},
};

pub(crate) enum Command {
    View(FolderView),
    Refresh,
}
pub(crate) struct Handle {
    tx: Sender<Command>,
    wake: Option<Arc<Wake>>,
    closed: Arc<AtomicBool>,
}
impl Handle {
    pub fn resume(&self) {
        if let Some(w) = &self.wake {
            w.signal()
        }
    }
    pub fn send(&self, cmd: Command) {
        if self.tx.send(cmd).is_ok()
            && let Some(w) = &self.wake
        {
            w.signal();
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        if let Some(w) = &self.wake {
            w.signal();
        }
    }
}

struct Watch(HANDLE);
impl Watch {
    fn new(p: &Path, parent: bool) -> Option<Self> {
        let path = scan::path_buf(p);
        let changes = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_CREATION;
        unsafe {
            FindFirstChangeNotificationW(
                PCWSTR(path.as_ptr()),
                false,
                if parent {
                    FILE_NOTIFY_CHANGE_DIR_NAME
                } else {
                    changes
                },
            )
        }
        .ok()
        .map(Self)
    }
    fn rearm(&self) -> bool {
        unsafe { FindNextChangeNotification(self.0) }.is_ok()
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = FindCloseChangeNotification(self.0);
        }
    }
}

// LCMapStringEx takes and returns byte counts for LCMAP_SORTKEY.
pub(super) fn key(name: &[u16]) -> Vec<u8> {
    if name.is_empty() {
        return Vec::new();
    }
    let mut buf = [0u16; 1024];
    let n = unsafe {
        LCMapStringEx(
            w!("ko-KR"),
            LCMAP_SORTKEY | SORT_DIGITSASNUMBERS.0 | NORM_IGNORECASE.0 | NORM_IGNOREWIDTH.0,
            name,
            Some(&mut buf),
            None,
            None,
            Default::default(),
        )
    };
    if n <= 0 {
        return name.iter().flat_map(|c| c.to_be_bytes()).collect();
    }
    unsafe { std::slice::from_raw_parts(buf.as_ptr().cast(), n as usize) }.to_vec()
}

mod groups;
struct Row {
    entry: Entry,
    name: Vec<u8>,
    kind: Option<Vec<u8>>,
}
// Large columns often spend more time in locale collation than enumeration.
fn prepare(rows: &mut [Row]) {
    let fill = |rows: &mut [Row]| {
        let mut wide = Vec::with_capacity(256);
        for row in rows {
            if row.name.is_empty() {
                wide.clear();
                wide.extend(row.entry.name.encode_wide());
                row.name = key(&wide);
            }
        }
    };
    if rows.len() < 8192 {
        fill(rows);
        return;
    }
    let chunk_size = rows.len().div_ceil(4);
    std::thread::scope(|s| {
        let mut chunks = rows.chunks_mut(chunk_size);
        let first = chunks.next().unwrap();
        for chunk in chunks {
            s.spawn(move || fill(chunk));
        }
        fill(first);
    });
}
fn listing(
    rows: &mut [Row],
    path: &Path,
    view: FolderView,
    complete: bool,
    revision: u64,
) -> Listing {
    prepare(rows);
    if view.sort == SortBy::Kind {
        for row in rows.iter_mut() {
            row.kind.get_or_insert_with(|| {
                Path::new(&row.entry.name)
                    .extension()
                    .map(|v| key(&v.encode_wide().collect::<Vec<_>>()))
                    .unwrap_or_default()
            });
        }
    }
    let mut shown: Vec<_> = rows
        .iter()
        .filter(|r| view.show_hidden || !r.entry.hidden)
        .collect();
    let compare = |a: &&Row, b: &&Row| {
        let (x, y) = (&a.entry, &b.entry);
        y.folder.cmp(&x.folder).then_with(|| {
            let order = match view.sort {
                SortBy::Name => std::cmp::Ordering::Equal,
                SortBy::Size => x.size.cmp(&y.size),
                SortBy::Modified => x.modified.cmp(&y.modified),
                SortBy::Kind => a.kind.cmp(&b.kind),
            }
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| x.name.cmp(&y.name));
            if view.descending {
                order.reverse()
            } else {
                order
            }
        })
    };
    let sections = if view.group == GroupBy::None {
        shown.sort_unstable_by(compare);
        Vec::new()
    } else {
        groups::arrange(&mut shown, view.group, compare)
    };
    let (mut folders, mut bytes) = (0, 0u64);
    let entries: Vec<_> = shown
        .into_iter()
        .map(|r| {
            if r.entry.folder {
                folders += 1
            } else {
                bytes = bytes.saturating_add(r.entry.size);
            }
            r.entry.clone()
        })
        .collect();
    Listing {
        sections,
        path: path.to_owned(),
        folders,
        files: entries.len() - folders,
        entries,
        bytes,
        complete,
        revision,
    }
}
struct Session {
    sink: Sink,
    id: FolderId,
    path: PathBuf,
    closed: Arc<AtomicBool>,
    view: FolderView,
    revision: u64,
    last: Option<FolderState>,
}
impl Session {
    fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
    fn send(&mut self, state: FolderState) {
        if self.closed() {
            return;
        }
        match (&self.last, &state) {
            (Some(FolderState::Listing(a)), FolderState::Listing(b))
                if a.complete == b.complete
                    && a.sections == b.sections
                    && a.entries == b.entries =>
            {
                return;
            }
            (Some(FolderState::Failed(a)), FolderState::Failed(b)) if a == b => return,
            _ => {}
        }
        self.revision += 1;
        self.last = Some(state.clone());
        (self.sink)(FilesEvent::Folder { id: self.id, state });
    }
    fn publish(&mut self, rows: &mut [Row], complete: bool) {
        let list = listing(rows, &self.path, self.view, complete, self.revision + 1);
        self.send(FolderState::Listing(Arc::new(list)));
    }
    fn read(&mut self, lease: &Lease) -> Option<Vec<Row>> {
        if self.closed() || lease.cancelled() {
            return None;
        }
        let mut rows = Vec::new();
        let start = Instant::now();
        let path = self.path.clone();
        let result = scan::column(&path, |entry, name| {
            if self.closed() || lease.cancelled() {
                return false;
            }
            let visible = self.view.show_hidden || !entry.hidden;
            let name = if rows.len() < 1024 {
                key(name)
            } else {
                Vec::new()
            };
            rows.push(Row {
                entry,
                name,
                kind: None,
            });
            if self.last.is_none() && visible && start.elapsed() >= Duration::from_millis(120) {
                self.publish(&mut rows, false);
            }
            true
        });
        if self.closed() || lease.cancelled() {
            return None;
        }
        match result {
            Ok(()) => {
                self.publish(&mut rows, true);
                Some(rows)
            }
            Err(e) => {
                self.send(FolderState::Failed(e));
                None
            }
        }
    }

    fn run(mut self, rx: Receiver<Command>, gate: Arc<Gate>, wake: Arc<Wake>) {
        if scan::is_wsl(&self.path)
            || (!is_network(&self.path)
                && scan::named(&self.path).is_some_and(|entry| entry.online_only))
        {
            return self.on_demand(rx, gate, wake);
        }
        while !self.closed() {
            if gate.resting() {
                unsafe {
                    WaitForMultipleObjects(&[wake.handle()], false, INFINITE);
                }
                for command in rx.try_iter() {
                    if let Command::View(view) = command {
                        self.view = view
                    }
                }
                continue;
            }
            match gate.enter(&self.path, Some(wake.clone())) {
                Ok(lease) => self.watch(&rx, &wake, &lease),
                Err(end) => {
                    // Closing a column must also interrupt the writer's grace period.
                    unsafe {
                        WaitForMultipleObjects(&[wake.handle()], false, timeout(Some(end)));
                    }
                    for command in rx.try_iter() {
                        if let Command::View(view) = command {
                            self.view = view;
                        }
                    }
                }
            }
        }
    }

    // Never leave a handle or a retry timer on a WSL share. Even a dormant tab
    // would otherwise keep Linux running. F5 explicitly asks for a fresh listing.
    fn on_demand(&mut self, rx: Receiver<Command>, gate: Arc<Gate>, wake: Arc<Wake>) {
        let mut rows = None;
        let mut refresh = true;
        while !self.closed() {
            let old = self.view;
            for cmd in rx.try_iter() {
                match cmd {
                    Command::View(view) => self.view = view,
                    Command::Refresh => refresh = true,
                }
            }
            let mut due = None;
            if refresh && !gate.resting() {
                match gate.enter(&self.path, Some(wake.clone())) {
                    Ok(lease) => {
                        rows = self.read(&lease);
                        refresh = lease.cancelled();
                    }
                    Err(end) => due = Some(end),
                }
            } else if self.view != old
                && let Some(rows) = &mut rows
            {
                self.publish(rows, true);
            }
            unsafe {
                WaitForMultipleObjects(&[wake.handle()], false, timeout(due));
            }
        }
    }

    fn watch(&mut self, rx: &Receiver<Command>, wake: &Wake, lease: &Lease) {
        const RETRY: Duration = Duration::from_secs(5);
        let remote = is_network(&self.path);
        if self.closed() || lease.cancelled() {
            return;
        }
        let mut watch = Watch::new(&self.path, false);
        if self.closed() || lease.cancelled() {
            return;
        }
        // A directory handle stays attached to its object after renaming. Watch
        // the parent too, so a change to the directory's own name wakes us.
        let mut parent = if remote {
            None
        } else {
            self.path.parent().and_then(|p| Watch::new(p, true))
        };
        let mut data = self.read(lease);
        let mut check = Instant::now() + RETRY;
        let mut next_read = Instant::now();
        let mut dirty = false;
        while !self.closed() && !lease.cancelled() {
            let poll = remote
                || watch.is_none()
                || data.is_none()
                || (parent.is_none() && self.path.parent().is_some());
            let deadline = if dirty {
                Some(next_read)
            } else {
                poll.then_some(check)
            };
            let mut handles = [wake.handle(), HANDLE::default(), HANDLE::default()];
            let mut len = 1;
            let mut parent_index = None;
            if !dirty {
                if let Some(w) = &watch {
                    handles[len] = w.0;
                    len += 1;
                }
                if let Some(p) = &parent {
                    parent_index = Some(len as u32);
                    handles[len] = p.0;
                    len += 1;
                }
            }
            let result =
                unsafe { WaitForMultipleObjects(&handles[..len], false, timeout(deadline)) };
            if self.closed() || lease.cancelled() {
                return;
            }
            let mut force = false;
            if result == WAIT_OBJECT_0 {
                let old = self.view;
                for cmd in rx.try_iter() {
                    match cmd {
                        Command::View(view) => self.view = view,
                        Command::Refresh => force = true,
                    }
                }
                if !force
                    && self.view != old
                    && let Some(rows) = data.as_mut()
                {
                    self.publish(rows, true);
                }
            } else if result == WAIT_TIMEOUT {
                if !dirty {
                    force = true;
                    if data.is_none() {
                        watch = None;
                    }
                    if parent.is_none() && !remote {
                        parent = self.path.parent().and_then(|p| Watch::new(p, true));
                    }
                }
            } else if Some(result.0) == parent_index {
                if !parent.as_ref().is_some_and(Watch::rearm) {
                    parent = None;
                }
                if data.is_none() || !self.path.is_dir() {
                    watch = None;
                    force = true;
                }
            } else if result.0 == 1 {
                if !watch.as_ref().is_some_and(Watch::rearm) {
                    watch = None;
                }
                // Merge the create and first write from a single file operation.
                next_read = next_read.max(Instant::now() + Duration::from_millis(8));
                dirty = true;
            } else {
                // Broken redirects can invalidate notification handles.
                watch = None;
                parent = None;
                check = Instant::now() + RETRY;
                continue;
            }
            if force || (dirty && Instant::now() >= next_read) {
                if self.closed() || lease.cancelled() {
                    return;
                }
                if watch.is_none() {
                    watch = Watch::new(&self.path, false);
                }
                let start = Instant::now();
                data = self.read(lease);
                if data.is_none() {
                    watch = None;
                }
                let rest =
                    (start.elapsed() * 3).clamp(Duration::from_millis(65), Duration::from_secs(2));
                next_read = Instant::now() + rest;
                check = Instant::now() + RETRY;
                dirty = false;
            }
        }
    }
}

fn timeout(deadline: Option<Instant>) -> u32 {
    deadline.map_or(INFINITE, |t| {
        t.saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000)
            .min((INFINITE - 1) as u128) as u32
    })
}

fn is_network(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                let root = [d as u16, 58, 92, 0];
                unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == 4 }
            }
            _ => false,
        },
        _ => false,
    }
}

pub(crate) fn open(
    sink: Sink,
    id: FolderId,
    path: PathBuf,
    view: FolderView,
    gate: Arc<Gate>,
) -> Handle {
    let (tx, rx) = channel();
    let closed = Arc::new(AtomicBool::new(false));
    let mut session = Session {
        sink,
        id,
        path,
        view,
        closed: closed.clone(),
        revision: 0,
        last: None,
    };
    let wake = match Wake::new() {
        Ok(w) => {
            let event = w.clone();
            crate::worker("folder", move || session.run(rx, gate, event));
            Some(w)
        }
        Err(error) => {
            crate::worker("folder", move || {
                session.send(FolderState::Failed(scan::failure(error)))
            });
            None
        }
    };
    Handle { tx, closed, wake }
}
