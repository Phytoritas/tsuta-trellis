//! Only the current visit keeps messages. Late answers from an earlier visit are discarded.
use crate::{
    engine::Reply,
    screens::Screen,
    state::{Command, What},
    words::either,
};
use std::{collections::HashMap, sync::Arc};
use trellis_files::api::Picture;
use tsuta_shell::system::alerts::{Alert, Problem, Wish};
use tsuta_ui::icons::Icon;

#[derive(Default)]
pub struct Inbox {
    pub rows: Vec<Alert>,
    pub unread: bool,
    pub problem: Option<Problem>,
    pub cleared: bool,
    pub pending: Option<Wish>,
    pub(crate) visit: u64,
    pub(crate) again: bool,
    pub(crate) icons: HashMap<String, Option<Arc<Picture>>>,
    // Line icons in the example belong to invented programs.
    pub(crate) symbols: HashMap<String, Icon>,
}
impl Inbox {
    pub(crate) fn finish(&mut self, wish: Wish, result: Result<Vec<Alert>, Problem>, reply: &mut Reply) {
        self.pending = None;
        self.cleared = false;
        self.problem = result.as_ref().err().copied();
        match result {
            Ok(rows) => match wish {
                Wish::Read => {
                    self.rows = rows;
                    self.unread = false;
                }
                Wish::Clear => {
                    self.rows.clear();
                    self.cleared = true;
                }
                Wish::Open(key, _) | Wish::Remove(key) => {
                    self.rows.retain(|a| a.key != key);
                    if matches!(wish, Wish::Open(..)) {
                        reply.commands.push(Command::Close(Screen::Alerts))
                    }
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
            Err(Problem::Clear) => reply.say(either("알림을 모두 지우지 못했어요.", "Couldn’t clear all notifications.")),
        }
        reply.change(What::Alerts);
    }
}
