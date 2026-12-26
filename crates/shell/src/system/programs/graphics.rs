//! One PDH query for all engines. Some drivers take longer than the entire
//! measuring budget to answer. Keep the global ring alone in that case.
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::System::Performance::*;
use windows::core::{PCWSTR, w};

pub(super) type Engines = HashMap<u32, Vec<(String, f32)>>;

#[derive(Default)]
pub(super) struct Graphics {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    data: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
    slow: bool,
}

impl Graphics {
    pub fn begin() -> Option<Self> {
        let mut g = Self::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut g.query) } != 0 {
            return None;
        }
        let path = w!(r"\GPU Engine(*)\Utilization Percentage");
        if unsafe { PdhAddEnglishCounterW(g.query, path, 0, &mut g.counter) } != 0
            || unsafe { PdhCollectQueryData(g.query) } != 0
        {
            return None;
        }
        Some(g)
    }

    pub fn read(&mut self) -> Option<Engines> {
        let start = Instant::now();
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let mut count = 0;
        let mut bytes = size_of_val(&self.data[..]) as u32;
        loop {
            let buffer = (!self.data.is_empty()).then_some(self.data.as_mut_ptr());
            match unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut bytes,
                    &mut count,
                    buffer,
                )
            } {
                PDH_MORE_DATA if bytes < 16 * 1024 * 1024 => {
                    let items =
                        (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()) + 128;
                    if items <= self.data.len() {
                        return None;
                    }
                    self.data.resize(items, Default::default());
                    bytes = size_of_val(&self.data[..]) as u32;
                }
                0 => break,
                _ => return None,
            }
        }
        let mut busy = Engines::new();
        let mut valid = false;
        for item in self.data.get(..count as usize)? {
            if !matches!(
                item.FmtValue.CStatus,
                PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
            ) {
                continue;
            }
            valid = true;
            let share = unsafe { item.FmtValue.Anonymous.doubleValue } as f32 / 100.;
            if share > 0. && share.is_finite() && !item.szName.is_null() {
                let name = unsafe { item.szName.to_string() }.ok()?;
                if let Some((pid, engine)) =
                    name.strip_prefix("pid_").and_then(|s| s.split_once('_'))
                    && let Ok(pid) = pid.parse::<u32>()
                {
                    busy.entry(pid)
                        .or_default()
                        .push((engine.into(), share.min(1.)));
                }
            }
        }
        let slow = start.elapsed() > Duration::from_millis(4);
        if slow && self.slow {
            return None;
        }
        self.slow = slow;
        valid.then_some(busy)
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        if !self.query.is_invalid() {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}
