//! Choices that change Windows. Keep the original before making the first change.

use serde::Serialize;
use std::fs;
use std::io::Write;
use std::path::Path;

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) fn save(file: &Path, value: &impl Serialize) -> Result<()> {
    let fresh = file.with_extension("new");
    let mut out = fs::File::create(&fresh)?;
    out.write_all(&serde_json::to_vec_pretty(value)?)?;
    out.sync_all()?;
    drop(out);
    fs::rename(fresh, file)?;
    Ok(())
}

pub(super) fn allowed(real: bool) -> bool {
    real && std::env::var_os("TSUTA_HOME").is_none()
}

/// Changes a choice in the file while the program does not run. One that was never made stays out of it.
pub(super) fn write_setting(home: &Path, field: &str, value: serde_json::Value) -> Result<()> {
    let file = home.join(crate::settings::SETTINGS);
    if file.try_exists()? {
        let mut settings: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
        if settings.get(field).is_some_and(|now| *now != value) {
            settings[field] = value;
            save(&file, &settings)?;
        }
    }
    Ok(())
}

pub(super) fn switch_off(home: &Path, field: &str) -> Result<()> {
    write_setting(home, field, false.into())
}
