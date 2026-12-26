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

pub(super) fn switch_off(home: &Path, field: &str) -> Result<()> {
    let file = home.join(crate::settings::SETTINGS);
    if file.try_exists()? {
        let mut settings: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
        if settings[field] == true {
            settings[field] = false.into();
            save(&file, &settings)?;
        }
    }
    Ok(())
}
