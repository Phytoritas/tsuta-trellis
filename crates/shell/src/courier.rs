//! A thread that waits for news from callbacks of Windows and for wishes of the program.

use crate::Trouble;
use crate::counts::{Woke, woke};
use crate::pump::{Apartment, wait_for};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::Result;

pub(crate) trait Reader {
    type News: Send + 'static;
    /// The kind of these news, for measurements.
    const KIND: Woke;

    /// How long to wait for more news of the same kind before all of them are read together.
    fn pause(_: &Self::News) -> Duration {
        Duration::ZERO
    }

    /// Gets everything that arrived since the last time, at least one.
    fn read(&mut self, news: Vec<Self::News>);
}

enum Letter<N> {
    News(N),
    Leave,
}

/// Given to callbacks. Telling never waits.
pub(crate) struct Teller<N>(Sender<Letter<N>>);

impl<N> Clone for Teller<N> {
    fn clone(&self) -> Self {
        Teller(self.0.clone())
    }
}

impl<N> Teller<N> {
    pub fn tell(&self, news: N) {
        let _ = self.0.send(Letter::News(news));
    }
}

pub(crate) struct Courier<N> {
    teller: Teller<N>,
    thread: Option<JoinHandle<()>>,
}

impl<N: Send + 'static> Courier<N> {
    pub fn start<R: Reader<News = N>>(
        name: &str,
        make: impl FnOnce(Teller<N>) -> Result<R> + Send + 'static,
        refused: Trouble,
    ) -> std::io::Result<Courier<N>> {
        let (tell, told) = channel::<Letter<N>>();
        let teller = Teller(tell);
        let own = teller.clone();
        let run = move || {
            let _apartment = Apartment::many();
            let mut reader = match make(own) {
                Ok(reader) => reader,
                Err(error) => return refused(error),
            };
            while let Ok(Letter::News(first)) = told.recv() {
                let pause = R::pause(&first);
                if !pause.is_zero() {
                    std::thread::sleep(pause);
                }
                let mut news = vec![first];
                let mut leaving = false;
                for letter in told.try_iter() {
                    match letter {
                        Letter::News(more) => news.push(more),
                        Letter::Leave => leaving = true,
                    }
                }
                if leaving {
                    break;
                }
                woke(R::KIND);
                reader.read(news);
            }
        };
        let thread = std::thread::Builder::new()
            .name(name.into())
            .stack_size(512 * 1024)
            .spawn(run)?;
        Ok(Courier {
            teller,
            thread: Some(thread),
        })
    }

    pub fn tell(&self, news: N) {
        self.teller.tell(news);
    }
}

impl<N> Drop for Courier<N> {
    fn drop(&mut self) {
        let _ = self.teller.0.send(Letter::Leave);
        if let Some(thread) = self.thread.take() {
            wait_for(thread);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sum(Sender<Vec<u32>>);

    impl Reader for Sum {
        type News = u32;
        const KIND: Woke = Woke::Media;

        fn pause(_: &u32) -> Duration {
            Duration::from_millis(60)
        }

        fn read(&mut self, news: Vec<u32>) {
            let _ = self.0.send(news);
        }
    }

    #[test]
    fn news_that_come_together_are_read_together() {
        let (tell, told) = channel();
        let courier = Courier::start(
            "test",
            move |_| Ok(Sum(tell)),
            Box::new(|error| panic!("{error}")),
        )
        .unwrap();
        (0..3).for_each(|number| courier.tell(number));
        assert_eq!(
            told.recv_timeout(Duration::from_secs(5)).unwrap(),
            [0, 1, 2]
        );
        drop(courier);
        assert!(told.recv_timeout(Duration::from_secs(5)).is_err());
    }
}
