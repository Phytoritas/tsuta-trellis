//! The colour pickers of Windows. Each has its own original and its own last write.

use super::super::personal::{Result, save};
use super::Theme;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, w};

pub(super) const FILE: &str = "windows-colours.json";
const PERSONAL: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const DWM: &str = r"Software\Microsoft\Windows\DWM";
const ACCENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Field {
    AppsUseLightTheme,
    SystemUsesLightTheme,
    EnableTransparency,
    AutoColorization,
    ColorPrevalence,
    AccentColor,
    ColorizationColor,
    ColorizationAfterglow,
    AccentColorMenu,
    StartColorMenu,
    AccentPalette,
}

use Field::*;

const ALL: [Field; 11] = [
    AppsUseLightTheme,
    SystemUsesLightTheme,
    EnableTransparency,
    AutoColorization,
    ColorPrevalence,
    AccentColor,
    ColorizationColor,
    ColorizationAfterglow,
    AccentColorMenu,
    StartColorMenu,
    AccentPalette,
];

impl Field {
    fn key(self) -> HSTRING {
        match self {
            AppsUseLightTheme | SystemUsesLightTheme | EnableTransparency => PERSONAL,
            AutoColorization => r"Control Panel\Desktop",
            AccentColorMenu | StartColorMenu | AccentPalette => ACCENT,
            _ => DWM,
        }
        .into()
    }

    fn name(self) -> HSTRING {
        format!("{self:?}").into()
    }

