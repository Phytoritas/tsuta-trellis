//! StartupTask only controls tasks of the caller's own package. Read the
//! registered tasks and leave changes to Windows Settings.
use super::*;
use std::collections::HashMap;
use windows::ApplicationModel::{Package, StartupTaskState};
use windows::Data::Xml::Dom::{IXmlNode, XmlDocument};
use windows::Management::Deployment::PackageManager;

pub(super) const DATA: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

#[derive(Default)]
pub(super) struct Packages(HashMap<String, Vec<Entry>>);

impl Packages {
    pub(super) fn append(
        &mut self,
        entries: &mut Vec<Entry>,
        closed: &impl Fn() -> bool,
    ) -> Result<()> {
        let all = PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())?;
        for package in all {
            if closed() {
                break;
            }
            let Ok(full) = package.Id().and_then(|id| id.FullName()) else {
                continue;
            };
            let tasks = self
                .0
                .entry(full.to_string_lossy())
                .or_insert_with(|| manifest(&package).unwrap_or_default());
            for task in tasks {
                let key = HSTRING::from(format!(r"{DATA}\{}", task.key.name));
                let mut value = 0u32;
                let mut size = 4;
                let result = unsafe {
                    RegGetValueW(
                        HKEY_CURRENT_USER,
                        &key,
                        windows::core::w!("State"),
                        RRF_RT_REG_DWORD,
                        None,
                        Some((&raw mut value).cast()),
                        Some(&mut size),
                    )
                };
                task.on = result.is_ok()
                    && matches!(
                        StartupTaskState(value as i32),
                        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
                    );
                entries.push(task.clone());
            }
        }
        Ok(())
    }
}

fn attribute(node: &IXmlNode, name: &str) -> Result<String> {
    Ok(node
        .Attributes()?
        .GetNamedItem(&HSTRING::from(name))?
        .InnerText()?
        .to_string_lossy())
}

fn manifest(package: &Package) -> Result<Vec<Entry>> {
    let mut entries = vec![];
    if package.IsFramework()? || package.IsResourcePackage()? || package.IsBundle()? {
        return Ok(entries);
    }
    let path = PathBuf::from(package.InstalledPath()?.to_os_string()).join("AppxManifest.xml");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(entries);
    };
    if !text.contains("windows.startupTask") {
        return Ok(entries);
    }
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(text.trim_start_matches('\u{feff}')))?;
    let family = package.Id()?.FamilyName()?.to_string_lossy();
    let query = "//*[@Category='windows.startupTask']/*[local-name()='StartupTask']";
    for node in xml.SelectNodes(&HSTRING::from(query))? {
        let Ok(task) = attribute(&node, "TaskId") else {
            continue;
        };
        let app =
            node.SelectSingleNode(&HSTRING::from("ancestor::*[local-name()='Application'][1]"))?;
        let app_id = format!("{family}!{}", attribute(&app, "Id")?);
        let label = attribute(&node, "DisplayName")
            .ok()
            .filter(|s| !s.is_empty() && !s.starts_with("ms-resource:"))
            .or_else(|| package.DisplayName().ok().map(|s| s.to_string_lossy()))
            .unwrap_or_else(|| task.clone());
        let key = Key {
            source: Source::Package,
            machine: false,
            name: format!(r"{family}\{task}"),
        };
        entries.push(Entry {
            key,
            label,
            program: Arc::new(Program::new(None, Some(app_id))),
            on: false,
            settings: true,
        });
    }
    Ok(entries)
}
