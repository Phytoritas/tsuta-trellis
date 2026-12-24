//! A worker that exists only while there is something to do. It leaves a few seconds after the last errand.

use crate::monitors::TruePixels;
use crate::pump::{Apartment, lock, wait_for};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

const LINGER: Duration = Duration::from_secs(4);

type Errand = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    waiting: VecDeque<Errand>,
    thread: Option<JoinHandle<()>>,
    working: bool,
    leaving: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    bell: Condvar,
}

pub(crate) struct Errands {
    name: &'static str,
    shared: Arc<Shared>,
}

impl Errands {
    pub fn new(name: &'static str) -> Errands {
        Errands {
            name,
            shared: Arc::default(),
        }
    }

    /// Does this after everything that was asked for before.
    pub fn run(&self, errand: impl FnOnce() + Send + 'static) {
        let mut state = lock(&self.shared.state);
        state.waiting.push_back(Box::new(errand));
        if state.working {
            self.shared.bell.notify_one();
            return;
        }
        let shared = self.shared.clone();
        let thread = std::thread::Builder::new()
            .name(self.name.into())
            .spawn(move || work(&shared));
        state.working = thread.is_ok();
        state.thread = thread.ok();
    }
}

impl Drop for Errands {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        state.leaving = true;
        state.waiting.clear();
        let thread = state.thread.take();
        drop(state);
        self.shared.bell.notify_one();
        if let Some(thread) = thread {
            wait_for(thread);
        }
    }
}

fn work(shared: &Shared) {
    let _pixels = TruePixels::new();
    let _apartment = Apartment::single();
    let mut state = lock(&shared.state);
    loop {
        if state.leaving {
            break;
        }
        if let Some(errand) = state.waiting.pop_front() {
            drop(state);
            errand();
            state = lock(&shared.state);
            continue;
        }
        let waited = shared.bell.wait_timeout(state, LINGER);
        let (next, result) = waited.unwrap_or_else(std::sync::PoisonError::into_inner);
        state = next;
        if result.timed_out() && state.waiting.is_empty() {
            break;
        }
    }
    state.working = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn errands_are_done_in_order_by_one_thread() {
        let errands = Errands::new("test");
        let (tell, told) = channel();
        for number in 0..4 {
            let tell = tell.clone();
            errands.run(move || tell.send((number, std::thread::current().id())).unwrap());
        }
        let done: Vec<_> = (0..4)
            .map(|_| told.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert!(
            done.iter()
                .enumerate()
                .all(|(index, (number, _))| index == *number)
        );
        assert!(done.iter().all(|(_, thread)| *thread == done[0].1));
    }
}
