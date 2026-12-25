//! Which programs hold a file, and asking one of them to close its window.
//!
//! Needs no administrator rights and never ends a program. Everything slow runs on a thread of its own.
use crate::{
    api::{Failure, Reason},
    native::*,
    shell::wide,
};
use std::{
    ffi::{OsString, c_void},
    fs,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    Wdk::Storage::FileSystem::{FileProcessIdsUsingFileInformation, NtQueryInformationFile},
    Win32::{
        Foundation::*,
        System::{IO::IO_STATUS_BLOCK, RestartManager::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, PCWSTR, PWSTR},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The HWND, for bringing it to the front.
    pub handle: isize,
    pub title: String,
}

/// A running program that holds one of the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// As Windows calls the program, such as Microsoft Word.
    pub name: String,
    pub process: u32,
    /// Tells two processes apart that had the same number, as a Windows file time.
    pub started: u64,
    /// The program file, which also has its icon.
    pub program: Option<PathBuf>,
    /// Its windows from front to back. A window whose title names one of the files comes first.
    pub windows: Vec<Window>,
    /// The first window names one of the files in its title.
    pub sure: bool,
    /// This process itself.
    pub own: bool,
}

impl Holder {
    /// The window to close for the file. None when there is no window or when several could be meant.
    pub fn window(&self) -> Option<&Window> {
        self.windows
            .first()
            .filter(|_| self.sure || self.windows.len() == 1)
    }
}

/// How waiting for a file ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Release {
    Free,
    /// The time is over, for example because the program asks whether to save.
    Held,
    /// The window is gone or belongs to another program now.
    NoWindow,
    /// Windows did not pass the question on. Programs with administrator rights do not take any.
    Refused(Failure),
}

/// More files than this are not looked at inside a folder.
const MOST_FILES: usize = 20_000;
const MOST_LOCKED: usize = 200;

/// The files themselves, and what is held inside folders.
fn suspects(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = Vec::new();
    for path in paths {
        match entry(path) {
            Ok(Some(meta)) if folder(&meta) && !reparse(&meta) => folders.push(path.clone()),
            Ok(Some(_)) => found.push(path.clone()),
            _ => {}
        }
    }
    let mut seen = 0;
    while let Some(items) = folders.pop().map(fs::read_dir) {
        for item in items.into_iter().flatten().flatten() {
            seen += 1;
            if seen > MOST_FILES || found.len() >= MOST_LOCKED {
                return found;
            }
            let Ok(meta) = item.metadata() else {
                continue;
            };
            let path = item.path();
            if folder(&meta) {
                if !reparse(&meta) {
                    folders.push(path);
                }
            } else if deletable(&path).is_err_and(|e| matches!(e.code, 32 | 33)) {
                found.push(path);
            }
        }
    }
    found
}

/// Processes with an open handle on the entry, also on a folder, about which the Restart Manager knows nothing.
fn users(path: &Path) -> Vec<u32> {
    let Ok(file) = inspect(path) else {
        return Vec::new();
    };
    let mut buffer = vec![0usize; 256];
    let mut status = IO_STATUS_BLOCK::default();
    let answer = unsafe {
        NtQueryInformationFile(
            raw(&file),
            &mut status,
            buffer.as_mut_ptr().cast::<c_void>(),
            size_of_val(buffer.as_slice()) as u32,
            FileProcessIdsUsingFileInformation,
        )
    };
    if answer.is_err() {
        return Vec::new();
    }
    let count = buffer[0] as u32 as usize;
    let own = unsafe { GetCurrentProcessId() };
    // This handle counts as well, so this process is always among them.
    let processes = buffer[1..].iter().take(count).map(|id| *id as u32);
    processes.filter(|id| *id != own && *id != 0).collect()
}

fn process(id: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    let handle = unsafe { OpenProcess(access, false, id) }.ok()?;
    Some(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

fn started(process: &OwnedHandle) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [start, end, kernel, user] = &mut times;
    unsafe { GetProcessTimes(HANDLE(process.as_raw_handle()), start, end, kernel, user) }.ok()?;
    Some(number(times[0]))
}

fn number(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

fn program(process: &OwnedHandle) -> Option<PathBuf> {
    let mut name = vec![0; 32 * 1024];
    let mut length = name.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            HANDLE(process.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    Some(OsString::from_wide(&name[..length as usize]).into())
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe { RmEndSession(self.0) };
    }
}
impl Session {
    fn start() -> std::result::Result<Self, WIN32_ERROR> {
        let mut session = 0;
        let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
        match unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) } {
            ERROR_SUCCESS => Ok(Self(session)),
            error => Err(error),
        }
    }
    fn ask(
        &self,
        files: &[PathBuf],
        processes: &[RM_UNIQUE_PROCESS],
    ) -> std::result::Result<Vec<RM_PROCESS_INFO>, WIN32_ERROR> {
        let names = files.iter().map(|path| wide(path)).collect::<Vec<_>>();
        let names = names
            .iter()
            .map(|name| PCWSTR(name.as_ptr()))
            .collect::<Vec<_>>();
        let files = (!names.is_empty()).then_some(names.as_slice());
        let processes = (!processes.is_empty()).then_some(processes);
        match unsafe { RmRegisterResources(self.0, files, processes, None) } {
            ERROR_SUCCESS => {}
            error => return Err(error),
        }
        let mut found = vec![RM_PROCESS_INFO::default(); 16];
        loop {
            let mut needed = 0;
            let mut count = found.len() as u32;
            let mut reasons = 0;
            let answer = unsafe {
                RmGetList(
                    self.0,
                    &mut needed,
                    &mut count,
                    Some(found.as_mut_ptr()),
                    &mut reasons,
                )
            };
            match answer {
                ERROR_SUCCESS => {
                    found.truncate(count as usize);
                    return Ok(found);
                }
                // Programs can start between two questions.
                ERROR_MORE_DATA if needed < 4096 => {
                    found.resize(needed as usize + 8, RM_PROCESS_INFO::default());
                }
                error => return Err(error),
            }
        }
    }
}

