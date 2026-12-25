//! Simple sums, exact as long as the numbers allow it.

/// A sum that was read.
#[derive(Clone, Debug, PartialEq)]
pub struct Sum {
    /// None while something is missing, or for a division by zero.
    pub value: Option<Number>,
    /// Whether the sum is not finished yet.
    pub waiting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    /// A fraction in lowest terms with a positive denominator.
    Exact(i128, i128),
    Near(f64),
}

impl Number {
    fn fraction(top: i128, bottom: i128) -> Option<Number> {
        if bottom == 0 {
            return None;
        }
        let divisor = common(top.unsigned_abs(), bottom.unsigned_abs());
        let divisor = i128::try_from(divisor).ok()?.max(1);
        let sign = if bottom < 0 { -1 } else { 1 };
        Some(Number::Exact(top / divisor * sign, bottom / divisor * sign))
    }

    pub fn value(self) -> f64 {
        match self {
            Number::Exact(top, bottom) => top as f64 / bottom as f64,
            Number::Near(value) => value,
        }
    }

    fn is_zero(self) -> bool {
        self.value() == 0.0
    }

    fn near(value: f64) -> Option<Number> {
        value.is_finite().then_some(Number::Near(value))
    }

    fn add(self, other: Number) -> Option<Number> {
        if let (Number::Exact(a, b), Number::Exact(c, d)) = (self, other)
            && let Some(top) = a
                .checked_mul(d)
                .zip(c.checked_mul(b))
                .and_then(|(a, c)| a.checked_add(c))
            && let Some(bottom) = b.checked_mul(d)
        {
            return Number::fraction(top, bottom);
        }
        Number::near(self.value() + other.value())
    }

    fn times(self, other: Number) -> Option<Number> {
        if let (Number::Exact(a, b), Number::Exact(c, d)) = (self, other)
            && let Some((top, bottom)) = a.checked_mul(c).zip(b.checked_mul(d))
        {
            return Number::fraction(top, bottom);
        }
        Number::near(self.value() * other.value())
    }

    fn minus(self) -> Number {
        match self {
            Number::Exact(top, bottom) => Number::Exact(-top, bottom),
            Number::Near(value) => Number::Near(-value),
        }
    }

    fn over(self, other: Number) -> Option<Number> {
        if other.is_zero() {
            return None;
        }
        match other {
            Number::Exact(top, bottom) => self.times(Number::fraction(bottom, top)?),
            Number::Near(value) => Number::near(self.value() / value),
        }
    }

    fn power(self, other: Number) -> Option<Number> {
        if let (Number::Exact(top, bottom), Number::Exact(times, 1)) = (self, other)
            && let Ok(count) = u32::try_from(times.unsigned_abs())
            && let Some((up, down)) = top.checked_pow(count).zip(bottom.checked_pow(count))
        {
            return if times < 0 {
                Number::fraction(down, up)
            } else {
                Number::fraction(up, down)
            };
        }
        Number::near(self.value().powf(other.value()))
    }

    /// A number of a text or a measure.
    pub(crate) fn from_f64(value: f64) -> Option<Number> {
        // Twelve digits hide the rounding of the conversion.
        parse_plain(&trimmed(format!("{value:.12}"))).or_else(|| Number::near(value))
    }

    /// Digits without separators, twelve significant ones at most behind the point.
    pub fn plain(self) -> String {
        self.digits(12)
    }

    /// With separators and at most six places, or as many as a tiny number needs.
    pub fn grouped(self) -> String {
        let plain = self.digits(6);
        if plain.contains('e') {
            return plain;
        }
        let (sign, digits) = plain
            .strip_prefix('-')
            .map_or(("", &plain[..]), |rest| ("-", rest));
        let (whole, places) = digits.split_once('.').unwrap_or((digits, ""));
        let point = if places.is_empty() { "" } else { "." };
        format!("{sign}{}{point}{places}", group(whole))
    }

