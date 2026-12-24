//! Days of the calendar where the user lives.

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl std::fmt::Display for Date {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(to, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Date {
    pub fn parse(text: &str) -> Option<Date> {
        let mut parts = text.split('-');
        let date = Date {
            year: parts.next()?.parse().ok()?,
            month: parts.next()?.parse().ok()?,
            day: parts.next()?.parse().ok()?,
        };
        (parts.next().is_none()
            && date.to_string() == text
            && (1..=12).contains(&date.month)
            && (1..=31).contains(&date.day))
        .then_some(date)
    }

    /// The local day of a moment, given in seconds since 1970.
    pub fn of(moment: u64) -> Date {
        let local = local(moment);
        Date {
            year: local.wYear,
            month: local.wMonth as u8,
            day: local.wDay as u8,
        }
    }

    pub fn today() -> Date {
        Date::of(now())
    }

    /// Days since 1970, to count from one date to another.
    pub fn number(self) -> i64 {
        // The year begins in March here, so that the leap day is its last one.
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let month = (i64::from(self.month) + 9) % 12;
        let day_of_year = (153 * month + 2) / 5 + i64::from(self.day) - 1;
        let (era, year) = (year.div_euclid(400), year.rem_euclid(400));
        era * 146_097 + year * 365 + year / 4 - year / 100 + day_of_year - 719_468
    }

    /// The moment the day begins, in seconds since 1970.
    pub fn begin(self) -> u64 {
        let midnight = SYSTEMTIME {
            wYear: self.year,
            wMonth: self.month.into(),
            wDay: self.day.into(),
            ..Default::default()
        };
        let (mut universal, mut file) = (SYSTEMTIME::default(), FILETIME::default());
        unsafe {
            let _ = TzSpecificLocalTimeToSystemTime(None, &midnight, &mut universal);
            let _ = SystemTimeToFileTime(&universal, &mut file);
        }
        let ticks = u64::from(file.dwHighDateTime) << 32 | u64::from(file.dwLowDateTime);
        (ticks / 10_000_000).saturating_sub(SINCE_1601)
    }

    /// The moment the next day begins. Some days have 23 or 25 hours.
    pub fn end(self) -> u64 {
        Date::of(self.begin() + 30 * 3600).begin()
    }
}

/// Seconds from 1601, where Windows starts to count, to 1970.
const SINCE_1601: u64 = 11_644_473_600;

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn local(moment: u64) -> SYSTEMTIME {
    let ticks = (moment + SINCE_1601) * 10_000_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut universal, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&file, &mut universal);
        let _ = SystemTimeToTzSpecificLocalTime(None, &universal, &mut local);
    }
    local
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_across_months_and_years() {
        let number = |text: &str| Date::parse(text).unwrap().number();
        assert_eq!(number("1970-01-01"), 0);
        assert_eq!(number("2026-12-25"), 20_812);
        assert_eq!(number("2024-03-01") - number("2024-02-28"), 2);
        assert_eq!(number("2027-01-01") - number("2026-12-31"), 1);
    }

    #[test]
    fn names_of_files_are_checked() {
        assert_eq!(Date::parse("2026-12-05").unwrap().to_string(), "2026-12-05");
        for wrong in ["2026-12-5", "2026-13-01", "2026-12-25-1", "notes", ""] {
            assert_eq!(Date::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_day_holds_the_moments_between_its_ends() {
        let today = Date::today();
        let (begin, end) = (today.begin(), today.end());
        assert!((begin..end).contains(&now()) || Date::today() != today);
        assert_eq!((Date::of(begin), Date::of(end - 1)), (today, today));
        assert_eq!(Date::of(end).number(), today.number() + 1);
    }
}
