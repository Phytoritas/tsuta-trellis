use super::Panel;
use crate::text::until_end;
use windows::Win32::{
    Devices::Display::*,
    Foundation::{ERROR_SUCCESS, HANDLE},
    Graphics::Gdi::HMONITOR,
};

pub(super) fn built_in(name: &str) -> bool {
    let (mut count, mut modes) = (0, 0);
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut count, &mut modes)
            != ERROR_SUCCESS
        {
            return false;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); count as usize];
        let mut data = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut count,
            paths.as_mut_ptr(),
            &mut modes,
            data.as_mut_ptr(),
            None,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        paths.iter().take(count as usize).any(|p| {
            let target = p.targetInfo;
            if !matches!(
                target.outputTechnology,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                    | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
            ) {
                return false;
            }
            let mut about = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            about.header.size = size_of_val(&about) as u32;
            about.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            about.header.adapterId = target.adapterId;
            about.header.id = target.id;
            DisplayConfigGetDeviceInfo(&mut about.header) == 0
                && until_end(&about.monitorDevicePath).eq_ignore_ascii_case(name)
        })
    }
}

pub(super) fn physical(handle: isize) -> Vec<External> {
    let handle = HMONITOR(handle as *mut _);
    let mut count = 0;
    unsafe {
        if GetNumberOfPhysicalMonitorsFromHMONITOR(handle, &mut count).is_err() || count == 0 {
            return vec![];
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(handle, &mut monitors).is_err() {
            return vec![];
        }
        monitors
            .into_iter()
            .map(|m| External {
                handle: m.hPhysicalMonitor.0 as isize,
                range: None,
            })
            .collect()
    }
}

pub(super) struct External {
    handle: isize,
    range: Option<Range>,
}
impl Drop for External {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyPhysicalMonitor(self.handle());
        }
    }
}
impl External {
    fn handle(&self) -> HANDLE {
        HANDLE(self.handle as *mut _)
    }
}

#[derive(Clone, Copy)]
struct Range {
    min: u32,
    max: u32,
}
impl Range {
    fn percent(self, value: u32) -> Option<u8> {
        if self.min >= self.max || !(self.min..=self.max).contains(&value) {
            return None;
        }
        let span = u64::from(self.max - self.min);
        Some(((100 * u64::from(value - self.min) + span / 2) / span) as u8)
    }
    fn raw(self, percent: u8) -> u32 {
        self.min
            + ((u64::from(percent.min(100)) * u64::from(self.max - self.min) + 50) / 100) as u32
    }
}

impl Panel for External {
    fn read(&mut self) -> Option<u8> {
        self.range = None;
        let (mut min, mut value, mut max) = (0, 0, 0);
        if unsafe { GetMonitorBrightness(self.handle(), &mut min, &mut value, &mut max) } == 0 {
            return None;
        }
        let range = Range { min, max };
        let value = range.percent(value)?;
        self.range = Some(range);
        Some(value)
    }
    fn set(&mut self, percent: u8) -> Option<u8> {
        if self.range.is_none() {
            self.read()?;
        }
        let range = self.range?;
        let value = range.raw(percent);
        if unsafe { SetMonitorBrightness(self.handle(), value) } != 0 {
            range.percent(value)
        } else {
            self.range = None;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonzero_origins_coarse_steps_and_broken_ranges() {
        let range = Range { min: 10, max: 30 };
        assert_eq!((range.raw(0), range.raw(60), range.raw(100)), (10, 22, 30));
        assert_eq!(range.percent(range.raw(62)), Some(60));
        assert_eq!(range.percent(9), None);
        assert_eq!(Range { min: 10, max: 10 }.percent(10), None);
        let large = Range {
            min: 1,
            max: u32::MAX,
        };
        assert_eq!(large.percent(large.raw(100)), Some(100));
    }
}