    fn wanted(self, theme: Theme, original: &Option<Value>) -> Option<Value> {
        let shades = theme.shades();
        let accent = shades[3];
        let argb = |colour: u32| 0xc4000000 | (colour.swap_bytes() >> 8);
        Some(Value::Number(match self {
            // In Follow mode this picker is the input, even when we just left a fixed theme.
            AppsUseLightTheme if theme.follow => return original.clone(),
            AppsUseLightTheme | SystemUsesLightTheme => u32::from(!theme.dark),
            EnableTransparency | ColorPrevalence => 1,
            AutoColorization => 0,
            AccentColorMenu => 0xff000000 | accent,
            StartColorMenu => 0xff000000 | shades[4],
            AccentColor => 0xff000000 | theme.frames().front.caption,
            ColorizationColor | ColorizationAfterglow => argb(accent),
            AccentPalette => {
                let mut bytes = [0; 32];
                // The eighth slot does not belong to the seven WinUI accent shades.
                if let Some(Value::Palette(before)) = original {
                    bytes[28..].copy_from_slice(&before[28..]);
                }
                for (chunk, colour) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(shades) {
                    chunk.copy_from_slice(&colour.to_le_bytes());
                }
                return Some(Value::Palette(bytes));
            }
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Value {
    Number(u32),
    Palette([u8; 32]),
}

trait Registry {
    fn read(&self, field: Field) -> Result<Option<Value>>;
    fn write(&mut self, field: Field, value: &Option<Value>) -> Result<()>;
    fn announce(&self);
}

struct Windows;

impl Registry for Windows {
    fn read(&self, field: Field) -> Result<Option<Value>> {
        let mut bytes = [0u8; 32];
        let mut size = bytes.len() as u32;
        let mut kind = REG_VALUE_TYPE::default();
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &field.key(),
                &field.name(),
                RRF_RT_ANY | RRF_NOEXPAND,
                Some(&mut kind),
                Some(bytes.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if read == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        read.ok()?;
        match (kind, size) {
            (REG_DWORD, 4) => Ok(Some(Value::Number(u32::from_le_bytes(bytes[..4].try_into()?)))),
            (REG_BINARY, 32) => Ok(Some(Value::Palette(bytes))),
            _ => Err("unexpected Windows colour format".into()),
        }
    }

    fn write(&mut self, field: Field, value: &Option<Value>) -> Result<()> {
        let (key, name) = (field.key(), field.name());
        let wrote = unsafe {
            match value {
                Some(Value::Number(number)) => {
                    RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_DWORD.0, Some((number as *const u32).cast()), 4)
                }
                Some(Value::Palette(bytes)) => {
                    RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_BINARY.0, Some(bytes.as_ptr().cast()), 32)
                }
                None => RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name),
            }
        };
        if !(value.is_none() && wrote == ERROR_FILE_NOT_FOUND) {
            wrote.ok()?;
        }
        Ok(())
    }

    fn announce(&self) {
        // This runs on the errands thread. WM_SETTINGCHANGE carries a pointer and needs a synchronous send.
        let name = w!("ImmersiveColorSet");
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(name.as_ptr() as isize),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                80,
                None,
            );
            let (mut colour, mut opaque) = (0, BOOL::default());
            let known = DwmGetColorizationColor(&mut colour, &mut opaque).is_ok();
            if let Ok(Some(Value::Number(current))) = self.read(ColorizationColor) {
                colour = current;
            } else if !known {
                return;
            }
            let _ = SendNotifyMessageW(
                HWND_BROADCAST,
                WM_DWMCOLORIZATIONCOLORCHANGED,
                WPARAM(colour as usize),
                LPARAM(opaque.0 as isize),
            );
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Entry {
    original: Option<Value>,
    last: Option<Value>,
    // During a change either the old or the new value may already be on the disk.
    previous: Option<Value>,
    changing: bool,
    // Another program or the user made a choice. Leave this picker alone from now on.
    released: bool,
}

impl Entry {
    fn ours(&self, current: &Option<Value>) -> bool {
        !self.released && (current == &self.last || self.changing && current == &self.previous)
    }
}

type Record = BTreeMap<Field, Entry>;

fn change(registry: &mut impl Registry, file: &Path, theme: Option<Theme>) -> Result<()> {
    let mut record: Record = if file.try_exists()? { serde_json::from_slice(&fs::read(file)?)? } else { Record::new() };
    let Some(theme) = theme else {
        if !record.is_empty() {
            restore(registry, file, &mut record)?;
        }
        return Ok(());
    };
    for field in ALL {
        let current = registry.read(field)?;
        let entry = record.entry(field).or_insert_with(|| Entry {
            original: current.clone(),
            last: current.clone(),
            previous: None,
            changing: false,
            released: false,
        });
        if !entry.ours(&current) {
            if field == AppsUseLightTheme && theme.follow {
                // A new input to Follow is the choice to give back after the next fixed theme.
                entry.original = current.clone();
                entry.last = current;
                entry.released = false;
                entry.changing = false;
            } else {
                entry.released = true;
            }
            continue;
        }
        let wanted = field.wanted(theme, &entry.original);
        entry.changing = current != wanted;
        entry.previous = current;
        entry.last = wanted;
    }
    save(file, &record)?;
    let mut changed = false;
    for (&field, entry) in &mut record {
        if entry.changing && !entry.released {
            // The user may have picked a colour while the journal was being written.
            if registry.read(field)? == entry.previous {
                registry.write(field, &entry.last)?;
                changed = true;
            } else {
                entry.released = true;
            }
        }
        entry.changing = false;
        entry.previous = None;
    }
    save(file, &record)?;
    if changed {
        registry.announce();
    }
    Ok(())
}

fn restore(registry: &mut impl Registry, file: &Path, record: &mut Record) -> Result<()> {
    let mut failed = None;
    let mut changed = false;
    // The program can end between two writes here. The next start then finds either value and knows both as its own.
    for (&field, entry) in &mut *record {
        if let Ok(current) = registry.read(field)
            && entry.ours(&current)
        {
            entry.previous = current;
            entry.last = entry.original.clone();
            entry.changing = true;
        }
    }
    save(file, record)?;
    for (&field, entry) in &*record {
        let result = registry.read(field).and_then(|current| {
            if entry.ours(&current) && current != entry.original {
                registry.write(field, &entry.original)?;
                changed = true;
            }
            Ok(())
        });
        if let Err(error) = result {
            failed = Some(error);
        }
    }
    // Windows may need seconds to tell everybody. The record has to be gone before that.
    let done = match failed {
        Some(error) => Err(error),
        None => fs::remove_file(file).map_err(Into::into),
    };
    if changed {
        registry.announce();
    }
    done
}

pub(super) fn sync(home: &Path, theme: Option<Theme>) -> Result<()> {
    change(&mut Windows, &home.join(FILE), theme)
}

pub(super) fn show() -> Result<()> {
    for field in ALL {
        println!("{field:?}  {:02X?}", Windows.read(field)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
