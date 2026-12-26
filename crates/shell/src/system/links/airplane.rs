//! A radio may already be off. Only restore the ones this switch actually turned off.
use super::{Links, Problem, Target};
use crate::store;
use std::path::PathBuf;
use windows::Devices::{
    Enumeration::DeviceInformation,
    Radios::{Radio, RadioAccessStatus, RadioState},
};
use windows::core::{HSTRING, Result};

pub(super) struct Airplane {
    file: PathBuf,
    loaded: bool,
    restore: Option<Vec<HSTRING>>,
}

fn change(radio: &Radio, to: RadioState) -> bool {
    radio.State().ok() == Some(to)
        || radio.SetStateAsync(to).and_then(|a| a.join()).ok() == Some(RadioAccessStatus::Allowed)
}

fn turn_off<T>(
    radios: Vec<(HSTRING, T, RadioState)>,
    mut disable: impl FnMut(T) -> bool,
) -> std::result::Result<Vec<HSTRING>, Vec<HSTRING>> {
    let mut changed = vec![];
    let mut available = false;
    for (id, radio, state) in radios {
        if state == RadioState::Disabled {
            continue;
        }
        available = true;
        if state == RadioState::Off {
            continue;
        }
        if state != RadioState::On || !disable(radio) {
            return Err(changed);
        }
        changed.push(id);
    }
    if available { Ok(changed) } else { Err(changed) }
}

impl Airplane {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            loaded: false,
            restore: None,
        }
    }
    fn load(&mut self) {
        if !self.loaded {
            self.restore = store::load::<Vec<String>>(&self.file)
                .map(|ids| ids.into_iter().map(HSTRING::from).collect());
            self.loaded = true;
        }
    }
    fn save(&self, ids: Option<&[HSTRING]>) -> bool {
        let saved = ids.map(|ids| ids.iter().map(HSTRING::to_string_lossy).collect::<Vec<_>>());
        store::save(&self.file, &saved).is_ok()
    }
    pub fn snapshot(&mut self, state: &mut Links) {
        self.load();
        state.airplane = if self.restore.is_some() {
            Some(true)
        } else {
            Radio::GetRadiosAsync()
                .and_then(|a| a.join())
                .ok()
                .filter(|all| {
                    all.into_iter()
                        .any(|r| matches!(r.State(), Ok(RadioState::On | RadioState::Off)))
                })
                .map(|_| false)
        };
    }

    fn switch(&mut self, on: bool) -> Result<bool> {
        self.load();
        if self.restore.is_some() == on {
            return Ok(true);
        }
        if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
            return Ok(false);
        }
        if on {
            let devices =
                DeviceInformation::FindAllAsyncAqsFilter(&Radio::GetDeviceSelector()?)?.join()?;
            let mut radios = Vec::new();
            for device in devices {
                let id = device.Id()?;
                let radio = Radio::FromIdAsync(&id)?.join()?;
                let state = radio.State()?;
                radios.push((id, radio, state));
            }
            // Save before the first change, so even a restart can undo this flight.
            let planned: Vec<_> = radios
                .iter()
                .filter(|(_, _, s)| *s == RadioState::On)
                .map(|(id, _, _)| id.clone())
                .collect();
            if !self.save(Some(&planned)) {
                return Ok(false);
            }
            match turn_off(radios, |radio| change(&radio, RadioState::Off)) {
                Ok(ids) => self.restore = Some(ids),
                Err(changed) => {
                    // A policy can reject just one adapter. Undo the others or keep them for retry.
                    self.restore = Some(changed);
                    self.restore_radios();
                    self.save(self.restore.as_deref());
                    return Ok(false);
                }
            }
        } else {
            self.restore_radios();
            if !self.save(self.restore.as_deref()) {
                return Ok(false);
            }
        }
        Ok(self.restore.is_some() == on)
    }

    fn restore_radios(&mut self) {
        if let Some(saved) = &mut self.restore {
            saved.retain(|id| {
                !Radio::FromIdAsync(id)
                    .and_then(|a| a.join())
                    .is_ok_and(|radio| change(&radio, RadioState::On))
            });
            if saved.is_empty() {
                self.restore = None;
            }
        }
    }

    pub fn act(&mut self, on: bool, state: &mut Links) {
        state.problem = None;
        if !self.switch(on).unwrap_or(false) {
            state.problem = Some((Target::Airplane, Problem::Radio));
        }
        self.snapshot(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_remembers_only_the_radios_needed_to_undo() {
        let folder = store::TestFolder::new("radio-recovery");
        let file = folder.0.join("radios.json");
        let initial = Airplane::new(file.clone());
        assert!(initial.save(Some(&[HSTRING::from("one")])));
        let mut reopened = Airplane::new(file.clone());
        reopened.load();
        assert_eq!(reopened.restore, Some(vec![HSTRING::from("one")]));
        assert!(reopened.save(None));
        let mut reset = Airplane::new(file);
        reset.load();
        assert!(reset.restore.is_none());
    }

    #[test]
    fn a_denial_only_rolls_back_radios_actually_changed() {
        let devices = [
            RadioState::Off,
            RadioState::On,
            RadioState::Disabled,
            RadioState::On,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, state)| (HSTRING::from(i.to_string()), i, state))
        .collect();
        let mut called = vec![];
        let changed = turn_off(devices, |i| {
            called.push(i);
            i != 3
        })
        .unwrap_err();
        assert_eq!(called, [1, 3]);
        assert_eq!(changed, [HSTRING::from("1")]);
        assert!(turn_off::<()>(vec![], |_| true).is_err());
    }
}
