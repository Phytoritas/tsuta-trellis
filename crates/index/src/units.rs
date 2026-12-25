//! Measures from one unit to another.

use crate::sum::{Number, number_at};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Measure {
    Length,
    Area,
    Weight,
    Volume,
    Heat,
    Speed,
    Data,
    Time,
    Pressure,
    Energy,
}

/// Names in lower case, the first is shown. A value times the factor plus the shift gives the base.
struct Unit {
    names: &'static [&'static str],
    measure: Measure,
    factor: f64,
    shift: f64,
    /// What people here want to know when they name only this unit.
    usual: Option<&'static str>,
}

const fn unit(
    measure: Measure,
    factor: f64,
    names: &'static [&'static str],
    usual: Option<&'static str>,
) -> Unit {
    Unit {
        names,
        measure,
        factor,
        shift: 0.0,
        usual,
    }
}

const UNITS: &[Unit] = &[
    unit(Measure::Length, 0.001, &["mm", "밀리미터", "밀리"], None),
    unit(
        Measure::Length,
        0.01,
        &["cm", "센티미터", "센치", "센티"],
        None,
    ),
    unit(
        Measure::Length,
        1.0,
        &["m", "미터", "meters", "meter"],
        None,
    ),
    unit(
        Measure::Length,
        1000.0,
        &["km", "킬로미터", "kilometers", "kilometer"],
        None,
    ),
    unit(
        Measure::Length,
        1e-6,
        &["µm", "μm", "um", "마이크로미터"],
        None,
    ),
    unit(
        Measure::Length,
        0.0254,
        &["in", "인치", "inches", "inch"],
        Some("cm"),
    ),
    unit(
        Measure::Length,
        0.3048,
        &["ft", "피트", "feet", "foot"],
        Some("m"),
    ),
    unit(
        Measure::Length,
        0.9144,
        &["yd", "야드", "yards", "yard"],
        Some("m"),
    ),
    unit(
        Measure::Length,
        1609.344,
        &["mi", "마일", "miles", "mile"],
        Some("km"),
    ),
    unit(
        Measure::Area,
        1.0,
        &["m²", "㎡", "m2", "제곱미터", "제곱 미터", "평방미터"],
        None,
    ),
    unit(Measure::Area, 1e-4, &["cm²", "cm2", "제곱센티미터"], None),
    unit(Measure::Area, 400.0 / 121.0, &["평"], Some("m²")),
    unit(
        Measure::Area,
        10_000.0,
        &["ha", "헥타르", "hectares", "hectare"],
        Some("평"),
    ),
    unit(Measure::Area, 100.0, &["a", "아르"], None),
    unit(Measure::Area, 1e6, &["km²", "km2", "제곱킬로미터"], None),
    unit(
        Measure::Area,
        4_046.856_422_4,
        &["ac", "에이커", "acres", "acre"],
        Some("ha"),
    ),
    unit(Measure::Weight, 1e-6, &["mg", "밀리그램"], None),
    unit(
        Measure::Weight,
        1e-9,
        &["µg", "μg", "ug", "마이크로그램"],
        None,
    ),
    unit(
        Measure::Weight,
        0.001,
        &["g", "그램", "grams", "gram"],
        None,
    ),
    unit(Measure::Weight, 1.0, &["kg", "킬로그램", "킬로"], None),
    unit(Measure::Weight, 1000.0, &["t", "톤", "tons", "ton"], None),
    unit(
        Measure::Weight,
        0.453_592_37,
        &["lb", "파운드", "pounds", "pound", "lbs"],
        Some("kg"),
    ),
    unit(
        Measure::Weight,
        0.028_349_523_125,
        &["oz", "온스", "ounces", "ounce"],
        Some("g"),
    ),
    unit(Measure::Weight, 0.6, &["근"], Some("kg")),
    unit(Measure::Weight, 0.00375, &["돈"], Some("g")),
    unit(
        Measure::Volume,
        1e-6,
        &["µl", "μl", "ul", "마이크로리터"],
        None,
    ),
    unit(Measure::Volume, 0.001, &["ml", "밀리리터", "cc"], None),
    unit(
        Measure::Volume,
        1.0,
        &["l", "리터", "liters", "liter"],
        None,
    ),
    unit(Measure::Volume, 1000.0, &["m³", "m3", "세제곱미터"], None),
    unit(
        Measure::Volume,
        3.785_411_784,
        &["gal", "갤런", "gallons", "gallon"],
        Some("l"),
    ),
    unit(
        Measure::Volume,
        0.236_588_236_5,
        &["cup", "컵", "cups"],
        Some("ml"),
    ),
    Unit {
        names: &["°c", "℃", "섭씨", "c", "도"],
        measure: Measure::Heat,
        factor: 1.0,
        shift: 273.15,
        usual: Some("°f"),
    },
    Unit {
        names: &["°f", "℉", "화씨", "f"],
        measure: Measure::Heat,
        factor: 5.0 / 9.0,
        shift: 459.67 * 5.0 / 9.0,
        usual: Some("°c"),
    },
    unit(Measure::Heat, 1.0, &["k", "켈빈", "kelvin"], None),
    unit(
        Measure::Speed,
        1.0 / 3.6,
        &["km/h", "kph", "킬로미터매시"],
        None,
    ),
    unit(Measure::Speed, 1.0, &["m/s", "초속"], Some("km/h")),
    unit(Measure::Speed, 0.44704, &["mph"], Some("km/h")),
    unit(Measure::Data, 1.0, &["b", "바이트", "bytes", "byte"], None),
    unit(Measure::Data, 1024.0, &["kb", "킬로바이트"], None),
    unit(
        Measure::Data,
        1_048_576.0,
        &["mb", "메가바이트", "메가"],
        None,
    ),
    unit(
        Measure::Data,
        1_073_741_824.0,
        &["gb", "기가바이트", "기가"],
        None,
    ),
    unit(
        Measure::Data,
        1_099_511_627_776.0,
        &["tb", "테라바이트", "테라"],
        None,
    ),
    unit(
        Measure::Time,
        1.0,
        &["초", "s", "sec", "seconds", "second"],
        None,
    ),
    unit(
        Measure::Time,
        60.0,
        &["분", "min", "minutes", "minute"],
        None,
    ),
    unit(Measure::Time, 3600.0, &["시간", "h", "hours", "hour"], None),
    unit(Measure::Time, 86_400.0, &["일", "d", "days", "day"], None),
    unit(Measure::Time, 604_800.0, &["주", "weeks", "week"], None),
    unit(Measure::Pressure, 1.0, &["pa", "파스칼"], None),
    unit(
        Measure::Pressure,
        100.0,
        &["hpa", "헥토파스칼", "mbar"],
        None,
    ),
    unit(Measure::Pressure, 1000.0, &["kpa", "킬로파스칼"], None),
    unit(Measure::Pressure, 1e6, &["mpa", "메가파스칼"], None),
    unit(Measure::Pressure, 1e5, &["bar", "바"], Some("kpa")),
    unit(Measure::Pressure, 101_325.0, &["atm", "기압"], Some("kpa")),
    unit(Measure::Pressure, 6_894.757_293_168, &["psi"], Some("kpa")),
    unit(Measure::Energy, 1.0, &["j", "줄"], None),
    unit(Measure::Energy, 1000.0, &["kj", "킬로줄"], None),
    unit(Measure::Energy, 1e6, &["mj", "메가줄"], None),
    unit(
        Measure::Energy,
        4184.0,
        &["kcal", "칼로리", "킬로칼로리"],
        Some("kj"),
    ),
    unit(Measure::Energy, 3.6e6, &["kwh", "킬로와트시"], Some("mj")),
];

