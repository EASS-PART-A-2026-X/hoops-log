//! The wording of pydantic's validation errors (`msg`). The browser shows these to the player ("Please fix:
//! game_date: ..."), so they have to read the same on both servers. Checked against the real models by the
//! Python-against-Rust fuzzer (it compares the whole 422 body) and `rust/equiv/tests/test_messages_equiv.py`.

use crate::pyjson::Value;
use crate::text::printable_text;

/// What a message needs to know about the field it is about.
#[derive(Clone, Copy, Default)]
pub struct Ctx<'a> {
    /// `Field(ge=...)` / `Field(le=...)`, written as pydantic prints them (`0`, `50`, `100`).
    pub ge: Option<&'a str>,
    pub le: Option<&'a str>,
    pub min_len: Option<usize>,
    pub max_len: Option<usize>,
    /// The text after "Value error, ", or the reason after a date message.
    pub detail: Option<&'a str>,
}

pub const NONE: Ctx<'static> = Ctx { ge: None, le: None, min_len: None, max_len: None, detail: None };

pub fn bounds<'a>(ge: &'a str, le: &'a str) -> Ctx<'a> {
    Ctx { ge: Some(ge), le: Some(le), ..NONE }
}

pub fn length(min: usize, max: usize) -> Ctx<'static> {
    Ctx { min_len: Some(min), max_len: Some(max), ..NONE }
}

pub fn detail(text: &str) -> Ctx<'_> {
    Ctx { detail: Some(text), ..NONE }
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("{n} {one}") } else { format!("{n} {one}s") }
}

/// The message pydantic gives for an error of this type.
pub fn message(typ: &str, c: &Ctx) -> String {
    let d = c.detail.unwrap_or("");
    match typ {
        "missing" => "Field required".into(),
        "extra_forbidden" => "Extra inputs are not permitted".into(),
        "float_parsing" => "Input should be a valid number, unable to parse string as a number".into(),
        "float_type" => "Input should be a valid number".into(),
        "int_parsing" => "Input should be a valid integer, unable to parse string as an integer".into(),
        "int_type" => "Input should be a valid integer".into(),
        "int_from_float" => "Input should be a valid integer, got a number with a fractional part".into(),
        "int_parsing_size" => "Unable to parse input string as an integer, exceeds maximum size".into(),
        "finite_number" => "Input should be a finite number".into(),
        "greater_than_equal" => format!("Input should be greater than or equal to {}", c.ge.unwrap_or("0")),
        "less_than_equal" => format!("Input should be less than or equal to {}", c.le.unwrap_or("0")),
        "bool_parsing" => "Input should be a valid boolean, unable to interpret input".into(),
        "bool_type" => "Input should be a valid boolean".into(),
        "date_type" => "Input should be a valid date".into(),
        "date_parsing" => format!("Input should be a valid date in the format YYYY-MM-DD, {d}"),
        "date_from_datetime_parsing" => format!("Input should be a valid date or datetime, {d}"),
        "date_from_datetime_inexact" => "Datetimes provided to dates should have zero time - e.g. be exact dates".into(),
        "string_type" => "Input should be a valid string".into(),
        "string_unicode" => "Input should be a valid string, unable to parse raw data as a unicode string".into(),
        "string_too_long" => format!("String should have at most {} characters", c.max_len.unwrap_or(0)),
        "string_too_short" => format!("String should have at least {}", plural(c.min_len.unwrap_or(0), "character")),
        "string_pattern_mismatch" => format!("String should match pattern '{d}'"),
        "value_error" => format!("Value error, {d}"),
        "literal_error" => format!("Input should be {d}"),
        "model_type" => format!("Input should be a valid dictionary or instance of {d}"),
        "model_attributes_type" => "Input should be a valid dictionary or object to extract fields from".into(),
        "list_type" => "Input should be a valid list".into(),
        "json_invalid" => "JSON decode error".into(),
        other => other.to_string(),
    }
}

/// "List should have at most 12 items after validation, not 13".
pub fn list_length(typ: &str, bound: usize, actual: usize) -> String {
    if typ == "too_short" {
        format!("List should have at least {} after validation, not {actual}", plural(bound, "item"))
    } else {
        format!("List should have at most {} after validation, not {actual}", plural(bound, "item"))
    }
}

/// Why the text rule refuses a text (the sentence the backend's `printable_text` raises), or None when it is fine.
pub fn text_rule(cps: &[u32]) -> Option<&'static str> {
    printable_text(cps).err().map(|e| e.message())
}

// ---- the reason after a date message ------------------------------------------------------------------

fn digit(c: u32) -> bool {
    (0x30..=0x39).contains(&c)
}

fn all_digits(s: &[u32]) -> bool {
    s.iter().all(|&c| digit(c))
}

fn num(s: &[u32]) -> u32 {
    s.iter().fold(0, |a, &c| a * 10 + (c - 0x30))
}

