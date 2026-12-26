use crate::words::{self, either};
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use tsuta_shell::system::autorun::{Entry, Key};
use tsuta_shell::system::load::LoadState;
use tsuta_shell::system::programs::{Group, Id, Usage};
use tsuta_shell::windows::Program;

#[derive(Default)]
pub struct Programs {
    pub running: Option<Vec<Group>>,
    pub startup: Option<Vec<Entry>>,
    pub busy: Option<Key>,
    pub history: VecDeque<LoadState>,
    pub names: HashMap<String, String>,
    pub failed: bool,
}

impl Programs {
    pub fn remember(&mut self, load: LoadState) {
        if self.history.len() >= 60 {
            self.history.pop_front();
        }
        self.history.push_back(load);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Running,
    Startup,
}

impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Running => either("실행 중인 프로그램", "Running programs"),
            Self::Startup => either("시작 프로그램", "Startup programs"),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Wish {
    Visit(Option<Page>),
    Visible { icons: Vec<Arc<Program>>, pids: Vec<u32> },
    Close(String, Vec<Id>, bool),
    Switch(Key, bool),
    TaskManager,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Metric {
    #[default]
    Cpu,
    Ram,
    Gpu,
}

impl Metric {
    pub const ALL: [Metric; 3] = [Self::Cpu, Self::Ram, Self::Gpu];
    pub fn name(self) -> &'static str {
        match self {
            Self::Cpu => words::processor(),
            Self::Ram => words::memory(),
            Self::Gpu => words::graphics(),
        }
    }
    pub fn share(self, load: &LoadState) -> Option<f32> {
        match self {
            Self::Cpu => Some(load.processor),
            Self::Ram => (load.memory > 0).then(|| load.memory_used as f32 / load.memory as f32),
            Self::Gpu => load.graphics,
        }
    }

    fn value(self, usage: &Usage) -> Option<f64> {
        match self {
            Self::Cpu => usage.cpu.map(f64::from),
            Self::Ram => usage.memory.map(|n| n as f64),
            Self::Gpu => usage.gpu.map(f64::from),
        }
    }

    fn compare(self, a: &Usage, b: &Usage, ascending: bool) -> Ordering {
        match (self.value(a), self.value(b)) {
            (Some(a), Some(b)) => {
                if ascending {
                    a.total_cmp(&b)
                } else {
                    b.total_cmp(&a)
                }
            }
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            _ => Ordering::Equal,
        }
    }
}

#[derive(Default)]
pub(super) struct Order {
    pub metric: Metric,
    pub ascending: bool,
    pub keys: Vec<String>,
}

impl Order {
    pub fn update(&mut self, groups: &[Group], hold: bool) {
        // Keep the whole set of slots, including holes left by programs that
        // exited. The next release can compact the list and insert newcomers.
        if hold && !self.keys.is_empty() {
            return;
        }
        let mut rows: Vec<_> = groups.iter().collect();
        rows.sort_unstable_by(|a, b| {
            self.metric.compare(&a.usage, &b.usage, self.ascending).then_with(|| a.program.key.cmp(&b.program.key))
        });
        self.keys = rows.into_iter().map(|r| r.program.key.clone()).collect();
    }

    pub fn choose(&mut self, metric: Metric) {
        self.ascending = self.metric == metric && !self.ascending;
        self.metric = metric;
    }
}

pub(super) fn values(usage: &Usage) -> [String; 3] {
    let percent = |v: Option<f32>| v.map_or_else(|| "–".to_owned(), |n| format!("{:.1}%", n * 100.));
    let memory = usage.memory.map_or_else(
        || "–".to_owned(),
        |n| {
            let mb = n as f64 / 1_048_576.;
            if mb >= 1024. { format!("{:.1} GB", mb / 1024.) } else { format!("{mb:.0} MB") }
        },
    );
    [percent(usage.cpu), memory, percent(usage.gpu)]
}
