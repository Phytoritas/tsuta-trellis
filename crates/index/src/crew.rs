//! Threads that help with a search and sleep in between.

use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
};

type Work<'a> = dyn Fn() + Sync + 'a;

/// Work that is only valid while the one who gave it waits in [`Crew::run`].
#[derive(Clone, Copy)]
struct Job(*const Work<'static>);

// The work itself may be shared between threads.
unsafe impl Send for Job {}

#[derive(Default)]
struct State {
    job: Option<Job>,
    /// Tells one job from the next.
    round: u64,
    /// Helpers that are working on the job.
    inside: usize,
    closed: bool,
}

#[derive(Default)]
struct Room {
    state: Mutex<State>,
    begin: Condvar,
    end: Condvar,
}

impl Room {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) struct Crew {
    room: Arc<Room>,
    threads: Vec<JoinHandle<()>>,
}

/// Somebody waits for every answer, and it takes a moment only.
pub(crate) fn hurry() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

impl Crew {
    pub fn new(helpers: usize) -> Crew {
        let room = Arc::new(Room::default());
        let threads = (0..helpers).filter_map(|_| {
            let room = room.clone();
            let thread = std::thread::Builder::new().name("index helper".to_owned());
            thread.stack_size(1 << 16).spawn(move || help(&room)).ok()
        });
        Crew {
            threads: threads.collect(),
            room,
        }
    }

    /// Does the work here and on every helper that wakes up in time. The work has to share itself
    /// out, and it is complete when the call here returns.
    pub fn run(&self, work: &Work) {
        /// Takes the job back and waits for those who are still at it, also after a panic.
        struct Finish<'a>(&'a Room);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                let mut state = self.0.state();
                state.job = None;
                while state.inside > 0 {
                    state = self
                        .0
                        .end
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
        // The work outlives every use, because the end of this call waits for all of them.
        let job =
            Job(unsafe { std::mem::transmute::<*const Work<'_>, *const Work<'static>>(work) });
        let mut state = self.room.state();
        state.job = Some(job);
        state.round += 1;
        drop(state);
        let _finish = Finish(&self.room);
        self.room.begin.notify_all();
        work();
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        self.room.state().closed = true;
        self.room.begin.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn help(room: &Room) {
    /// Leaves the job, also after a panic.
    struct Leave<'a>(&'a Room);
    impl Drop for Leave<'_> {
        fn drop(&mut self) {
            self.0.state().inside -= 1;
            self.0.end.notify_all();
        }
    }
    hurry();
    let mut seen = 0;
    loop {
        let job = {
            let mut state = room.state();
            loop {
                if state.closed {
                    return;
                }
                match state.job {
                    Some(job) if state.round != seen => {
                        seen = state.round;
                        state.inside += 1;
                        break job;
                    }
                    _ => {
                        state = room
                            .begin
                            .wait(state)
                            .unwrap_or_else(PoisonError::into_inner)
                    }
                }
            }
        };
        let _leave = Leave(room);
        // Whoever gave the job waits until this helper has left it.
        unsafe { (*job.0)() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn work_is_complete_when_the_call_returns() {
        for helpers in [0, 1, 3] {
            let crew = Crew::new(helpers);
            for round in 0..2000 {
                let next = AtomicU32::new(0);
                let sum = AtomicU32::new(0);
                crew.run(&|| {
                    loop {
                        let number = next.fetch_add(1, Ordering::Relaxed);
                        if number >= 50 {
                            return;
                        }
                        sum.fetch_add(number, Ordering::Relaxed);
                    }
                });
                assert_eq!(sum.load(Ordering::Relaxed), 1225, "{round}");
            }
        }
    }
}