/// The reason speedate gives when a string is not a date or a datetime, found by walking the text in the
/// order it does: year, month, day, the separator, hour, minute, second, fraction, time zone.
pub fn date_detail(s: &[u32]) -> String {
    let short = || "input is too short".to_string();
    if s.len() < 10 {
        return short();
    }
    let ch = |i: usize| s.get(i).copied();
    if !all_digits(&s[0..4]) {
        return "invalid character in year".into();
    }
    if ch(4) != Some('-' as u32) {
        return "invalid date separator, expected `-`".into();
    }
    if !all_digits(&s[5..7]) {
        return "invalid character in month".into();
    }
    let month = num(&s[5..7]);
    if !(1..=12).contains(&month) {
        return "month value is outside expected range of 1-12".into();
    }
    if ch(7) != Some('-' as u32) {
        return "invalid date separator, expected `-`".into();
    }
    if !all_digits(&s[8..10]) {
        return "invalid character in day".into();
    }
    let (year, day) = (num(&s[0..4]), num(&s[8..10]));
    let dim = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        _ => 28,
    };
    if day == 0 || day > dim {
        return "day value is outside expected range".into();
    }
    if s.len() == 10 {
        return "year 0 is out of range".into(); // only a date of year 0 gets here
    }
    if !matches!(char::from_u32(s[10]), Some('T' | 't' | '_' | ' ')) {
        return "invalid datetime separator, expected `T`, `t`, `_` or space".into();
    }
    if s.len() < 16 {
        return short();
    }
    if !all_digits(&s[11..13]) {
        return "invalid character in hour".into();
    }
    if ch(13) != Some(':' as u32) {
        return "invalid time separator, expected `:`".into();
    }
    if !all_digits(&s[14..16]) {
        return "invalid character in minute".into();
    }
    if num(&s[11..13]) > 23 {
        return "hour value is outside expected range of 0-23".into();
    }
    if num(&s[14..16]) > 59 {
        return "minute value is outside expected range of 0-59".into();
    }
    let mut i = 16;
    if ch(i) == Some(':' as u32) {
        if s.len() < i + 3 {
            return short();
        }
        if !all_digits(&s[i + 1..i + 3]) {
            return "invalid character in second".into();
        }
        if num(&s[i + 1..i + 3]) > 59 {
            return "second value is outside expected range of 0-59".into();
        }
        i += 3;
        if ch(i) == Some('.' as u32) {
            let start = i + 1;
            let mut j = start;
            while ch(j).is_some_and(digit) {
                j += 1;
            }
            if j == start {
                return "second fraction digits missing after `.`".into();
            }
            i = j;
        }
    }
    match ch(i) {
        None => "unexpected extra characters at the end of the input".into(), // not reached for a text that parsed
        Some(c) if c == 'Z' as u32 || c == 'z' as u32 => "unexpected extra characters at the end of the input".into(),
        Some(c) if c == '+' as u32 || c == '-' as u32 => {
            let rest = &s[i + 1..];
            if rest.len() < 2 || !all_digits(&rest[0..2]) {
                return "invalid timezone hour".into();
            }
            if num(&rest[0..2]) > 23 {
                return "timezone hour value is outside expected range of 0-23".into();
            }
            let rest = if rest.get(2) == Some(&(':' as u32)) { &rest[3..] } else { &rest[2..] };
            if rest.len() < 2 || !all_digits(&rest[0..2]) {
                return "invalid timezone minute".into();
            }
            if num(&rest[0..2]) > 59 {
                return "timezone minute value is outside expected range of 0-59".into();
            }
            "unexpected extra characters at the end of the input".into()
        }
        Some(_) => "invalid timezone sign".into(),
    }
}

/// The full message for a date error of this `typ` about this value.
pub fn date_message(v: &Value, typ: &str) -> String {
    let reason = match (typ, v) {
        ("date_parsing", _) => "year 0 is out of range".to_string(),
        (_, Value::Str(s)) => {
            // a string that is a plain number (a leading sign, digits, at most one point) is read as a timestamp first;
            // one with more than 19 digits does not fit and is read as a date (and fails there)
            let body = match s.first().copied() {
                Some(c) if c == '+' as u32 || c == '-' as u32 => &s[1..],
                _ => &s[..],
            };
            let points = body.iter().filter(|&&c| c == '.' as u32).count();
            let numeric = !body.is_empty() && points <= 1 && body.iter().all(|&c| digit(c) || c == '.' as u32) && body.iter().any(|&c| digit(c));
            if numeric && body.iter().filter(|&&c| digit(c)).count() <= 19 {
                if s.first() == Some(&('-' as u32)) {
                    "dates before 0000 are not supported as unix timestamps".to_string()
                } else {
                    "dates after 9999 are not supported as unix timestamps".to_string()
                }
            } else {
                date_detail(s)
            }
        }
        (_, Value::Float(f)) if f.is_nan() => "NaN values not permitted".into(),
        (_, Value::Float(f)) if f.is_infinite() => "Infinity values not permitted".into(),
        (_, Value::Float(f)) if *f < 0.0 => "dates before 0000 are not supported as unix timestamps".into(),
        (_, Value::Int(i)) if *i < 0 => "dates before 0000 are not supported as unix timestamps".into(),
        _ => "dates after 9999 are not supported as unix timestamps".into(),
    };
    message(typ, &detail(&reason))
}