/// A measure in two units.
#[derive(Clone, Debug, PartialEq)]
pub struct Converted {
    pub from: Number,
    pub from_unit: String,
    pub to: Number,
    pub to_unit: String,
}

fn unit_at(text: &str) -> Option<(&'static Unit, usize)> {
    let mut best: Option<(&Unit, usize)> = None;
    for unit in UNITS {
        for name in unit.names {
            if text.starts_with(name) && best.is_none_or(|(_, length)| name.len() > length) {
                best = Some((unit, name.len()));
            }
        }
    }
    let (_, length) = best?;
    // "5 grapes" are not five grams.
    let latin = |letter: char| letter.is_ascii_alphanumeric();
    let before = text[..length].chars().last()?;
    let after = text[length..].chars().next();
    (!(latin(before) && after.is_some_and(latin))).then_some(())?;
    best
}

/// Units in the way people write them.
fn shown(unit: &Unit) -> String {
    match unit.names[0] {
        "°c" => "°C".into(),
        "°f" => "°F".into(),
        "k" => "K".into(),
        "l" => "L".into(),
        "ml" => "mL".into(),
        "µl" => "µL".into(),
        "b" | "kb" | "mb" | "gb" | "tb" => unit.names[0].to_uppercase(),
        "pa" => "Pa".into(),
        "hpa" => "hPa".into(),
        "kpa" => "kPa".into(),
        "mpa" => "MPa".into(),
        "j" => "J".into(),
        "kj" => "kJ".into(),
        "mj" => "MJ".into(),
        "kwh" => "kWh".into(),
        name => name.into(),
    }
}

