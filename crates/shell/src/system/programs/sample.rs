use super::graphics::Graphics;
use super::{Bar, Group, Id, Member, Reading, Usage, stop};
use crate::windows::{List, Pin, Process, Program};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};
use windows::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS, SystemProcessInformation,
};
use windows::Win32::Foundation::{
    HANDLE, STATUS_INFO_LENGTH_MISMATCH, STATUS_INVALID_INFO_CLASS, UNICODE_STRING,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::GetActiveProcessorCount;
use windows::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;

/// Dropping the only sender wakes the sampler immediately, even during a long pause.
pub struct Running(Sender<Change>);

enum Change {
    Windows(Bar),
    Visible(Vec<u32>),
}

impl Running {
    pub fn watch(
        list: &List,
        pins: &[Pin],
        tell: impl Fn(Option<Vec<Group>>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (send, receive) = channel();
        let mut bar = Bar::new(list, pins);
        std::thread::Builder::new()
            .name("running programs".into())
            .spawn(move || {
                let mut meter = Meter::default();
                let mut next = Instant::now();
                tell(meter.read().map(|rows| bar.grouped(rows)));
                meter.gpu = Graphics::begin();
                loop {
                    next += Duration::from_secs(1);
                    loop {
                        match receive.recv_timeout(next.saturating_duration_since(Instant::now())) {
                            Ok(Change::Windows(latest)) => bar = latest,
                            Ok(Change::Visible(ids)) => {
                                meter.visible.clear();
                                meter.visible.extend(ids);
                            }
                            Err(RecvTimeoutError::Disconnected) => return,
                            Err(RecvTimeoutError::Timeout) => break,
                        }
                    }
                    next = next.max(Instant::now());
                    tell(meter.read().map(|rows| bar.grouped(rows)));
                }
            })?;
        Ok(Self(send))
    }

    pub fn bar(&self, list: &List, pins: &[Pin]) {
        let _ = self.0.send(Change::Windows(Bar::new(list, pins)));
    }

    pub fn visible(&self, ids: Vec<u32>) {
        let _ = self.0.send(Change::Visible(ids));
    }
}

struct Counter {
    at: Instant,
    started: u64,
    ticks: u64,
    cpu: Option<f32>,
    memory: Option<u64>,
}

struct Known {
    sequence: u64,
    seen: u32,
    process: Option<Process>,
    program: Arc<Program>,
    image: Arc<str>,
    protected: bool,
    last: Option<Counter>,
}

impl Known {
    fn new(pid: u32, name: &str, sequence: u64) -> Self {
        let process = Process::open(pid);
        let path = process.as_ref().and_then(Process::path);
        let protected = path.is_none()
            || process
                .as_ref()
                .is_none_or(|p| stop::protected(pid, p, name));
        let mut program = Program::new(path, process.as_ref().and_then(Process::app_id));
        if program.key.is_empty() {
            program.key = format!("system:{}", name.to_lowercase());
        }
        Self {
            sequence,
            seen: 0,
            process,
            program: Arc::new(program),
            image: name.into(),
            protected,
            last: None,
        }
    }

    fn sample(
        &mut self,
        pid: u32,
        at: Instant,
        rate: f64,
        memory: Option<u64>,
        refresh: bool,
    ) -> Option<Reading> {
        let mut id = Id { pid, started: 0 };
        let mut usage = Usage {
            memory,
            ..Default::default()
        };
        if let Some(last) = &self.last
            && last.cpu.is_some_and(|share| share < 0.0005)
            && !refresh
        {
            id.started = last.started;
            usage.memory = last.memory;
            usage.cpu = last.cpu;
        } else if let Some(process) = &self.process {
            let (started, ended, ticks) = process.times()?;
            if ended != 0 {
                return None;
            }
            id.started = started;
            if memory.is_none() && (refresh || self.last.is_none()) {
                let mut info = PROCESS_MEMORY_COUNTERS::default();
                let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                usage.memory = unsafe { K32GetProcessMemoryInfo(process.0, &mut info, size) }
                    .as_bool()
                    .then_some(info.WorkingSetSize as u64);
            } else if memory.is_none() {
                usage.memory = self.last.as_ref().and_then(|m| m.memory);
            }
            usage.cpu = self.last.as_ref().and_then(|previous| {
                let whole = at.duration_since(previous.at).as_secs_f64() * rate;
                let part = ticks.checked_sub(previous.ticks)?;
                Some((part as f64 / whole.max(1.)).min(1.) as f32)
            });
            self.last = Some(Counter {
                at,
                started,
                ticks,
                cpu: usage.cpu,
                memory: usage.memory,
            });
        }
        Some(Reading {
            program: self.program.clone(),
            member: Member {
                id,
                image: self.image.clone(),
                usage,
                protected: self.protected,
            },
            engines: vec![],
        })
    }
}

// The Windows 11 26100.4770 winternl.h addition is not yet in the bindings.
// It omits the per-thread inventory, by far the most expensive part of a scan.
const BASIC: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(0xfc);
#[repr(C)]
struct Basic {
    next: u32,
    pid: HANDLE,
    parent: HANDLE,
    sequence: u64,
    image: UNICODE_STRING,
}

#[derive(Default)]
struct Meter {
    full: bool,
    round: u32,
    // NtQuerySystemInformation gives a linked list, including all its strings,
    // inside this buffer. Reuse its storage across samples.
    data: Vec<u64>,
    known: HashMap<u32, Known>,
    visible: HashSet<u32>,
    gpu: Option<Graphics>,
}

impl Meter {
    fn read(&mut self) -> Option<Vec<Reading>> {
        let mut bytes = 0;
        if self.data.is_empty() {
            self.data.resize(32 * 1024, 0);
        }
        loop {
            let class = if self.full {
                SystemProcessInformation
            } else {
                BASIC
            };
            let status = unsafe {
                NtQuerySystemInformation(
                    class,
                    self.data.as_mut_ptr().cast(),
                    size_of_val(&self.data[..]) as u32,
                    &mut bytes,
                )
            };
            if status.is_ok() {
                break;
            }
            if !self.full && status == STATUS_INVALID_INFO_CLASS {
                self.full = true;
                continue;
            }
            if status != STATUS_INFO_LENGTH_MISMATCH
                || bytes as usize <= size_of_val(&self.data[..])
                || bytes > 128 * 1024 * 1024
            {
                return None;
            }
            self.data.resize((bytes as usize).div_ceil(8) + 16384, 0);
        }
        let now = Instant::now();
        let rate = 1e7 * f64::from(unsafe { GetActiveProcessorCount(u16::MAX) });
        let mut readings = Vec::with_capacity(self.known.len());
        // Large desktops can have thousands of sleeping helpers. Keep the
        // inventory, visible rows and active CPU counters live every second.
        // Rotate off-screen working sets and CPU readings that round to 0.0%.
        let turns = (self.known.len() as u32).div_ceil(260).clamp(1, 7);
        self.round = self.round.wrapping_add(1);
        let base = self.data.as_ptr().cast::<u8>();
        let length = bytes as usize;
        if length > size_of_val(&self.data[..]) {
            return None;
        }
        let mut offset = 0;
        loop {
            let (next, id, image, sequence, memory) = if self.full {
                if offset + size_of::<SYSTEM_PROCESS_INFORMATION>() > length {
                    return None;
                }
                let row = unsafe {
                    base.add(offset)
                        .cast::<SYSTEM_PROCESS_INFORMATION>()
                        .read_unaligned()
                };
                (
                    row.NextEntryOffset,
                    row.UniqueProcessId,
                    row.ImageName,
                    0,
                    Some(row.WorkingSetSize as u64),
                )
            } else {
                if offset + size_of::<Basic>() > length {
                    return None;
                }
                let row = unsafe { base.add(offset).cast::<Basic>().read_unaligned() };
                (row.next, row.pid, row.image, row.sequence, None)
            };
            let pid = id.0 as usize as u32;
            if pid != 0 {
                let discover = || {
                    let name = image.Buffer.0 as usize;
                    let end = name.checked_add(image.Length as usize)?;
                    let text = if name >= base as usize
                        && end <= base as usize + length
                        && name.is_multiple_of(2)
                        && image.Length > 0
                    {
                        String::from_utf16_lossy(unsafe {
                            std::slice::from_raw_parts(image.Buffer.0, image.Length as usize / 2)
                        })
                    } else {
                        format!("PID {pid}")
                    };
                    Some(Known::new(pid, &text, sequence))
                };
                let process = match self.known.entry(pid) {
                    Entry::Occupied(mut entry) => {
                        let previous = entry.get();
                        if previous.sequence != sequence || self.full && previous.process.is_none()
                        {
                            entry.insert(discover()?);
                        }
                        entry.into_mut()
                    }
                    Entry::Vacant(entry) => entry.insert(discover()?),
                };
                let refresh = self.full
                    || pid / 4 % turns == self.round % turns
                    || self.visible.contains(&pid);
                if let Some(reading) = process.sample(pid, now, rate, memory, refresh) {
                    readings.push(reading);
                    process.seen = self.round;
                }
            }
            if next == 0 {
                break;
            }
            offset += next as usize;
        }
        self.known.retain(|_, p| p.seen == self.round);
        if let Some(mut engines) = self.gpu.as_mut().and_then(Graphics::read) {
            for row in &mut readings {
                row.engines = engines.remove(&row.member.id.pid).unwrap_or_default();
                row.member.usage.gpu = Some(row.engines.iter().map(|(_, s)| *s).fold(0., f32::max));
            }
        } else {
            self.gpu = None;
        }
        Some(readings)
    }
}
