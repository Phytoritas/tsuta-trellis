//! A lease spans the lifetime of filesystem handles, including directory watches.
//! Writers interrupt matching readers and leave a short gap for their own retries.
use crate::scan;
use std::{
    collections::VecDeque,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HANDLE,
    Globalization::{CSTR_EQUAL, CompareStringOrdinal},
    System::Threading::{CreateEventW, SetEvent},
};

pub(crate) struct Wake(OwnedHandle);
impl Wake {
    pub fn new() -> windows::core::Result<Arc<Self>> {
        // An auto-reset event coalesces commands. Each wake drains the entire queue.
        let raw = unsafe { CreateEventW(None, false, false, None) }?;
        Ok(Arc::new(Self(unsafe {
            OwnedHandle::from_raw_handle(raw.0)
        })))
    }
    pub fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
    pub fn signal(&self) {
        unsafe {
            let _ = SetEvent(self.handle());
        }
    }
}
fn key(path: &Path) -> Vec<u16> {
    let mut path = scan::path_buf(path);
    path.pop();
    while path.last() == Some(&92) {
        path.pop();
    }
    path
}
fn below(path: &[u16], root: &[u16]) -> bool {
    path.len() >= root.len()
        && (path.len() == root.len() || path[root.len()] == 92)
        && unsafe { CompareStringOrdinal(&path[..root.len()], root, true) } == CSTR_EQUAL
}

struct Reader {
    path: Vec<u16>,
    wake: Option<Arc<Wake>>,
    cancelled: Arc<AtomicBool>,
}
#[derive(Default)]
struct Readers {
    active: Vec<Arc<Reader>>,
    paused: VecDeque<(Vec<u16>, Instant)>,
}
impl Readers {
    // Writers can release thousands of paths in succession. Each pause is
    // appended and retired once, in deadline order.
    fn expire(&mut self, now: Instant) {
        while self.paused.front().is_some_and(|(_, end)| *end <= now) {
            self.paused.pop_front();
        }
    }
}
#[derive(Default)]
pub(crate) struct Gate {
    resting: AtomicBool,
    readers: Mutex<Readers>,
    closed: Condvar,
}
pub(crate) struct Lease {
    gate: Arc<Gate>,
    reader: Arc<Reader>,
}
impl Lease {
    pub fn cancelled(&self) -> bool {
        self.reader.cancelled.load(Ordering::Acquire)
    }
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.reader.cancelled.clone()
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = self.gate.readers.lock().unwrap();
        state.active.retain(|v| !Arc::ptr_eq(v, &self.reader));
        self.gate.closed.notify_all();
    }
}
impl Gate {
    pub fn resting(&self) -> bool {
        self.resting.load(Ordering::Acquire)
    }
    pub fn rest(&self, value: bool) -> bool {
        let state = self.readers.lock().unwrap();
        if self.resting.swap(value, Ordering::AcqRel) == value {
            return false;
        }
        if value {
            for reader in &state.active {
                reader.cancelled.store(true, Ordering::Release);
                if let Some(w) = &reader.wake {
                    w.signal()
                }
            }
        }
        true
    }
    pub fn enter(self: &Arc<Self>, path: &Path, wake: Option<Arc<Wake>>) -> Result<Lease, Instant> {
        let path = key(path);
        let mut state = self.readers.lock().unwrap();
        let now = Instant::now();
        state.expire(now);
        if self.resting() {
            return Err(now + Duration::from_secs(86400));
        }
        if let Some(until) = state
            .paused
            .iter()
            .filter(|(root, _)| below(&path, root))
            .map(|(_, end)| *end)
            .max()
        {
            return Err(until);
        }
        let reader = Arc::new(Reader {
            path,
            wake,
            cancelled: Arc::default(),
        });
        state.active.push(reader.clone());
        Ok(Lease {
            gate: self.clone(),
            reader,
        })
    }

    pub fn release(&self, path: &Path) {
        let start = Instant::now();
        let root = key(path);
        let limit = Duration::from_millis(300);
        // The write engine retries for one second after this call returns.
        let mut state = self.readers.lock().unwrap();
        let now = Instant::now();
        let until = now + limit + Duration::from_millis(1200);
        state.expire(now);
        for reader in &state.active {
            if below(&reader.path, &root) {
                reader.cancelled.store(true, Ordering::Release);
                if let Some(w) = &reader.wake {
                    w.signal();
                }
            }
        }
        state.paused.push_back((root.clone(), until));
        let _wait = self.closed.wait_timeout_while(
            state,
            limit.saturating_sub(start.elapsed()),
            |readers| readers.active.iter().any(|r| below(&r.path, &root)),
        );
    }
}

#[test]
fn path_boundaries() {
    let root = key(Path::new(r"C:\한글\Root\"));
    assert!(below(&key(Path::new(r"\\?\C:\한글\ROOT")), &root));
    assert!(below(&key(Path::new(r"c:\한글\root\child")), &root));
    assert!(!below(&key(Path::new(r"C:\한글\root2")), &root));
    assert!(below(
        &key(Path::new(r"\\?\UNC\server\share\한글")),
        &key(Path::new(r"\\server\share\"))
    ));
}
