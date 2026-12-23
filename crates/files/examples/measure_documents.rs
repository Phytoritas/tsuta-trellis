//! Exercise the same helper process and event sequence used by the window.
//! Set TRELLIS_CAPTURE to an existing scratch directory to keep raw BGRA pages.
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};
use trellis_files::{Files, api::*};
fn capture(index: usize, page: u32, pic: &Picture) {
    if let Some(dir) = env::var_os("TRELLIS_CAPTURE") {
        let p =
            PathBuf::from(dir).join(format!("{index}-{page}-{}-{}.bgra", pic.width, pic.height));
        let mut file = fs::File::create_new(p).unwrap();
        std::io::Write::write_all(&mut file, &pic.pixels).unwrap();
    }
}
fn main() {
    if trellis_files::serve_pages() {
        return;
    }
    let (tx, rx) = mpsc::channel();
    let files = Files::start(move |event| {
        let _ = tx.send((event, Instant::now()));
    });
    for (idx, path) in env::args_os().skip(1).enumerate() {
        let path = Path::new(&path);
        let start = Instant::now();
        let wanted = files.preview(path, 1200);
        let mut sent = 0;
        let mut ready = 0;
        let mut done = false;
        let mut draw = start;
        print!(
            "{idx} {} ",
            path.extension().unwrap_or_default().to_string_lossy()
        );
        loop {
            let Ok((event, t)) = rx.recv_timeout(Duration::from_secs(12)) else {
                print!("timeout");
                break;
            };
            let ms = (t - start).as_secs_f64() * 1000.;
            match event {
                FilesEvent::Preview { id, preview } if id == wanted => match preview.body {
                    PreviewBody::Loading => print!("load={ms:.1} "),
                    PreviewBody::Pages(pages) => {
                        if sent == 0 {
                            print!("first_size={ms:.1} ")
                        }
                        if pages.complete {
                            print!("pages={}@{ms:.1} ", pages.sizes.len());
                            done = true
                        }
                        let n = pages.sizes.len().min(2) as u32;
                        if n > sent {
                            if sent == 0 {
                                draw = Instant::now()
                            }
                            files.show_pages(
                                id,
                                (0..n).map(|page| PageKey { page, width: 1200 }).collect(),
                            );
                            sent = n;
                        }
                    }
                    PreviewBody::Tables(t) => {
                        print!(
                            "sheets={} rows={}@{ms:.1}",
                            t.len(),
                            t.iter().map(|s| s.rows.len()).sum::<usize>()
                        );
                        break;
                    }
                    PreviewBody::Text { text, .. } => {
                        print!("text={}@{ms:.1}", text.len());
                        break;
                    }
                    PreviewBody::Picture(pic) => {
                        print!("picture={}x{}@{ms:.1}", pic.width, pic.height);
                        capture(idx, 0, &pic);
                        break;
                    }
                    PreviewBody::Message(reason) => {
                        print!("error {reason}");
                        break;
                    }
                    _ => {
                        print!("no document");
                        break;
                    }
                },
                FilesEvent::Page { id, key, picture } if id == wanted => {
                    let elapsed = t.saturating_duration_since(draw).as_secs_f64() * 1000.;
                    let Some(pic) = picture else {
                        print!("page failed");
                        break;
                    };
                    print!(
                        "p{}={}x{}@{ms:.1}(draw={elapsed:.1}) ",
                        key.page, pic.width, pic.height
                    );
                    draw = t;
                    ready += 1;
                    capture(idx, key.page, &pic);
                }
                _ => continue,
            }
            if done && ready >= sent {
                break;
            }
        }
        println!();
    }
    files.rest(true);
}
