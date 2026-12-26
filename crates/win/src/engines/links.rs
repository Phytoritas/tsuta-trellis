use super::{Engines, Reply, State, personal, w, words::either};
use tsuta_shell::system::links::{Links, Page, Problem, Target, Wish};

impl Engines {
    pub(super) fn link(&self, state: &State, wish: Wish, reply: &mut Reply) {
        let real = state.starts.is_some() && personal::allowed(self.keeps_room);
        if !real && !matches!(wish, Wish::Open(_) | Wish::Clients | Wish::Timeout(_)) {
            reply.say(either("체험 중에는 설정을 바꿀 수 없어요", "Settings stay unchanged in a trial"));
            return;
        }
        match wish {
            Wish::Settings(page) => self.open_address(match page {
                Page::Night => w!("ms-settings:nightlight"),
                Page::Display => w!("ms-settings:display"),
                Page::Energy => w!("ms-settings:powersleep"),
            }),
            _ => self.shell.link(wish),
        }
    }

    pub(super) fn link_result(&self, state: &State, next: &Links, reply: &mut Reply) {
        if state.links.problem == next.problem {
            return;
        }
        match next.problem {
            Some((_, Problem::VpnSignIn)) if state.starts.is_some() && personal::allowed(self.keeps_room) => {
                self.open_address(w!("ms-settings:network-vpn"));
            }
            Some((Target::Brightness, _)) => reply.say(either("화면 밝기를 바꿀 수 없어요", "Couldn’t change brightness")),
            Some((Target::Airplane, _)) => reply.say(either("무선 장치 상태를 바꿀 수 없어요", "Couldn’t switch the radios")),
            _ => {}
        }
    }
}
