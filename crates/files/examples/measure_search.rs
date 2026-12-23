//! Measure full traversal for an empty query and an unlikely name.
use std::{
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use trellis_files::{Files, api::*};
fn main() {
    let (tx, rx) = mpsc::channel();
    let files = Files::start(move |event| {
        if let FilesEvent::Search {
            found,
            complete,
            folders_read,
            ..
        } = event
        {
            let _ = tx.send((found.len(), complete, folders_read));
        }
    });
    for path in std::env::args_os().skip(1) {
        for query in [
            "",
            "trellis-unlikely-name-928362",
            "trellis-unlikely-name-928362",
        ] {
            let start = Instant::now();
            files.search(Path::new(&path), query, true);
            let mut total = 0;
            loop {
                let (count, done, folders) = rx.recv_timeout(Duration::from_secs(60)).unwrap();
                total += count;
                if done {
                    println!(
                        "folders={folders} matched={total} elapsed={:?}",
                        start.elapsed()
                    );
                    break;
                }
            }
        }
    }
}
