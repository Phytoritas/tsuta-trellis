//! Days and times as people name them, without time zones.

/// A day of the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// A day and the minutes since its midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment {
    pub date: Date,
    pub minute: u16,
}

impl Date {
    /// None for a day that does not exist.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        let fine = (1..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in(year, month)).contains(&day);
        fine.then_some(Date { year, month, day })
    }

    /// Days since 1970-01-01.
    pub fn days(self) -> i64 {
        // Years begin in March here, so that the leap day is the last one.
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let month = (i64::from(self.month) + 9) % 12;
        let of_year = (153 * month + 2) / 5 + i64::from(self.day) - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    pub fn from_days(days: i64) -> Date {
        let days = days + 719_468;
        let era = days.div_euclid(146_097);
        let of_era = days.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let day = of_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        let year = year + era * 400 + i64::from(month <= 2);
        Date {
            year: year as i32,
            month: month as u8,
            day: day as u8,
        }
    }

    pub fn plus(self, days: i64) -> Date {
        Date::from_days(self.days() + days)
    }

    /// The same day some months later, or the last one of a shorter month.
    pub fn plus_months(self, months: i64) -> Date {
        let all = i64::from(self.year) * 12 + i64::from(self.month) - 1 + months;
        let (year, month) = (all.div_euclid(12) as i32, all.rem_euclid(12) as u8 + 1);
        Date {
            year,
            month,
            day: self.day.min(days_in(year, month)),
        }
    }

    /// 0 for Monday to 6 for Sunday.
    pub fn weekday(self) -> u8 {
        (self.days() + 3).rem_euclid(7) as u8
    }

    pub fn monday(self) -> Date {
        self.plus(-i64::from(self.weekday()))
    }

    pub fn first_of_month(self) -> Date {
        Date { day: 1, ..self }
    }

    pub fn last_of_month(self) -> Date {
        Date {
            day: days_in(self.year, self.month),
            ..self
        }
    }
}

fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_count_through_leap_years() {
        assert_eq!(Date::new(1970, 1, 1).map(Date::days), Some(0));
        assert_eq!(Date::new(2026, 12, 24).map(Date::weekday), Some(3));
        assert_eq!(Date::new(2026, 2, 29), None);
        assert_eq!(
            Date::new(2028, 2, 29).map(|day| day.plus(366)),
            Date::new(2029, 3, 1)
        );
        assert_eq!(
            Date::new(2026, 12, 31).map(|day| day.plus_months(2)),
            Date::new(2027, 2, 28)
        );
        let mut before = Date::from_days(-200_000);
        for days in -199_999..200_000 {
            let date = Date::from_days(days);
            assert!(date > before && date.days() == days);
            before = date;
        }
    }
}