/// Reads "10평", "3 ft to m" or "70kg을 파운드로".
pub(crate) fn read(text: &str) -> Option<Converted> {
    let text = text.trim().to_lowercase();
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, &text[..]), |rest| (true, rest));
    let (from, length, _) = number_at(digits)?;
    let from = if negative {
        Number::from_f64(-from.value())?
    } else {
        from
    };
    let (unit, taken) = unit_at(digits[length..].trim_start())?;
    let mut rest = digits[length..].trim_start()[taken..].trim();
    for link in ["을", "를", "은", "는", "in ", "to ", "as ", "->", "→", "="] {
        rest = rest.strip_prefix(link).unwrap_or(rest).trim_start();
    }
    let target = if rest.is_empty() {
        unit_at(unit.usual?)?.0
    } else {
        let (target, taken) = unit_at(rest)?;
        let end = rest[taken..].trim().trim_end_matches('?');
        if !matches!(end, "" | "로" | "으로" | "는" | "은" | "로는" | "으로는") {
            return None;
        }
        target
    };
    if target.measure != unit.measure || std::ptr::eq(target, unit) {
        return None;
    }
    let base = from.value() * unit.factor + unit.shift;
    Some(Converted {
        from,
        from_unit: shown(unit),
        to: Number::from_f64((base - target.shift) / target.factor)?,
        to_unit: shown(target),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_change_their_unit() {
        for (text, result) in [
            ("10평", "33.057851 m²"),
            ("3 ft to m", "0.9144 m"),
            ("70kg을 파운드로", "154.323584 lb"),
            ("100°F", "37.777778 °C"),
            ("25도 화씨로", "77 °F"),
            ("-40 c in f", "-40 °F"),
            ("1.5GB to MB", "1,536 MB"),
            ("90분 시간", "1.5 시간"),
            ("0.8 MPa bar", "8 bar"),
            ("1만 m2 ha", "1 ha"),
        ] {
            let read = read(text).map(|read| format!("{} {}", read.to.grouped(), read.to_unit));
            assert_eq!(read.as_deref(), Some(result), "{text}");
        }
        for text in [
            "5g",
            "10 grapes",
            "3 m kg",
            "5 m m",
            "온실 3m",
            "3일",
            "12",
            "100 m 달리기",
            "2 c++",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