struct Listed {
    window: Window,
    process: u32,
}

fn class(window: HWND) -> String {
    let mut name = [0; 256];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn owner(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

unsafe extern "system" fn list_window(window: HWND, list: LPARAM) -> BOOL {
    // Only reads what Windows keeps itself, so a program that hangs does not matter.
    let list = unsafe { &mut *(list.0 as *mut Vec<Listed>) };
    let shown = unsafe {
        IsWindowVisible(window).as_bool()
            && GetWindow(window, GW_OWNER).is_err()
            && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
            && window != GetShellWindow()
    };
    let mut title = [0; 512];
    let length = unsafe { GetWindowTextW(window, &mut title) };
    if !shown || length <= 0 {
        return true.into();
    }
    let process = match class(window).as_str() {
        // Desktop and taskbar are never closed.
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => return true.into(),
        // The frame of an app from the store belongs to Windows, what is in it to the app.
        "ApplicationFrameWindow" => {
            let mut inner = 0u32;
            unsafe {
                let _ = EnumChildWindows(
                    Some(window),
                    Some(find_app),
                    LPARAM(&raw mut inner as isize),
                );
            }
            inner
        }
        _ => owner(window),
    };
    list.push(Listed {
        window: Window {
            handle: window.0 as isize,
            title: String::from_utf16_lossy(&title[..length as usize]),
        },
        process,
    });
    true.into()
}

unsafe extern "system" fn find_app(window: HWND, process: LPARAM) -> BOOL {
    if class(window) == "Windows.UI.Core.CoreWindow" {
        unsafe { *(process.0 as *mut u32) = owner(window) };
        return false.into();
    }
    true.into()
}

fn windows() -> Vec<Listed> {
    let mut list = Vec::<Listed>::new();
    unsafe {
        let _ = EnumWindows(Some(list_window), LPARAM(&raw mut list as isize));
    }
    list
}

fn holder(info: &RM_PROCESS_INFO, windows: &[Listed], names: &[String]) -> Holder {
    let id = info.Process.dwProcessId;
    let running = process(id, PROCESS_QUERY_LIMITED_INFORMATION);
    let program = running.as_ref().and_then(program);
    let end = info.strAppName.iter().position(|unit| *unit == 0);
    let mut name = String::from_utf16_lossy(&info.strAppName[..end.unwrap_or(0)]);
    if name.is_empty() {
        let stem = program.as_ref().and_then(|path| path.file_stem());
        name = stem.map_or_else(|| id.to_string(), |stem| stem.to_string_lossy().into());
    }
    let meant = |window: &Window| {
        let title = window.title.to_lowercase();
        names.iter().any(|name| title.contains(name))
    };
    let mut own = windows
        .iter()
        .filter(|listed| listed.process == id)
        .map(|listed| listed.window.clone())
        .collect::<Vec<_>>();
    own.sort_by_key(|window| !meant(window));
    Holder {
        name,
        process: id,
        started: number(info.Process.ProcessStartTime),
        program,
        sure: own.first().is_some_and(meant),
        windows: own,
        own: id == unsafe { GetCurrentProcessId() },
    }
}

/// Every program that holds one of the files, or something inside one of the folders. Takes some time, so it
/// belongs on a worker thread, as with [`find`].
pub fn holders(paths: &[PathBuf]) -> Result<Vec<Holder>> {
    let files = suspects(paths);
    let mut ids = paths
        .iter()
        .filter(|path| path.is_dir())
        .flat_map(|path| users(path))
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let processes = ids
        .into_iter()
        .filter_map(|id| {
            let start = started(&process(id, PROCESS_QUERY_LIMITED_INFORMATION)?)?;
            Some(RM_UNIQUE_PROCESS {
                dwProcessId: id,
                ProcessStartTime: FILETIME {
                    dwLowDateTime: start as u32,
                    dwHighDateTime: (start >> 32) as u32,
                },
            })
        })
        .collect::<Vec<_>>();
    if files.is_empty() && processes.is_empty() {
        return Ok(Vec::new());
    }
    let found = Session::start()
        .and_then(|session| session.ask(&files, &processes))
        .map_err(|error| {
            let path = paths.first().map_or(Path::new(""), PathBuf::as_path);
            io_error(path, std::io::Error::from_raw_os_error(error.0 as i32))
        })?;
    let windows = windows();
    // Some programs show the name without its ending.
    let names = files
        .iter()
        .chain(paths)
        .filter_map(|path| Some(path.file_stem()?.to_string_lossy().to_lowercase()))
        .collect::<Vec<_>>();
    Ok(found
        .iter()
        .map(|info| holder(info, &windows, &names))
        .collect())
}

/// Looks for the holders on a thread of its own. The answer comes from there.
pub fn find(paths: Vec<PathBuf>, answer: impl FnOnce(Result<Vec<Holder>>) + Send + 'static) {
    let start = std::thread::Builder::new().name("trellis-locks".into());
    let _ = start.spawn(move || answer(holders(&paths)));
}

/// Asks the program to close this window, as its close button would. It can still ask whether to save.
/// Returns at once.
pub fn ask_to_close(holder: &Holder, window: &Window) -> std::result::Result<(), Release> {
    let running = process(holder.process, PROCESS_QUERY_LIMITED_INFORMATION);
    let same = running.is_some_and(|process| started(&process) == Some(holder.started));
    let current = same
        && windows()
            .iter()
            .any(|now| now.process == holder.process && now.window.handle == window.handle);
    if !current {
        return Err(Release::NoWindow);
    }
    let target = HWND(window.handle as *mut c_void);
    unsafe { PostMessageW(Some(target), WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|e| {
        let path = holder.program.clone().unwrap_or_default();
        Release::Refused(win_error(&path, e))
    })
}

struct Event(OwnedHandle);
impl Event {
    fn new() -> Option<Self> {
        let event = unsafe { CreateEventW(None, true, false, None) }.ok()?;
        Some(Self(unsafe { OwnedHandle::from_raw_handle(event.0) }))
    }
    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

/// Waits for files to become free. Dropping it stops the waiting, and then no answer comes.
pub struct Waiting(Arc<Event>);
impl Drop for Waiting {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.0.handle()) };
    }
}

fn wait(
    paths: &[PathBuf],
    holders: &[Holder],
    patience: Duration,
    stop: &Event,
) -> Option<Release> {
    // Windows tells when a program ends. That a program closes a single file has to be tried.
    const LOOK: Duration = Duration::from_millis(200);
    /// More than WaitForMultipleObjects takes together with the event is not worth telling apart.
    const MOST: usize = 63;
    let ends = Instant::now() + patience;
    let mut processes = holders
        .iter()
        .filter_map(|holder| {
            let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
            process(holder.process, access)
                .filter(|process| started(process) == Some(holder.started))
        })
        .take(MOST)
        .collect::<Vec<_>>();
    let mut held = suspects(paths);
    held.extend(paths.iter().filter(|path| path.is_dir()).cloned());
    loop {
        held.retain(|path| deletable(path).is_err_and(|e| !matches!(e.reason, Reason::NotFound)));
        if held.is_empty() {
            return Some(Release::Free);
        }
        let left = ends.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Some(Release::Held);
        }
        let mut handles = vec![stop.handle()];
        handles.extend(processes.iter().map(|p| HANDLE(p.as_raw_handle())));
        let answer = unsafe {
            WaitForMultipleObjects(&handles, false, left.min(LOOK).as_millis() as u32 + 1)
        };
        match answer {
            WAIT_OBJECT_0 => return None,
            WAIT_TIMEOUT => {}
            WAIT_EVENT(other) if other > 0 && (other as usize) < handles.len() => {
                processes.remove(other as usize - 1);
            }
            _ => return Some(Release::Held),
        }
    }
}

/// Waits until all files can be moved or deleted. The answer comes from a thread of its own.
pub fn wait_until_free(
    paths: Vec<PathBuf>,
    holders: Vec<Holder>,
    patience: Duration,
    answer: impl FnOnce(Release) + Send + 'static,
) -> Option<Waiting> {
    let stop = Arc::new(Event::new()?);
    let seen = stop.clone();
    std::thread::Builder::new()
        .name("trellis-locks".into())
        .spawn(move || {
            if let Some(release) = wait(&paths, &holders, patience, &seen) {
                answer(release);
            }
        })
        .ok()?;
    Some(Waiting(stop))
}

/// Asks the program to close the window of the file and waits for it. `patience` includes the time the user
/// takes to answer the program.
pub fn close_and_wait(
    paths: Vec<PathBuf>,
    holder: Holder,
    patience: Duration,
    answer: impl FnOnce(Release) + Send + 'static,
) -> Option<Waiting> {
    let Some(window) = holder.window().cloned() else {
        answer(Release::NoWindow);
        return None;
    };
    if let Err(release) = ask_to_close(&holder, &window) {
        answer(release);
        return None;
    }
    wait_until_free(paths, vec![holder], patience, answer)
}

type Result<T> = std::result::Result<T, Failure>;
