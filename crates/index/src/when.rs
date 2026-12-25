//! Days and hours in the words of a line.
//!
//! Every reader takes one text without spaces, in lower case. The line joins as many of its words as
//! make sense together, so "지난 주" and "지난주" are the same here.

use crate::civil::{Date, Moment};

/// Which way a day without a year or week lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toward {
    Past,
    Future,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Days {
    pub from: Date,
    pub to: Date,
    /// The day itself for "2주 뒤", where the range is the whole week.
    pub exact: Option<Date>,
    /// Whether it was named by its place in the calendar, as file names do.
    pub calendar: bool,
}

impl Days {
    fn one(date: Date) -> Days {
        Days {
            from: date,
            to: date,
            exact: Some(date),
            calendar: false,
        }
    }

    fn range(from: Date, to: Date) -> Days {
        Days {
            from,
            to,
            exact: None,
            calendar: false,
        }
    }

    fn of_calendar(self) -> Days {
        Days {
            calendar: true,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Span {
    Day,
    Week,
    Month,
    Year,
}

/// Reads a text from the front.
struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    fn eat(&mut self, word: &str) -> bool {
        match self.0.strip_prefix(word) {
            Some(rest) => {
                self.0 = rest;
                true
            }
            None => false,
        }
    }

    fn any<T: Copy>(&mut self, words: &[(&str, T)]) -> Option<T> {
        // The longest wins, so the order of a table does not matter.
        let (word, value) = words
            .iter()
            .filter(|(word, _)| self.0.starts_with(word))
            .max_by_key(|(word, _)| word.len())?;
        self.eat(word);
        Some(*value)
    }

    fn number(&mut self) -> Option<i64> {
        let length = self.0.bytes().take_while(u8::is_ascii_digit).count();
        if length == 0 || length > 4 {
            return None;
        }
        let number = self.0[..length].parse().ok()?;
        self.0 = &self.0[length..];
        Some(number)
    }

    fn count(&mut self) -> Option<i64> {
        const WORDS: [(&str, i64); 18] = [
            ("한", 1),
            ("두", 2),
            ("세", 3),
            ("네", 4),
            ("다섯", 5),
            ("여섯", 6),
            ("일곱", 7),
            ("여덟", 8),
            ("아홉", 9),
            ("열", 10),
            ("a", 1),
            ("one", 1),
            ("two", 2),
            ("three", 3),
            ("four", 4),
            ("five", 5),
            ("six", 6),
            ("seven", 7),
        ];
        self.number().or_else(|| self.any(&WORDS))
    }

    /// A number of days, weeks, months or years.
    fn amount(&mut self) -> Option<(i64, Span)> {
        const WHOLE: [(&str, (i64, Span)); 12] = [
            ("하루", (1, Span::Day)),
            ("이틀", (2, Span::Day)),
            ("사흘", (3, Span::Day)),
            ("나흘", (4, Span::Day)),
            ("닷새", (5, Span::Day)),
            ("엿새", (6, Span::Day)),
            ("이레", (7, Span::Day)),
            ("열흘", (10, Span::Day)),
            ("보름", (15, Span::Day)),
            ("일주일", (1, Span::Week)),
            ("반년", (6, Span::Month)),
            ("백일", (100, Span::Day)),
        ];
        const UNITS: [(&str, Span); 17] = [
            ("일", Span::Day),
            ("주", Span::Week),
            ("주일", Span::Week),
            ("주간", Span::Week),
            ("달", Span::Month),
            ("개월", Span::Month),
            ("년", Span::Year),
            ("해", Span::Year),
            ("day", Span::Day),
            ("days", Span::Day),
            ("week", Span::Week),
            ("weeks", Span::Week),
            ("month", Span::Month),
            ("months", Span::Month),
            ("year", Span::Year),
            ("years", Span::Year),
            ("d", Span::Day),
        ];
        if let Some(amount) = self.any(&WHOLE) {
            return Some(amount);
        }
        let count = self.count()?;
        Some((count, self.any(&UNITS)?))
    }

    fn weekday(&mut self) -> Option<u8> {
        const DAYS: [(&str, u8); 21] = [
            ("월요일", 0),
            ("화요일", 1),
            ("수요일", 2),
            ("목요일", 3),
            ("금요일", 4),
            ("토요일", 5),
            ("일요일", 6),
            ("monday", 0),
            ("tuesday", 1),
            ("wednesday", 2),
            ("thursday", 3),
            ("friday", 4),
            ("saturday", 5),
            ("sunday", 6),
            ("mon", 0),
            ("tue", 1),
            ("wed", 2),
            ("thu", 3),
            ("fri", 4),
            ("sat", 5),
            ("sun", 6),
        ];
        self.any(&DAYS)
    }

    fn month_name(&mut self) -> Option<u8> {
        const MONTHS: [(&str, u8); 24] = [
            ("january", 1),
            ("february", 2),
            ("march", 3),
            ("april", 4),
            ("may", 5),
            ("june", 6),
            ("july", 7),
            ("august", 8),
            ("september", 9),
            ("october", 10),
            ("november", 11),
            ("december", 12),
            ("jan", 1),
            ("feb", 2),
            ("mar", 3),
            ("apr", 4),
            ("jun", 6),
            ("jul", 7),
            ("aug", 8),
            ("sep", 9),
            ("sept", 9),
            ("oct", 10),
            ("nov", 11),
            ("dec", 12),
        ];
        self.any(&MONTHS)
    }

    fn done(&self) -> bool {
        self.0.is_empty()
    }
}

pub(crate) fn shift(date: Date, count: i64, span: Span) -> Date {
    match span {
        Span::Day => date.plus(count),
        Span::Week => date.plus(count * 7),
        Span::Month => date.plus_months(count),
        Span::Year => date.plus_months(count * 12),
    }
}

/// The day, week, month or year around a day.
fn around(date: Date, span: Span) -> Days {
    match span {
        Span::Day => Days::one(date),
        Span::Week => Days::range(date.monday(), date.monday().plus(6)),
        Span::Month => Days::range(date.first_of_month(), date.last_of_month()),
        Span::Year => Days::range(
            Date {
                month: 1,
                day: 1,
                ..date
            },
            Date {
                month: 12,
                day: 31,
                ..date
            },
        ),
    }
}

/// Reads a day or a range of days.
pub(crate) fn days(text: &str, today: Date, toward: Toward) -> Option<Days> {
    let read = |text: &str| {
        named(text, today, toward)
            .or_else(|| week_or_so(text, today, toward))
            .or_else(|| counted(text, today))
            .or_else(|| calendar(text, today, toward).map(Days::of_calendar))
    };
    read(text).or_else(|| {
        ["에서", "에는", "에", "의", "쯤", "경", "날", "자"]
            .into_iter()
            .find_map(|ending| read(text.strip_suffix(ending)?))
    })
}

fn named(text: &str, today: Date, toward: Toward) -> Option<Days> {
    let away = match text {
        "오늘" | "today" | "금일" => 0,
        "어제" | "yesterday" | "어저께" | "작일" => -1,
        "그제" | "그저께" | "엊그제" | "엊그저께" => -2,
        "내일" | "tomorrow" | "명일" => 1,
        "모레" | "내일모레" => 2,
        "글피" => 3,
        "최근" | "요즘" | "recent" | "recently" | "며칠" => {
            return Some(Days::range(today.plus(-6), today));
        }
        "올해" | "금년" => return Some(around(today, Span::Year)),
        "작년" | "전년" => return Some(around(today.plus_months(-12), Span::Year)),
        "재작년" => return Some(around(today.plus_months(-24), Span::Year)),
        "내년" => return Some(around(today.plus_months(12), Span::Year)),
        "금주" => return Some(around(today, Span::Week)),
        "주말" => {
            let this = weekend(today.monday());
            let last = weekend(today.monday().plus(-7));
            return Some(if toward == Toward::Past && this.from > today {
                last
            } else {
                this
            });
        }
        _ => return None,
    };
    Some(Days::one(today.plus(away)))
}

fn weekend(monday: Date) -> Days {
    Days::range(monday.plus(5), monday.plus(6))
}

/// "지난주", "다음 주 월요일", "last month", "friday".
fn week_or_so(text: &str, today: Date, toward: Toward) -> Option<Days> {
    const AWAY: [(&str, i64); 12] = [
        ("이번", 0),
        ("지난", -1),
        ("저번", -1),
        ("지지난", -2),
        ("저저번", -2),
        ("다음", 1),
        ("다다음", 2),
        ("this", 0),
        ("last", -1),
        ("past", -1),
        ("next", 1),
        ("on", 0),
    ];
    const SPANS: [(&str, Span); 7] = [
        ("주", Span::Week),
        ("week", Span::Week),
        ("달", Span::Month),
        ("month", Span::Month),
        ("해", Span::Year),
        ("year", Span::Year),
        ("한주", Span::Week),
    ];
    let mut reader = Reader(text);
    let away = reader.any(&AWAY);
    if let Some(day) = reader.weekday() {
        reader.done().then_some(())?;
        let this = today.monday().plus(day.into());
        let date = match away {
            // Without a week the nearest one in that direction.
            None | Some(0) if text.starts_with("이번") || text.starts_with("this") => this,
            None | Some(0) => match toward {
                Toward::Future if this <= today => this.plus(7),
                Toward::Past if this > today => this.plus(-7),
                _ => this,
            },
            Some(-1) => {
                if this < today {
                    this
                } else {
                    this.plus(-7)
                }
            }
            Some(1) if this > today && text.starts_with("next") => this,
            Some(weeks) => this.plus(weeks * 7),
        };
        return Some(Days::one(date));
    }
    let away = away?;
    if reader.eat("주말") || reader.eat("weekend") {
        return reader
            .done()
            .then(|| weekend(today.monday().plus(away * 7)));
    }
    let span = reader.any(&SPANS)?;
    if span == Span::Week
        && let Some(day) = reader.weekday()
    {
        return reader
            .done()
            .then(|| Days::one(today.monday().plus(away * 7 + i64::from(day))));
    }
    reader.done().then(|| {
        let first = if span == Span::Month {
            today.first_of_month()
        } else {
            today
        };
        around(shift(first, away, span), span)
    })
}

/// "3일 전", "2주 뒤", "최근 3일", "in 3 days".
fn counted(text: &str, today: Date) -> Option<Days> {
    let mut reader = Reader(text);
    let lately = ["최근", "지난", "last", "past"]
        .iter()
        .any(|word| reader.eat(word));
    let ahead = !lately && (reader.eat("앞으로") || reader.eat("in"));
    let (count, span) = reader.amount()?;
    if lately || ahead {
        let _ = ["동안", "간", "내", "사이"]
            .iter()
            .any(|word| reader.eat(word));
        reader.done().then_some(())?;
        return Some(if lately {
            Days::range(shift(today, -count, span).plus(1), today)
        } else {
            Days::one(shift(today, count, span))
        });
    }
    let sign = reader.any(&[
        ("전", -1),
        ("뒤", 1),
        ("후", 1),
        ("있다가", 1),
        ("ago", -1),
        ("later", 1),
        ("fromnow", 1),
        ("before", -1),
    ])?;
    reader.done().then_some(())?;
    let date = shift(today, sign * count, span);
    Some(Days {
        exact: Some(date),
        ..around(date, span)
    })
}

/// "12월 18일", "2025년 3월", "2026-12-18", "Dec 18".
fn calendar(text: &str, today: Date, toward: Toward) -> Option<Days> {
    let mut reader = Reader(text);
    let mut year = None;
    let before = reader.0;
    if let Some(number) = reader.number() {
        if number >= 1900 && reader.eat("년") {
            year = Some(number as i32);
            if reader.done() {
                return Some(around(Date::new(number as i32, 1, 1)?, Span::Year));
            }
        } else if number >= 1900 {
            return dashed(before);
        } else {
            reader.0 = before;
        }
    }
    let (month, day) = if let Some(month) = reader.month_name() {
        let day = reader.number();
        let _ = ["st", "nd", "rd", "th"].iter().any(|end| reader.eat(end));
        match day {
            // "december2025"
            Some(number) if number >= 1900 => {
                year = Some(number as i32);
                (month, None)
            }
            // "may" alone is a word like any other.
            None if month == 5 || month == 3 && text.len() == 3 => return None,
            day => (month, day),
        }
    } else {
        let first = reader.number()?;
        if let Some(month) = reader.month_name() {
            (month, Some(first))
        } else if reader.eat("월") {
            let day = reader.number();
            if day.is_some() && !reader.eat("일") {
                return None;
            }
            (u8::try_from(first).ok()?, day)
        } else if reader.eat("/") {
            (u8::try_from(first).ok()?, Some(reader.number()?))
        } else if reader.eat("일") && reader.done() && toward == Toward::Future {
            // The next day of that number, in this month or the one after.
            let day = u8::try_from(first).ok()?;
            let next = today.first_of_month().plus_months(1);
            return Date::new(today.year, today.month, day)
                .filter(|date| *date >= today)
                .or_else(|| Date::new(next.year, next.month, day))
                .map(Days::one);
        } else {
            return None;
        }
    };
    reader.done().then_some(())?;
    let whole_month = day.is_none();
    let day = u8::try_from(day.unwrap_or(1)).ok()?;
    let year = match year {
        Some(year) => year,
        None => {
            // The day itself decides, for a whole month its first.
            let date = Date::new(today.year, month, day)?;
            let reference = if whole_month {
                today.first_of_month()
            } else {
                today
            };
            match toward {
                Toward::Past if date > reference => today.year - 1,
                Toward::Future if date < reference => today.year + 1,
                _ => today.year,
            }
        }
    };
    let date = Date::new(year, month, day)?;
    Some(if whole_month {
        around(date, Span::Month)
    } else {
        Days::one(date)
    })
}

/// "2026-12-18", "2026.12.18" and "2026-12".
fn dashed(text: &str) -> Option<Days> {
    let mark = ['-', '.', '/']
        .into_iter()
        .find(|&mark| text.contains(mark))?;
    let mut parts = text.trim_end_matches('.').split(mark);
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day = parts.next().map(str::parse::<u8>);
    if parts.next().is_some() {
        return None;
    }
    match day {
        Some(day) => Date::new(year, month, day.ok()?).map(Days::one),
        // "2026.12" is as likely a number.
        None if mark == '.' => None,
        None => Date::new(year, month, 1).map(|date| around(date, Span::Month)),
    }
}

/// An hour and what is known about its half of the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Clock {
    pub minute: u16,
    /// Whether morning or afternoon was guessed.
    pub guessed: bool,
}

/// "3시", "오후 3시 반", "15:30", "3pm".
pub(crate) fn clock(text: &str) -> Option<Clock> {
    let text = ["에는", "에", "쯤", "경", "부터", "까지"]
        .into_iter()
        .find_map(|ending| text.strip_suffix(ending))
        .unwrap_or(text);
    let fixed = |minute| {
        Some(Clock {
            minute,
            guessed: false,
        })
    };
    match text {
        "정오" | "noon" => return fixed(720),
        "자정" | "midnight" => return fixed(0),
        _ => {}
    }
    let mut reader = Reader(text);
    let at = reader.eat("at");
    let half = reader.any(&[
        ("오전", Half::Morning),
        ("아침", Half::Morning),
        ("새벽", Half::Morning),
        ("오후", Half::Afternoon),
        ("낮", Half::Afternoon),
        ("저녁", Half::Afternoon),
        ("밤", Half::Night),
    ]);
    let hour = reader.number()?;
    let mut minute = 0;
    let mut half = half;
    let korean = reader.eat("시");
    if korean {
        if reader.eat("반") {
            minute = 30;
        } else if !reader.done() {
            minute = reader.number()?;
            reader.eat("분").then_some(())?;
        }
    } else {
        let exact = reader.eat(":");
        if exact {
            let digits = reader.0.bytes().take_while(u8::is_ascii_digit).count();
            minute = reader.number()?;
            (digits == 2).then_some(())?;
        }
        let latin = reader.any(&[
            ("am", Half::Morning),
            ("a.m.", Half::Morning),
            ("pm", Half::Afternoon),
            ("p.m.", Half::Afternoon),
        ]);
        // A bare number is an hour only behind "at".
        (exact || latin.is_some() || at).then_some(())?;
        half = half.or(latin);
    }
    (reader.done() && hour <= 24 && minute < 60).then_some(())?;
    let mut hour = hour as u16;
    let mut guessed = false;
    match half {
        Some(Half::Afternoon) if hour < 12 => hour += 12,
        Some(Half::Night) if (5..12).contains(&hour) => hour += 12,
        Some(Half::Morning | Half::Night) if hour == 12 => hour = 0,
        // Nobody meets at three in the night. "03:00" is written on purpose.
        None if (1..8).contains(&hour) && !text.trim_start_matches("at").starts_with('0') => {
            hour += 12;
            guessed = true;
        }
        None => guessed = hour < 13,
        _ => {}
    }
    Some(Clock {
        minute: hour % 24 * 60 + minute as u16,
        guessed,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Half {
    Morning,
    Afternoon,
    Night,
}

/// "1시간 반", "30분", "for 2 hours", in minutes.
pub(crate) fn length(text: &str) -> Option<u16> {
    let mut reader = Reader(text);
    reader.eat("for");
    let mut minutes = 0;
    let hours = [("시간", 60), ("hours", 60), ("hour", 60), ("h", 60)];
    let short = [
        ("분", 1),
        ("minutes", 1),
        ("minute", 1),
        ("min", 1),
        ("mins", 1),
    ];
    let count = reader.count()?;
    if reader.any(&hours).is_some() {
        minutes += count * 60;
        if reader.eat("반") {
            minutes += 30;
        } else if !reader.done() && !reader.0.starts_with(['동', '짜', '간']) {
            minutes += reader.number()?;
            reader.any(&short)?;
        }
    } else {
        reader.any(&short)?;
        minutes += count;
    }
    let _ = ["동안", "짜리", "간"].iter().any(|word| reader.eat(word));
    (reader.done() && (1..=1440).contains(&minutes)).then_some(minutes as u16)
}

/// "2시간 뒤", "30분 후", "in 2 hours".
pub(crate) fn from_now(text: &str, now: Moment) -> Option<Moment> {
    let amount = match text.strip_prefix("in") {
        Some(rest) => rest,
        None => ["뒤에", "뒤", "후에", "후", "있다가", "later", "fromnow"]
            .into_iter()
            .find_map(|end| text.strip_suffix(end))?,
    };
    let minutes = i64::from(now.minute) + i64::from(length(amount)?);
    Some(Moment {
        date: now.date.plus(minutes / 1440),
        minute: (minutes % 1440) as u16,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        let mut parts = text.split('-').map(|part| part.parse::<u16>().unwrap_or(0));
        let mut next = || parts.next().unwrap_or(0);
        Date {
            year: next().into(),
            month: next() as u8,
            day: next() as u8,
        }
    }

    /// Thursday.
    fn today() -> Date {
        date("2026-12-24")
    }

    #[test]
    fn days_are_read_in_both_languages() {
        for (text, from, to) in [
            ("오늘", "2026-12-24", "2026-12-24"),
            ("그저께", "2026-12-22", "2026-12-22"),
            ("지난주", "2026-12-14", "2026-12-20"),
            ("lastweek", "2026-12-14", "2026-12-20"),
            ("지지난주", "2026-12-07", "2026-12-13"),
            ("이번주", "2026-12-21", "2026-12-27"),
            ("지난달", "2026-11-01", "2026-11-30"),
            ("이번달", "2026-12-01", "2026-12-31"),
            ("작년", "2025-01-01", "2025-12-31"),
            ("올해에", "2026-01-01", "2026-12-31"),
            ("지난주말", "2026-12-19", "2026-12-20"),
            ("월요일", "2026-12-21", "2026-12-21"),
            ("금요일", "2026-12-18", "2026-12-18"),
            ("지난주금요일", "2026-12-18", "2026-12-18"),
            ("지난월요일", "2026-12-21", "2026-12-21"),
            ("friday", "2026-12-18", "2026-12-18"),
            ("3일전", "2026-12-21", "2026-12-21"),
            ("3daysago", "2026-12-21", "2026-12-21"),
            ("일주일전", "2026-12-14", "2026-12-20"),
            ("두달전", "2026-10-01", "2026-10-31"),
            ("최근3일", "2026-12-22", "2026-12-24"),
            ("last2weeks", "2026-12-11", "2026-12-24"),
            ("최근", "2026-12-18", "2026-12-24"),
            ("12월", "2026-12-01", "2026-12-31"),
            ("3월", "2026-03-01", "2026-03-31"),
            ("12월25일", "2025-12-25", "2025-12-25"),
            ("12월18일", "2026-12-18", "2026-12-18"),
            ("2025년", "2025-01-01", "2025-12-31"),
            ("2025년3월", "2025-03-01", "2025-03-31"),
            ("2025년3월2일", "2025-03-02", "2025-03-02"),
            ("2026-12-18", "2026-12-18", "2026-12-18"),
            ("2026.12.18", "2026-12-18", "2026-12-18"),
            ("2026-11", "2026-11-01", "2026-11-30"),
            ("12/18", "2026-12-18", "2026-12-18"),
            ("dec18", "2026-12-18", "2026-12-18"),
            ("18december", "2026-12-18", "2026-12-18"),
            ("november", "2026-11-01", "2026-11-30"),
            ("november2024", "2024-11-01", "2024-11-30"),
        ] {
            let read = days(text, today(), Toward::Past).map(|days| (days.from, days.to));
            assert_eq!(read, Some((date(from), date(to))), "{text}");
        }
        for text in [
            "",
            "주",
            "12",
            "2025",
            "13월",
            "2월30일",
            "may",
            "일",
            "전주",
            "온실",
            "3",
            "1.5",
            "2026.12",
            "mar",
        ] {
            assert_eq!(days(text, today(), Toward::Past), None, "{text}");
        }
    }

    #[test]
    fn plans_look_ahead() {
        for (text, day) in [
            ("내일", "2026-12-25"),
            ("모레", "2026-12-26"),
            ("금요일", "2026-12-25"),
            ("목요일", "2026-12-31"),
            ("다음주월요일", "2026-12-28"),
            ("이번주토요일", "2026-12-26"),
            ("nextmonday", "2026-12-28"),
            ("3일뒤", "2026-12-27"),
            ("in3days", "2026-12-27"),
            ("2주뒤", "2027-01-07"),
            ("한달후", "2027-01-24"),
            ("1월3일", "2027-01-03"),
            ("12월28일", "2026-12-28"),
        ] {
            let read = days(text, today(), Toward::Future).and_then(|days| days.exact);
            assert_eq!(read, Some(date(day)), "{text}");
        }
    }

    #[test]
    fn hours_are_read_as_people_mean_them() {
        for (text, hour, minute) in [
            ("3시", 15, 0),
            ("9시", 9, 0),
            ("3시반", 15, 30),
            ("오전3시", 3, 0),
            ("오후3시20분에", 15, 20),
            ("저녁7시", 19, 0),
            ("밤11시", 23, 0),
            ("밤12시", 0, 0),
            ("낮12시", 12, 0),
            ("15:30", 15, 30),
            ("03:00", 3, 0),
            ("3pm", 15, 0),
            ("12am", 0, 0),
            ("at3", 15, 0),
            ("정오", 12, 0),
        ] {
            assert_eq!(
                clock(text).map(|clock| clock.minute),
                Some(hour * 60 + minute),
                "{text}"
            );
        }
        for text in ["", "3", "25시", "3시61분", "3:5", "시", "3시간", "3시회의"] {
            assert_eq!(clock(text), None, "{text}");
        }
    }

    #[test]
    fn lengths_and_times_from_now() {
        assert_eq!(length("1시간반"), Some(90));
        assert_eq!(length("2시간30분동안"), Some(150));
        assert_eq!(length("for30min"), Some(30));
        assert_eq!(length("3시"), None);
        let now = Moment {
            date: today(),
            minute: 23 * 60,
        };
        let later = Moment {
            date: today().plus(1),
            minute: 60,
        };
        assert_eq!(from_now("2시간뒤", now), Some(later));
        assert_eq!(from_now("in2hours", now), Some(later));
        assert_eq!(from_now("2일뒤", now), None);
    }
}
