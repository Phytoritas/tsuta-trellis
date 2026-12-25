//! Asks the Explorer library in a process of its own. The library brings a dozen others along and keeps megabytes for
//! good, and all of that goes when the helper ends, a few seconds after the last question.

use super::borrowed::pins_of_taskbar;
use super::looks::look;
use super::recent::{Recent, recent_of};
use super::{Look, Pin, Program};
use crate::pump::Apartment;
use crate::{Picture, WindowId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const WORD: &str = "--tsuta-looks";
/// The largest icon anybody asks for is far below this.
const MOST: usize = 1024 * 1024 * 4;

/// Whether this program answers as a helper when it is started with the word.
static CAN_HELP: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize)]
struct Asked {
    path: Option<PathBuf>,
    app_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
enum Question {
    Look {
        program: Asked,
        window: Option<isize>,
        side: u32,
    },
    Recent(Asked),
    Pins,
}

/// The pixels follow behind the line.
#[derive(Serialize, Deserialize)]
struct Seen {
    name: String,
    icon: Option<(u32, u32)>,
}

impl Asked {
    fn of(program: &Program) -> Asked {
        Asked {
            path: program.path.clone(),
            app_id: program.app_id.clone(),
        }
    }

    fn program(self) -> Program {
        Program::new(self.path, self.app_id)
    }
}

/// Answers questions when this process was started as a helper, and returns true at the end. Belongs at the very
/// beginning of a program. Without it the questions are answered in the program itself.
pub fn serve_looks() -> bool {
    if std::env::args_os().nth(1).is_none_or(|word| word != WORD) {
        CAN_HELP.store(true, Ordering::Relaxed);
        return false;
    }
    let _apartment = Apartment::single();
    let mut to = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Some(question) = line.ok().and_then(|line| serde_json::from_str(&line).ok()) else {
            break;
        };
        let told = match question {
            Question::Look {
                program,
                window,
                side,
            } => {
                let window = window.map(|window| WindowId(window).handle());
                let look = look(&program.program(), window, side);
                let icon = look.icon.as_ref().map(|icon| (icon.width, icon.height));
                let seen = Seen {
                    name: look.name,
                    icon,
                };
                let pixels = look.icon.as_ref().map_or(&[][..], |icon| &icon.pixels);
                tell(&mut to, &seen, pixels)
            }
            Question::Recent(program) => tell(&mut to, &recent_of(&program.program()), &[]),
            Question::Pins => tell(&mut to, &pins_of_taskbar(), &[]),
        };
        if told.is_err() {
            break;
        }
    }
    true
}

fn tell(to: &mut impl Write, answer: &impl Serialize, pixels: &[u8]) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(answer)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.write_all(pixels)?;
    to.flush()
}

struct Helper {
    process: Child,
    /// Closed first, which ends the helper.
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
}

impl Helper {
    fn start() -> std::io::Result<Helper> {
        let mut process = Command::new(std::env::current_exe()?)
            .arg(WORD)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()?;
        let missing = || std::io::Error::from(std::io::ErrorKind::BrokenPipe);
        let from = BufReader::new(process.stdout.take().ok_or_else(missing)?);
        Ok(Helper {
            to: process.stdin.take(),
            process,
            from,
        })
    }

    fn ask<T: DeserializeOwned>(&mut self, question: &Question) -> std::io::Result<T> {
        let mut line = serde_json::to_vec(question)?;
        line.push(b'\n');
        let to = self.to.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
        to.write_all(&line)?;
        let mut answer = String::new();
        self.from.read_line(&mut answer)?;
        Ok(serde_json::from_str(&answer)?)
    }

    fn pixels(&mut self, (width, height): (u32, u32)) -> std::io::Result<Picture> {
        let length = width as usize * height as usize * 4;
        if length > MOST {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let mut pixels = vec![0; length];
        self.from.read_exact(&mut pixels)?;
        Ok(Picture {
            width,
            height,
            pixels: pixels.into(),
        })
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.to = None;
        // An icon handler of another program may hang in there. Nobody waits for it.
        for _ in 0..50 {
            if !matches!(self.process.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = self.process.kill();
    }
}

thread_local! {
    /// Ends with the worker that asks.
    static HELPER: RefCell<Option<Helper>> = const { RefCell::new(None) };
}

/// Asks the helper, which is started again when it broke down over an earlier question.
fn ask<T>(work: impl Fn(&mut Helper) -> std::io::Result<T>) -> Option<T> {
    if !CAN_HELP.load(Ordering::Relaxed) {
        return None;
    }
    HELPER.with_borrow_mut(|kept| {
        for _ in 0..2 {
            if kept.is_none() {
                *kept = Helper::start().ok();
            }
            match work(kept.as_mut()?) {
                Ok(answer) => return Some(answer),
                Err(_) => *kept = None,
            }
        }
        None
    })
}

pub(super) fn look_of(program: &Program, window: Option<WindowId>, side: u32) -> Look {
    let question = Question::Look {
        program: Asked::of(program),
        window: window.map(|window| window.0),
        side,
    };
    let answer = ask(|helper| {
        let seen: Seen = helper.ask(&question)?;
        let icon = seen.icon.map(|size| helper.pixels(size)).transpose()?;
        Ok(Look {
            name: seen.name,
            icon,
        })
    });
    answer.unwrap_or_else(|| look(program, window.map(WindowId::handle), side))
}

pub(super) fn recent_files(program: &Program) -> Vec<Recent> {
    let question = Question::Recent(Asked::of(program));
    ask(|helper| helper.ask(&question)).unwrap_or_else(|| recent_of(program))
}

pub(super) fn taskbar_pins() -> Vec<Pin> {
    ask(|helper| helper.ask(&Question::Pins)).unwrap_or_else(pins_of_taskbar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_a_line_and_the_pixels() {
        let mut told = Vec::new();
        let seen = Seen {
            name: "메모장\n".into(),
            icon: Some((1, 1)),
        };
        tell(&mut told, &seen, &[1, 2, 3, 4]).unwrap();
        let end = told.iter().position(|byte| *byte == b'\n').unwrap();
        let read: Seen = serde_json::from_slice(&told[..end]).unwrap();
        assert_eq!((read.name, read.icon), (seen.name, seen.icon));
        assert_eq!(told[end + 1..], [1, 2, 3, 4]);
    }

    #[test]
    fn without_a_helper_the_program_answers_itself() {
        let _com = Apartment::single();
        let notepad = Program::new(Some(r"C:\Windows\System32\cmd.exe".into()), None);
        let look = look_of(&notepad, None, 32);
        assert!(!look.name.is_empty());
        assert_eq!(
            look.icon.map(|icon| (icon.width, icon.height)),
            Some((32, 32))
        );
    }
}
