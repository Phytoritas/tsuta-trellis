//! The service keeps instants. Only when showing or writing an event do the PC's clock rules apply.
//! An all-day event keeps the dates themselves, with an exclusive end.
use crate::{Answer, Time, Trouble};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use tsuta_index::Date;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, SystemTimeToTzSpecificLocalTimeEx, TzSpecificLocalTimeToSystemTimeEx,
};

pub const DAY: i64 = 86_400;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

pub fn today() -> Date {
    let instant = now();
    Date::from_days(convert(instant, true, None).unwrap_or(instant).div_euclid(DAY))
}

fn convert(seconds: i64, local: bool, zone: Option<*const DYNAMIC_TIME_ZONE_INFORMATION>) -> Answer<i64> {
    let date = Date::from_days(seconds.div_euclid(DAY));
    if !(1601..=9999).contains(&date.year) {
        return Err(Trouble::Other);
    }
    let from = SYSTEMTIME {
        wYear: date.year as u16,
        wMonth: date.month.into(),
        wDay: date.day.into(),
        wHour: (seconds.rem_euclid(DAY) / 3600) as u16,
        wMinute: (seconds.rem_euclid(3600) / 60) as u16,
        wSecond: seconds.rem_euclid(60) as u16,
        ..Default::default()
    };
    let mut to = SYSTEMTIME::default();
    unsafe {
        if local {
            SystemTimeToTzSpecificLocalTimeEx(zone, &from, &mut to)
        } else {
            TzSpecificLocalTimeToSystemTimeEx(zone, &from, &mut to)
        }
    }
    .map_err(|_| Trouble::Other)?;
    let date = Date::new(to.wYear.into(), to.wMonth as u8, to.wDay as u8).ok_or(Trouble::Other)?;
    Ok(date.days() * DAY + i64::from(to.wHour) * 3600 + i64::from(to.wMinute) * 60 + i64::from(to.wSecond))
}

fn utc(wall: i64) -> Answer<i64> {
    let value = convert(wall, false, None)?;
    // The hour skipped when summer time begins is not a possible appointment.
    (convert(value, true, None)? == wall).then_some(value).ok_or(Trouble::Other)
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}

impl Span {
    pub fn read(start: &str, end: &str, all_day: bool) -> Answer<Self> {
        let start = parse(start, all_day).ok_or(Trouble::Other)?;
        let end = parse(end, all_day).ok_or(Trouble::Other)?;
        if end < start || (end == start && all_day) {
            return Err(Trouble::Other);
        }
        Ok(Self { start, end, all_day })
    }

    pub fn written(time: Time) -> Answer<Self> {
        let date = match time {
            Time::Days { first, .. } => first,
            Time::Hours { date, .. } => date,
        };
        if date.year < 1601 || Date::new(date.year, date.month, date.day).is_none() {
            return Err(Trouble::Other);
        }
        let midnight = date.days() * DAY;
        let (start, end, all_day) = match time {
            Time::Days { count, .. } if count > 0 => (midnight, midnight + i64::from(count) * DAY, true),
            Time::Hours { begin, length, .. } if begin < 1440 && length > 0 => {
                let start = midnight + i64::from(begin) * 60;
                (utc(start)?, utc(start + i64::from(length) * 60)?, false)
            }
            _ => return Err(Trouble::Other),
        };
        if start >= end || Date::from_days(end.div_euclid(DAY)).year > 9999 {
            return Err(Trouble::Other);
        }
        Ok(Self { start, end, all_day })
    }

    pub fn time(self) -> Answer<Time> {
        self.at(None)
    }

    fn at(self, zone: Option<*const DYNAMIC_TIME_ZONE_INFORMATION>) -> Answer<Time> {
        if self.all_day {
            let first = Date::from_days(self.start.div_euclid(DAY));
            let count = u16::try_from((self.end - self.start) / DAY).map_err(|_| Trouble::Other)?;
            return Ok(Time::Days { first, count });
        }
        let start = convert(self.start, true, zone)?;
        let end = convert(self.end, true, zone)?;
        // On the repeated hour, the clock can go back while the event is in progress.
        let duration = if end > start { end - start } else { self.end - self.start };
        Ok(Time::Hours {
            date: Date::from_days(start.div_euclid(DAY)),
            begin: (start.rem_euclid(DAY) / 60) as u16,
            length: u32::try_from(((duration + 59) / 60).max(1)).map_err(|_| Trouble::Other)?,
        })
    }
}

