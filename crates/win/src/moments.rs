//! A queue of prompts. Work and undo IDs are only unique within the program that issued them.
use crate::words::{self, either};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use trellis_actions::api::{Deed as Action, Past};
use tsuta_shell::workspace::{
    downloads::Received,
    link::{Deed, Work, WorkState},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Win(u64),
    Trellis(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moment {
    Download { file: Received, folder: Option<PathBuf> },
    Work(Id),
    Reading(String),
    Deeds,
}

#[derive(Clone, Debug)]
pub struct Running {
    pub id: Id,
    pub work: Work,
    /// The latest 48 samples, in bytes per second.
    pub speeds: VecDeque<u64>,
}

impl Running {
    pub fn fraction(&self) -> Option<f32> {
        let w = &self.work;
        (w.total > 0).then(|| (w.done.min(w.total) as f64 / w.total as f64) as f32)
    }
    pub fn seconds_left(&self) -> Option<u64> {
        let w = &self.work;
        (w.total > 0 && w.bytes_per_second > 0 && w.state == WorkState::Running)
            .then(|| w.total.saturating_sub(w.done).div_ceil(w.bytes_per_second))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Moments {
    pub queue: VecDeque<Moment>,
    pub works: Vec<Running>,
    pub deeds: Vec<(Id, Deed)>,
    pub(crate) folders: HashMap<String, PathBuf>,
}

fn kind(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

impl Moments {
    pub fn front(&self) -> Option<&Moment> {
        self.queue.front()
    }
    pub fn work(&self, id: Id) -> Option<&Running> {
        self.works.iter().find(|w| w.id == id)
    }

    pub(crate) fn offer(&mut self, file: Received) {
        let folder = self.folders.get(&kind(&file.path)).cloned();
        self.queue.retain(|m| !matches!(m,Moment::Download{file:old,..} if old.path==file.path));
        self.enqueue(Moment::Download { file, folder });
    }

    /// Remembers the folder for the next file of this kind. True when the file got another name, because one of the
    /// same name was there already.
    pub(crate) fn moved(&mut self, path: &Path, result: &Path) -> bool {
        let folder = result.parent().unwrap_or(result);
        let ext = kind(path);
        self.folders.insert(ext.clone(), folder.to_owned());
        self.queue.retain(|m| !matches!(m,Moment::Download{file,..} if file.path==path));
        for m in &mut self.queue {
            if let Moment::Download { file, folder: to } = m
                && kind(&file.path) == ext
            {
                *to = Some(folder.to_owned())
            }
        }
        path.file_name() != result.file_name()
    }

    pub(crate) fn enqueue(&mut self, m: Moment) {
        if !self.queue.contains(&m) {
            if self.queue.len() >= 64 {
                self.queue.remove(1);
            }
            self.queue.push_back(m);
        }
    }

    /// Puts away what waits without asking. True when there was something.
    pub(crate) fn defer(&mut self) -> bool {
        !std::mem::take(&mut self.queue).is_empty()
    }

    pub(crate) fn show(&mut self, m: Moment) {
        self.queue.retain(|known| *known != m);
        self.queue.push_front(m);
    }

    pub(crate) fn update(&mut self, id: Id, work: Work) {
        if matches!(work.state, WorkState::Finished | WorkState::Failed) {
            self.works.retain(|r| r.id != id);
            self.queue.retain(|m| *m != Moment::Work(id));
            return;
        }
        if let Some(running) = self.works.iter_mut().find(|r| r.id == id) {
            if running.speeds.len() == 48 {
                running.speeds.pop_front();
            }
            running.speeds.push_back(work.bytes_per_second);
            running.work = work;
        } else {
            let speeds = VecDeque::from([work.bytes_per_second]);
            self.works.push(Running { id, work, speeds });
            self.enqueue(Moment::Work(id));
        }
    }

    pub(crate) fn forget_trellis(&mut self) {
        self.queue.retain(|m| !matches!(m, Moment::Work(Id::Trellis(_))));
        self.works.retain(|r| matches!(r.id, Id::Win(_)));
        self.deeds.retain(|(id, _)| matches!(id, Id::Win(_)));
        self.close_empty_history();
    }

    pub(crate) fn close_empty_history(&mut self) {
        if self.deeds.is_empty() {
            self.queue.retain(|m| *m != Moment::Deeds);
        }
    }

    pub(crate) fn done(&mut self, id: Id, deed: Deed) {
        self.deeds.retain(|(other, _)| *other != id);
        self.deeds.insert(0, (id, deed));
        self.deeds.sort_by_key(|(_, d)| std::cmp::Reverse(d.when));
        self.deeds.truncate(64);
    }

    pub(crate) fn history(&mut self, past: Vec<Past>) {
        self.deeds.retain(|(id, _)| matches!(id, Id::Trellis(_)));
        for p in past.into_iter().rev() {
            let title = match p.deed {
                Action::Move => either("파일 옮김", "Moved files"),
                Action::Pack => either("ZIP으로 묶음", "Created ZIP"),
                _ => either("폴더에 모음", "Collected files"),
            };
            let text = p.into.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
            let deed = Deed {
                id: p.id.0,
                title: format!("{title} ({})", p.items),
                text,
                when: p.time.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
                files: p.names,
            };
            self.done(Id::Win(deed.id), deed);
        }
        self.close_empty_history();
    }
}

pub(crate) fn action_error(reason: trellis_actions::api::Reason) -> &'static str {
    use trellis_actions::api::Reason;
    match reason {
        Reason::DiskFull => words::no_space(),
        Reason::NotFound => words::missing_item(),
        _ => words::move_failed(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(crate) fn work(state: WorkState) -> Work {
        Work { id: 2, title: String::new(), text: String::new(), done: 64, total: 100, bytes_per_second: 10, state, window: 0 }
    }
    #[test]
    fn prompts_keep_order_and_a_dismissed_work_stays_quiet() {
        let mut m = Moments::default();
        let id = Id::Win(2);
        m.update(id, work(WorkState::Running));
        m.enqueue(Moment::Reading("글".into()));
        m.update(Id::Trellis(2), work(WorkState::Running));
        m.done(Id::Win(7), Deed { id: 7, title: "files".into(), text: String::new(), when: 1, files: Vec::new() });
        m.enqueue(Moment::Deeds);
        assert_eq!(m.queue.pop_front(), Some(Moment::Work(id)));
        m.update(id, work(WorkState::Held));
        assert_eq!(m.queue.len(), 3);
        m.forget_trellis();
        assert_eq!(m.queue.len(), 2);
        assert_eq!(m.deeds[0].0, Id::Win(7));
        m.history(vec![]);
        assert_eq!(m.queue.len(), 1);
        assert!(m.work(id).is_some());
        m.update(id, work(WorkState::Finished));
        assert!(m.works.is_empty());
        assert_eq!(m.front(), Some(&Moment::Reading("글".into())));
    }

    #[test]
    fn the_ring_is_bounded_and_ends_with_its_work() {
        let mut m = Moments::default();
        let id = Id::Win(2);
        let mut w = work(WorkState::Running);
        m.update(id, w.clone());
        let r = m.work(id).unwrap();
        assert_eq!(r.fraction(), Some(0.64));
        assert_eq!(r.seconds_left(), Some(4));
        w.total = 0;
        m.update(id, w.clone());
        assert_eq!(m.work(id).unwrap().fraction(), None);
        w.total = 10;
        m.update(id, w);
        assert_eq!(m.work(id).unwrap().fraction(), Some(1.0));
        m.update(id, work(WorkState::Failed));
        assert!(m.works.is_empty());
    }

    #[test]
    fn only_completed_moves_teach_the_next_download() {
        let mut m = Moments::default();
        let file = Received { path: "A.JPG".into(), bytes: 500, from: None };
        m.offer(file.clone());
        assert!(matches!(m.front(), Some(Moment::Download { folder: None, .. })));
        m.moved(&file.path, &Path::new("photos").join(file.path.file_name().unwrap()));
        m.offer(Received { path: "B.jpg".into(), ..file });
        assert!(matches!(m.front(),Some(Moment::Download{folder:Some(folder),..}) if folder==Path::new("photos")));
    }
}
