//! Whether Windows holds notifications back right now.

use crate::counts::Woke;
use crate::courier::{Courier, Reader, Teller};
use crate::{Event, Sink, Trouble};
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::*;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::core::Result;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quiet {
    #[default]
    Off,
    /// Only what the user marked as important comes through.
    Priority,
    /// Only alarms come through.
    Alarms,
}

pub struct QuietHours {
    _courier: Courier<()>,
}

impl QuietHours {
    pub(crate) fn start(sink: Sink, trouble: Trouble) -> std::io::Result<QuietHours> {
        let courier = Courier::start("quiet", |teller| Listener::new(sink, teller), trouble)?;
        Ok(QuietHours { _courier: courier })
    }
}

/// A full screen game, film or talk is running. Asked when a message is about to appear.
pub fn is_busy() -> bool {
    let state = unsafe { SHQueryUserNotificationState() };
    state.is_ok_and(|state| {
        matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        )
    })
}

struct Listener {
    sink: Sink,
    manager: ToastNotificationManagerForUser,
    token: i64,
    state: Option<Quiet>,
}

impl Listener {
    fn new(sink: Sink, teller: Teller<()>) -> Result<Listener> {
        let manager = ToastNotificationManager::GetDefault()?;
        let own = teller.clone();
        let token = manager.NotificationModeChanged(&TypedEventHandler::new(move |_, _| {
            own.tell(());
            Ok(())
        }))?;
        teller.tell(());
        Ok(Listener {
            sink,
            manager,
            token,
            state: None,
        })
    }
}

impl Reader for Listener {
    type News = ();
    const KIND: Woke = Woke::Quiet;

    fn read(&mut self, _: Vec<()>) {
        let state = match self.manager.NotificationMode() {
            Ok(ToastNotificationMode::PriorityOnly) => Quiet::Priority,
            Ok(ToastNotificationMode::AlarmsOnly) => Quiet::Alarms,
            _ => Quiet::Off,
        };
        if self.state != Some(state) {
            self.state = Some(state);
            (self.sink)(Event::Quiet(state));
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.manager.RemoveNotificationModeChanged(self.token);
    }
}
