//! Days and minutes where the user is, for the seconds since 1970 that files and records carry.

use tsuta_index::{Date, Moment};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::*;

/// Seconds between 1601, where Windows begins to count, and 1970.
const BEFORE: i64 = 11_644_473_600;

/// The local day and minute of a time.
pub fn moment(seconds: i64) -> Moment {
    let ticks = ((seconds + BEFORE).max(0) as u64) * 10_000_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut world, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&file, &mut world);
        let _ = SystemTimeToTzSpecificLocalTimeEx(None, &world, &mut local);
    }
    let date = Date { year: local.wYear.into(), month: local.wMonth.max(1) as u8, day: local.wDay.max(1) as u8 };
    Moment { date, minute: local.wHour * 60 + local.wMinute }
}

/// The time of a local day and minute.
pub fn seconds(moment: Moment) -> i64 {
    let local = SYSTEMTIME {
        wYear: moment.date.year.clamp(1601, 9999) as u16,
        wMonth: moment.date.month.into(),
        wDay: moment.date.day.into(),
        wHour: moment.minute / 60 % 24,
        wMinute: moment.minute % 60,
        ..Default::default()
    };
    let (mut world, mut file) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        let _ = TzSpecificLocalTimeToSystemTimeEx(None, &local, &mut world);
        let _ = SystemTimeToFileTime(&world, &mut file);
    }
    ((i64::from(file.dwHighDateTime) << 32) | i64::from(file.dwLowDateTime)) / 10_000_000 - BEFORE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_survives_the_way_there_and_back() {
        for minute in [0, 542, 1104, 1439] {
            let here = Moment { date: Date { year: 2026, month: 12, day: 24 }, minute };
            assert_eq!(moment(seconds(here)), here);
        }
    }
}