    fn digits(self, places: usize) -> String {
        let size = self.value().abs();
        if size >= 1e30 {
            return format!("{:e}", self.value());
        }
        // A tiny number keeps as many digits as another has places.
        let zeros = if size > 0.0 && size < 0.001 {
            (-size.log10()) as usize
        } else {
            0
        };
        let places = (places + zeros).min(30);
        if let Number::Exact(top, bottom) = self {
            if bottom == 1 {
                return top.to_string();
            }
            if let Some(text) = long_division(top, bottom, places) {
                return text;
            }
        }
        trimmed(format!("{:.places$}", self.value()))
    }

    pub fn is_whole(self) -> bool {
        match self {
            Number::Exact(_, bottom) => bottom == 1,
            Number::Near(value) => value.fract() == 0.0 && value.abs() < 1e15,
        }
    }

    fn whole(self) -> Option<i128> {
        self.is_whole().then_some(match self {
            Number::Exact(top, _) => top,
            Number::Near(value) => value as i128,
        })
    }

    /// 123,456,789 as 1억 2,345만 6,789. None for numbers that are not whole or below 10,000.
    pub fn korean(self) -> Option<String> {
        let whole = self.whole()?;
        let mut words: Vec<String> = Vec::new();
        for (part, unit) in fours(whole)? {
            words.push(format!("{}{unit}", group(&part.to_string())));
        }
        let sign = if whole < 0 { "-" } else { "" };
        (whole.unsigned_abs() >= 10_000).then(|| format!("{sign}{}", words.join(" ")))
    }