pub fn iso(seconds: i64, just_date: bool) -> String {
    let d = Date::from_days(seconds.div_euclid(DAY));
    let day = format!("{:04}-{:02}-{:02}", d.year, d.month, d.day);
    if just_date {
        return day;
    }
    let s = seconds.rem_euclid(DAY);
    format!("{day}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

fn parse(text: &str, all_day: bool) -> Option<i64> {
    let (day, clock) = text.split_once('T').unwrap_or((text, ""));
    let mut parts = day.split('-');
    let date = Date::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)?;
    if parts.next().is_some() || day.len() != 10 {
        return None;
    }
    let midnight = date.days() * DAY;
    if all_day {
        return (text == day || clock == "00:00:00Z").then_some(midnight);
    }
    let (hms, offset) = if let Some(hms) = clock.strip_suffix('Z') {
        (hms, 0)
    } else {
        let sign = clock.find(['+', '-'])?;
        let (hms, zone) = clock.split_at(sign);
        let value = hours(zone.get(1..)?)?;
        (hms, if zone.starts_with('-') { -value } else { value })
    };
    let (hm, secs) = hms.rsplit_once(':')?;
    let (secs, fraction) = secs.split_once('.').unwrap_or((secs, "0"));
    let second = secs.parse::<u8>().ok()?;
    if second > 59 || fraction.is_empty() || !fraction.bytes().all(|x| x.is_ascii_digit()) {
        return None;
    }
    Some(midnight + hours(hm)? + i64::from(second) - offset)
}

fn hours(hm: &str) -> Option<i64> {
    let (h, m) = hm.split_once(':')?;
    let (h, m) = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
    (h < 24 && m < 60).then_some(i64::from(h) * 3600 + i64::from(m) * 60)
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub first: i64,
    pub until: i64,
}

impl Window {
    pub fn months(today: Date, requested: Option<Date>) -> Vec<Window> {
        let month = today.first_of_month();
        let mut list = vec![Self { first: month.plus_months(-1).days(), until: month.plus_months(4).days() }];
        // A distant month must not make us fetch every intervening year.
        if let Some(other) = requested.map(Date::first_of_month)
            && (1602..=9998).contains(&other.year)
            && !(list[0].first..list[0].until).contains(&other.days())
        {
            list.push(Self { first: other.days(), until: other.plus_months(1).days() });
        }
        list
    }

    pub fn includes(self, span: Span) -> Answer<bool> {
        let (start, end) = match span.time()? {
            Time::Days { first, count } => (first.days(), first.days() + i64::from(count) - 1),
            Time::Hours { date, begin, length } => (date.days(), date.days() + (i64::from(begin) + i64::from(length) - 1) / 1440),
        };
        Ok(start < self.until && end >= self.first)
    }

    // Dates belong to the calendar's time zone, instants to the viewer's. Fetch a margin on each side.
    pub fn padded(self) -> (i64, i64) {
        ((self.first - 1) * DAY, (self.until + 1) * DAY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Time::EnumDynamicTimeZoneInformation;

    #[test]
    fn offsets_overnight_and_all_day_dates_round_trip() {
        let d = Date::new(2026, 1, 31).unwrap();
        let overnight = Time::Hours { date: d, begin: 23 * 60 + 30, length: 150 };
        let civil = Span::written(overnight).unwrap();
        assert_eq!(civil.time(), Ok(overnight));
        let other = Span::read("2026-01-31T23:30:00.123+09:00", "2026-02-01T01:00:00+09:00", false).unwrap();
        assert_eq!(iso(other.start, false), "2026-01-31T14:30:00Z");
        assert_eq!(other.end - other.start, 90 * 60);
        let days = Span::read("2026-01-31", "2026-02-03", true).unwrap();
        assert_eq!(days.time(), Ok(Time::Days { first: d, count: 3 }));
        let feb = Window { first: d.days() + 1, until: d.days() + 29 };
        assert!(feb.includes(days).unwrap() && feb.includes(civil).unwrap());
        assert!(!feb.includes(Span::written(Time::Days { first: d, count: 1 }).unwrap()).unwrap());
        assert!(Span::read("2026-02-29", "2026-03-01", true).is_err());
        assert!(Span::read("broken", "2026-03-01", false).is_err());
    }

    #[test]
    fn both_ends_use_their_own_summer_time_offset() {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        let found = (0..512).any(|i| {
            if unsafe { EnumDynamicTimeZoneInformation(i, &mut zone) } != 0 {
                return false;
            }
            let key = zone.TimeZoneKeyName.split(|&c| c == 0).next().unwrap();
            String::from_utf16_lossy(key) == "Pacific Standard Time"
        });
        assert!(found);
        for (from, to, begin) in
            [("2026-03-08T09:30:00Z", "2026-03-08T10:30:00Z", 90), ("2026-11-01T07:30:00Z", "2026-11-01T10:30:00Z", 30)]
        {
            let span = Span::read(from, to, false).unwrap();
            assert!(matches!(span.at(Some(&zone)),Ok(Time::Hours {begin:m,length:120,..}) if m==begin));
        }
    }

    #[test]
    fn moving_far_from_today_does_not_download_the_intervening_years() {
        let date = Date::new(2026, 1, 15).unwrap();
        let windows = Window::months(date, Some(date.plus_months(48)));
        assert_eq!(windows.len(), 2);
        assert_eq!(Date::from_days(windows[0].first), Date::new(2025, 12, 1).unwrap());
        assert_eq!(Date::from_days(windows[0].until), Date::new(2026, 5, 1).unwrap());
        assert_eq!(windows[1].until - windows[1].first, 31);
        assert_eq!(Window::months(date, Some(date.plus_months(2))).len(), 1);
    }
}
