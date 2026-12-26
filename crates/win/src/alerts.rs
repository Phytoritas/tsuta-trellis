//! Only the current visit keeps messages. Late answers from an earlier visit are discarded.
use crate::{
    engine::Reply,
    screens::Screen,
    state::{Command, What},
    words::either,
};
use std::{collections::HashMap, sync::Arc};
use trellis_files::api::Picture;
use tsuta_shell::system::alerts::{Alert, Key, Problem, Wish, grouped};
use tsuta_ui::icons::Icon;

#[derive(Default)]
pub struct Inbox {
    pub rows: Vec<Alert>,
    pub unread: bool,
    pub problem: Option<Problem>,
    pub cleared: bool,
    pub pending: Option<Wish>,
    /// What each step cleared, the last one at the end. Windows still has these, so a step can be taken back.
    pub held: Vec<Vec<Alert>>,
    /// Windows was asked to forget these and has not answered yet.
    pub(crate) gone: Vec<Key>,
    pub(crate) visit: u64,
    pub(crate) again: bool,
    pub(crate) icons: HashMap<String, Option<Arc<Picture>>>,
    // Line icons in the example belong to invented programs.
    pub(crate) symbols: HashMap<String, Icon>,
}
impl Inbox {
    /// Takes them off the list at once, whatever Windows is busy with.
    pub(crate) fn dismiss(&mut self, keys: &[Key]) -> bool {
        let (step, stay) = std::mem::take(&mut self.rows).into_iter().partition::<Vec<_>, _>(|a| keys.contains(&a.key));
        self.rows = stay;
        if step.is_empty() {
            return false;
        }
        self.held.push(step);
        self.cleared = self.rows.is_empty();
        true
    }

    /// Takes the last step back.
    pub(crate) fn restore(&mut self) -> bool {
        let Some(step) = self.held.pop() else { return false };
        self.rows.extend(step);
        self.rows = grouped(std::mem::take(&mut self.rows));
        self.cleared = false;
        true
    }

    /// From here on nothing can be taken back. Returns what Windows has to forget.
    pub(crate) fn settle(&mut self) -> Vec<Key> {
        let keys: Vec<Key> = std::mem::take(&mut self.held).into_iter().flatten().map(|a| a.key).collect();
        self.gone.extend(&keys);
        keys
    }

    /// The program took it back itself.
    pub(crate) fn lost(&mut self, id: u32) {
        self.rows.retain(|a| a.key.id != id);
        self.held.iter_mut().for_each(|step| step.retain(|a| a.key.id != id));
        self.held.retain(|step| !step.is_empty());
    }

    pub(crate) fn dismissed(&mut self, keys: &[Key], refused: &[Key], reply: &mut Reply) {
        self.gone.retain(|key| !keys.contains(key));
        match refused.len() {
            0 => return,
            1 => reply.say(either("알림을 지우지 못했어요.", "Couldn’t dismiss the notification.")),
            n if crate::words::is_korean() => reply.say(&format!("알림 {n}개를 지우지 못했어요.")),
            n => reply.say(&format!("Couldn’t dismiss {n} notifications.")),
        }
        self.cleared = false;
    }

    pub(crate) fn finish(&mut self, wish: Wish, result: Result<Vec<Alert>, Problem>, reply: &mut Reply) {
        self.pending = None;
        self.problem = result.as_ref().err().copied();
        match result {
            Ok(mut rows) => match wish {
                Wish::Read => {
                    let held = |key: &Key| self.held.iter().flatten().any(|a| a.key == *key);
                    rows.retain(|a| !self.gone.contains(&a.key) && !held(&a.key));
                    self.cleared &= rows.is_empty();
                    self.rows = rows;
                    self.unread = false;
                }
                Wish::Open(key, _) => {
                    self.rows.retain(|a| a.key != key);
                    reply.commands.push(Command::Close(Screen::Alerts))
                }
            },
            Err(Problem::Unspecified | Problem::Access | Problem::Read) => {
                self.rows.clear();
                self.icons.clear();
            }
            Err(Problem::Remove) => {
                reply.say(either("알림을 지우지 못했어요.", "Couldn’t dismiss the notification."));
                self.again = true;
            }
            Err(Problem::Open) => reply.say(either("앱을 열지 못했어요.", "Couldn’t open the app.")),
        }
        reply.change(What::Alerts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_cleared_stays_away_until_windows_refuses_it() {
        let _turn = crate::words::speak(trellis_words::Language::Korean);
        let all: Vec<Alert> = (1..=4)
            .map(|id| Alert {
                key: Key { id, stamp: -i64::from(id) },
                app: "a".into(),
                name: String::new(),
                title: String::new(),
                body: String::new(),
            })
            .collect();
        let keys: Vec<Key> = all.iter().map(|a| a.key).collect();
        let (mut inbox, mut reply) = (Inbox::default(), Reply::default());
        let read = |inbox: &mut Inbox, reply: &mut Reply| {
            inbox.finish(Wish::Read, Ok(all.clone()), reply);
            inbox.rows.iter().map(|a| a.key.id).collect::<Vec<_>>()
        };
        assert_eq!(read(&mut inbox, &mut reply), [1, 2, 3, 4]);
        // One is on its way out of Windows and another can still be taken back when the list is read again.
        assert!(inbox.dismiss(&keys[..1]));
        assert_eq!(inbox.settle(), &keys[..1]);
        assert!(inbox.dismiss(&keys[1..2]) && !inbox.dismiss(&keys[1..2]));
        assert_eq!(read(&mut inbox, &mut reply), [3, 4]);
        assert!(inbox.restore() && !inbox.restore());
        assert_eq!(inbox.rows.iter().map(|a| a.key.id).collect::<Vec<_>>(), [2, 3, 4]);
        // The program itself took this one back, so there is nothing to undo.
        assert!(inbox.dismiss(&keys[3..]));
        inbox.lost(4);
        assert!(!inbox.restore());
        inbox.dismissed(&keys[..1], &keys[..1], &mut reply);
        assert_eq!(read(&mut inbox, &mut reply)[0], 1);
    }
}