    /// The number in words, as on a receipt.
    pub fn spelled(self) -> Option<String> {
        const DIGITS: [&str; 10] = ["", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
        const PLACES: [&str; 4] = ["", "십", "백", "천"];
        let whole = self.whole()?;
        if whole == 0 {
            return Some("영".to_owned());
        }
        let mut words = Vec::new();
        for (part, unit) in fours(whole)? {
            let mut word = String::new();
            for place in (0..4).rev() {
                let digit = (part / 10u32.pow(place) % 10) as usize;
                if digit > 0 {
                    if digit > 1 || place == 0 {
                        word.push_str(DIGITS[digit]);
                    }
                    word.push_str(PLACES[place as usize]);
                }
            }
            if unit == "만" && part == 1 {
                word.clear();
            }
            words.push(word + unit);
        }
        let sign = if whole < 0 { "마이너스 " } else { "" };
        Some(format!("{sign}{}", words.join(" ")))
    }
}

/// Groups of four digits with their units, the largest first and without empty ones.
fn fours(whole: i128) -> Option<Vec<(u32, &'static str)>> {
    const UNITS: [&str; 5] = ["", "만", "억", "조", "경"];
    let size = whole.unsigned_abs();
    if size >= 10u128.pow(20) {
        return None;
    }
    let part = |index: usize| (size / 10_000u128.pow(index as u32) % 10_000) as u32;
    Some(
        (0..5)
            .rev()
            .map(|index| (part(index), UNITS[index]))
            .filter(|&(part, _)| part > 0)
            .collect(),
    )
}

fn common(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn group(digits: &str) -> String {
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn trimmed(mut text: String) -> String {
    if text.contains('.') {
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    if text == "-0" { "0".to_owned() } else { text }
}

fn long_division(top: i128, bottom: i128, places: usize) -> Option<String> {
    let scale = 10i128.checked_pow(places as u32)?;
    let whole = top.unsigned_abs() / bottom.unsigned_abs();
    let rest = i128::try_from(top.unsigned_abs() % bottom.unsigned_abs()).ok()?;
    let rounded = rest.checked_mul(scale)?.checked_add(bottom / 2)? / bottom;
    let (whole, rounded) = if rounded == scale {
        (whole + 1, 0)
    } else {
        (whole, rounded)
    };
    let sign = if top < 0 { "-" } else { "" };
    Some(trimmed(format!("{sign}{whole}.{rounded:0places$}")))
}

/// Digits with a point, nothing else.
fn parse_plain(text: &str) -> Option<Number> {
    let (sign, digits) = text.strip_prefix('-').map_or((1, text), |rest| (-1, rest));
    let (whole, places) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && places.is_empty() || places.len() > 30 {
        return None;
    }
    let top: i128 = format!("{whole}{places}").parse().ok()?;
    Number::fraction(sign * top, 10i128.checked_pow(places.len() as u32)?)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Token {
    Number(Number),
    Sign(char),
}

/// Reads a number with separators and Korean units from the front, 3만 5천 as well as 1,200.5.
/// Returns how many bytes it took and whether there were such units.
pub(crate) fn number_at(text: &str) -> Option<(Number, usize, bool)> {
    let digits = |text: &str| {
        let length = text
            .bytes()
            .take_while(|byte| matches!(byte, b'0'..=b'9' | b',' | b'.'))
            .count();
        // A comma or point at the end belongs to the sentence.
        text[..length].trim_end_matches([',', '.']).len()
    };
    let mut total = Number::Exact(0, 1);
    let mut section = Number::Exact(0, 1);
    let mut at = 0;
    let mut largest = i128::MAX;
    let mut any = false;
    let mut units = false;
    loop {
        let rest = &text[at..];
        let gap = rest.len() - rest.trim_start_matches(' ').len();
        // Only a Korean unit lets a number go on behind a space.
        if gap > 0 && !units {
            break;
        }
        let length = digits(&rest[gap..]);
        if length == 0 {
            break;
        }
        let part = parse_plain(&rest[gap..gap + length].replace(',', ""))?;
        let after = &rest[gap + length..];
        let small = [('천', 1000), ('백', 100), ('십', 10)];
        let large = [
            ('조', 1_000_000_000_000),
            ('억', 100_000_000),
            ('만', 10_000),
        ];
        let mut taken = gap + length;
        let mut part = part;
        let mut next = after.chars().next();
        if let Some((unit, times)) = small.into_iter().find(|&(unit, _)| next == Some(unit)) {
            part = part.times(Number::Exact(times, 1))?;
            taken += unit.len_utf8();
            units = true;
            next = after[unit.len_utf8()..].chars().next();
        } else if any && gap > 0 && !large.iter().any(|&(unit, _)| next == Some(unit)) {
            // "1억 500" goes on, "3만 2024" does as well, but only to the end of the number.
            section = section.add(part)?;
            at += taken;
            break;
        }
        section = section.add(part)?;
        at += taken;
        any = true;
        if let Some((unit, times)) = large.into_iter().find(|&(unit, _)| next == Some(unit)) {
            if times >= largest {
                return None;
            }
            largest = times;
            total = total.add(section.times(Number::Exact(times, 1))?)?;
            section = Number::Exact(0, 1);
            at += unit.len_utf8();
            units = true;
        } else if !units {
            break;
        }
    }
    any.then_some(())?;
    Some((total.add(section)?, at, units))
}

fn tokens(text: &str) -> Option<(Vec<Token>, bool)> {
    const WORDS: [(&str, char); 14] = [
        ("더하기", '+'),
        ("빼기", '-'),
        ("곱하기", '*'),
        ("나누기", '/'),
        ("퍼센트", '%'),
        ("프로", '%'),
        ("제곱", '²'),
        ("plus", '+'),
        ("minus", '-'),
        ("times", '*'),
        ("divided by", '/'),
        ("percent", '%'),
        ("of", '*'),
        ("의", '*'),
    ];
    let mut tokens = Vec::new();
    let mut units = false;
    let mut at = 0;
    'next: while let Some(letter) = text[at..].chars().next() {
        let rest = &text[at..];
        if letter.is_whitespace() {
            at += letter.len_utf8();
            continue;
        }
        if letter.is_ascii_digit() || letter == '.' {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            // Numbers of telephones and dates are no sums.
            if digits > 1 && letter == '0' {
                return None;
            }
            let (number, length, korean) = number_at(rest)?;
            units |= korean;
            tokens.push(Token::Number(number));
            at += length;
            for money in ["원", "won"] {
                if text[at..].starts_with(money) {
                    at += money.len();
                }
            }
            continue;
        }
        for (word, sign) in WORDS {
            if rest.starts_with(word) {
                tokens.push(Token::Sign(sign));
                at += word.len();
                continue 'next;
            }
        }
        let sign = match letter {
            '+' | '-' | '/' | '^' | '%' | '(' | ')' => letter,
            '*' if rest.starts_with("**") => {
                at += 1;
                '^'
            }
            '*' | '×' | 'x' | 'X' | '·' => '*',
            '÷' => '/',
            '−' | '–' => '-',
            '²' => '²',
            '³' => '³',
            _ => return None,
        };
        tokens.push(Token::Sign(sign));
        at += letter.len_utf8();
    }
    Some((tokens, units))
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

/// Why there is no number.
enum Stop {
    /// The text ended too early.
    Unfinished,
    Wrong,
    Impossible,
}

impl Parser {
    fn sign(&self) -> Option<char> {
        match self.tokens.get(self.at) {
            Some(&Token::Sign(sign)) => Some(sign),
            _ => None,
        }
    }

    /// Tells as well whether the number was a bare percentage.
    fn atom(&mut self) -> Result<(Number, bool), Stop> {
        let mut number = match self.tokens.get(self.at) {
            None => return Err(Stop::Unfinished),
            Some(&Token::Number(number)) => {
                self.at += 1;
                number
            }
            Some(Token::Sign('(')) => {
                self.at += 1;
                let inner = self.sum()?;
                match self.sign() {
                    Some(')') => self.at += 1,
                    None if self.at == self.tokens.len() => return Err(Stop::Unfinished),
                    _ => return Err(Stop::Wrong),
                }
                inner
            }
            Some(Token::Sign('-')) => {
                self.at += 1;
                return Ok((self.power()?.0.minus(), false));
            }
            Some(Token::Sign('+')) => {
                self.at += 1;
                return self.power();
            }
            Some(_) => return Err(Stop::Wrong),
        };
        let mut percent = false;
        while let Some(sign @ ('%' | '²' | '³')) = self.sign() {
            self.at += 1;
            number = match sign {
                '%' => number.over(Number::Exact(100, 1)),
                '²' => number.power(Number::Exact(2, 1)),
                _ => number.power(Number::Exact(3, 1)),
            }
            .ok_or(Stop::Impossible)?;
            percent = sign == '%';
        }
        Ok((number, percent))
    }

    fn power(&mut self) -> Result<(Number, bool), Stop> {
        let base = self.atom()?;
        if self.sign() != Some('^') {
            return Ok(base);
        }
        self.at += 1;
        let (times, _) = self.power()?;
        Ok((base.0.power(times).ok_or(Stop::Impossible)?, false))
    }

    fn product(&mut self) -> Result<(Number, bool), Stop> {
        let (mut number, mut percent) = self.power()?;
        while let Some(sign @ ('*' | '/')) = self.sign() {
            self.at += 1;
            let (other, _) = self.power()?;
            number = if sign == '*' {
                number.times(other)
            } else {
                number.over(other)
            }
            .ok_or(Stop::Impossible)?;
            percent = false;
        }
        Ok((number, percent))
    }

    fn sum(&mut self) -> Result<Number, Stop> {
        let (mut number, _) = self.product()?;
        while let Some(sign @ ('+' | '-')) = self.sign() {
            self.at += 1;
            let (mut other, percent) = self.product()?;
            if percent {
                // Adding 10 % means a tenth of what was there, as on a pocket calculator.
                other = other.times(number).ok_or(Stop::Impossible)?;
            }
            let other = if sign == '+' { other } else { other.minus() };
            number = number.add(other).ok_or(Stop::Impossible)?;
        }
        Ok(number)
    }
}

/// Reads a whole line as a sum. None when it is something else, which includes a bare number.
pub(crate) fn read(text: &str) -> Option<Sum> {
    let text = text.trim().trim_end_matches('=').trim_end();
    if text.split('-').map(str::len).eq([4, 2, 2]) {
        return None;
    }
    let (tokens, units) = tokens(text)?;
    let numbers = tokens
        .iter()
        .filter(|token| matches!(token, Token::Number(_)))
        .count();
    if numbers == 0 || tokens.len() == 1 && !units {
        return None;
    }
    let count = tokens.len();
    let mut parser = Parser { tokens, at: 0 };
    let (value, waiting) = match parser.sum() {
        Ok(number) if parser.at == count => (Some(number), false),
        Ok(_) | Err(Stop::Wrong) => return None,
        Err(Stop::Impossible) => (None, false),
        Err(Stop::Unfinished) => (None, true),
    };
    // A sign in front of a number asks for nothing yet.
    (count > 2
        || units
        || waiting
        || parser.tokens.contains(&Token::Sign('%'))
        || parser.tokens.contains(&Token::Sign('²')))
    .then_some(Sum { value, waiting })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Option<String> {
        read(text).and_then(|sum| sum.value).map(Number::plain)
    }

    #[test]
    fn sums_follow_the_usual_order() {
        for (text, result) in [
            ("2+2*2", "6"),
            ("(2+2)*2 =", "8"),
            ("3840 / 2.4", "1600"),
            ("1,234,567 + 1", "1234568"),
            ("0.1+0.2", "0.3"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("10 ÷ 4 × 2", "5"),
            ("1/3", "0.333333333333"),
            ("123456789*987654321", "121932631112635269"),
            ("200+10%", "220"),
            ("200-10%", "180"),
            ("15%", "0.15"),
            ("15% of 3000", "450"),
            ("3000의 15%", "450"),
            ("3만 5천 * 12", "420000"),
            ("1억 2천만 / 3", "40000000"),
            ("1만원 + 500원", "10500"),
            ("5 더하기 3", "8"),
            ("2²", "4"),
            ("2x3", "6"),
            ("10-3-2", "5"),
            ("2*(3+4", ""),
        ] {
            let expected = (!result.is_empty()).then(|| result.to_owned());
            assert_eq!(plain(text), expected, "{text}");
        }
    }

    #[test]
    fn other_lines_are_no_sums() {
        for text in [
            "",
            "12",
            "2026-12-18",
            "010-1234-5678",
            "온실",
            "3 4",
            "a+b",
            "report 2+2",
            "5월 3일",
            "-5",
            ")(",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(
            read("2+2*"),
            Some(Sum {
                value: None,
                waiting: true
            })
        );
        assert_eq!(
            read("(3"),
            Some(Sum {
                value: None,
                waiting: true
            })
        );
        assert_eq!(
            read("1/0"),
            Some(Sum {
                value: None,
                waiting: false
            })
        );
    }

    #[test]
    fn results_are_written_for_people() {
        let number = |text: &str| parse_plain(text).unwrap_or(Number::Near(f64::NAN));
        assert_eq!(number("1234567.891").grouped(), "1,234,567.891");
        assert_eq!(number("-1000").grouped(), "-1,000");
        assert_eq!(number("0.00001234").grouped(), "0.00001234");
        assert_eq!(number("0.9999999").grouped(), "1");
        assert_eq!(
            number("123456789").korean().as_deref(),
            Some("1억 2,345만 6,789")
        );
        assert_eq!(number("30000").korean().as_deref(), Some("3만"));
        assert_eq!(number("999").korean(), None);
        assert_eq!(number("1.5").korean(), None);
        assert_eq!(number("1600").spelled().as_deref(), Some("천육백"));
        assert_eq!(number("10000").spelled().as_deref(), Some("만"));
        assert_eq!(
            number("110010001").spelled().as_deref(),
            Some("일억 천일만 일")
        );
        assert_eq!(number("0").spelled().as_deref(), Some("영"));
    }
}
