//! Pydantic's lax-mode checks for the field types the API uses (float, bool, date, str),
//! written from what the real models answer, one input at a time (see rust/equiv/tests/
//! test_validate_equiv.py, which compares them with pydantic itself). Each check returns the
//! converted value or the error `type` string Pydantic would report.

use crate::pyjson::Value;
use crate::text::printable_text;

pub type Verdict<T> = Result<T, &'static str>;

fn is_ascii_digit(c: u32) -> bool {
    (0x30..=0x39).contains(&c)
}

/// float from JSON: numbers, bools and numeric strings; everything else is a type error.
pub fn float_lax(v: &Value) -> Verdict<f64> {
    match v {
        Value::Float(f) => Ok(*f),
        Value::Int(i) => Ok(*i as f64),
        Value::BigInt(d) => {
            let f: f64 = d.parse().unwrap_or(f64::INFINITY);
            if f.is_finite() { Ok(f) } else { Err("float_type") }
        }
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::Str(s) => float_from_str(s).ok_or("float_parsing"),
        _ => Err("float_type"),
    }
}

/// What pydantic does with a string for a float: trim Unicode white space (not U+001C..U+001F,
/// unlike Python's `strip`), allow a single `_` anywhere except first, last or next to another
/// `_` (and only when there was nothing to trim), then the usual decimal syntax (`+5`, `.5`, `5.`, `1e1`, `inf`, `nan`).
fn float_from_str(s: &[u32]) -> Option<f64> {
    let text: String = s.iter().map(|&c| char::from_u32(c)).collect::<Option<String>>()?;
    let trimmed = text.trim();
    if trimmed.len() != text.len() && trimmed.contains('_') {
        return None;
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let mut cleaned = String::with_capacity(chars.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            let first = i == 0;
            let doubled = i > 0 && chars[i - 1] == '_';
            let last_or_before_underscore = i + 1 >= chars.len() || chars[i + 1] == '_';
            if first || doubled || last_or_before_underscore {
                return None;
            }
            continue;
        }
        cleaned.push(c);
    }
    if cleaned.is_empty() || !cleaned.is_ascii() {
        return None;
    }
    cleaned.parse::<f64>().ok()
}

/// A float with `le`/`ge` limits as pydantic checks them: `le` first, then `ge` (so NaN reports `le`).
pub fn bounded(f: f64, lo: f64, hi: f64) -> Verdict<f64> {
    if !(f <= hi) {
        return Err("less_than_equal");
    }
    if !(f >= lo) {
        return Err("greater_than_equal");
    }
    Ok(f)
}

/// bool from JSON: bools, 0/1, 0.0/1.0, and the usual words.
pub fn bool_lax(v: &Value) -> Verdict<bool> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Int(0) => Ok(false),
        Value::Int(1) => Ok(true),
        Value::Int(i) if i64::try_from(*i).is_ok() => Err("bool_parsing"),
        Value::Int(_) | Value::BigInt(_) => Err("bool_type"), // beyond 64 bits
        Value::Float(f) if *f == 0.0 => Ok(false),
        Value::Float(f) if *f == 1.0 => Ok(true),
        // a whole number (that fits 64 bits) other than 0 and 1 is a bad value; a fraction, NaN or a huge
        // number is the wrong kind of thing
        Value::Float(f) if f.fract() == 0.0 && (-9.223372036854775808e18..9.223372036854775808e18).contains(f) => Err("bool_parsing"),
        Value::Float(_) => Err("bool_type"),
        Value::Str(s) => {
            let word: Option<String> = s.iter().map(|&c| char::from_u32(c)).collect();
            match word.map(|w| w.to_lowercase()).as_deref() {
                Some("0" | "off" | "f" | "false" | "n" | "no") => Ok(false),
                Some("1" | "on" | "t" | "true" | "y" | "yes") => Ok(true),
                _ => Err("bool_parsing"),
            }
        }
        _ => Err("bool_type"),
    }
}

/// What pydantic's `str_strip_whitespace` removes: Unicode White_Space at both ends. That is NOT
/// Python's `str.strip()`, which also removes U+001C..U+001F (found while checking the note rule).
pub fn pydantic_strip(s: &[u32]) -> &[u32] {
    let is_ws = |c: &u32| char::from_u32(*c).is_some_and(char::is_whitespace);
    let start = s.iter().position(|c| !is_ws(c));
    let Some(start) = start else { return &[] };
    let end = s.iter().rposition(|c| !is_ws(c)).unwrap();
    &s[start..=end]
}

/// str with the model's `str_strip_whitespace`: the type check, then the strip. A lone surrogate
/// is a `string_unicode` error (it cannot be turned into text).
pub fn str_stripped(v: &Value) -> Verdict<Vec<u32>> {
    match v {
        Value::Str(s) => {
            if s.iter().any(|&c| (0xD800..=0xDFFF).contains(&c)) {
                return Err("string_unicode");
            }
            Ok(pydantic_strip(s).to_vec())
        }
        _ => Err("string_type"),
    }
}

/// A plain `str` field: the type check and the lone-surrogate check, no strip.
pub fn str_raw(v: &Value) -> Verdict<Vec<u32>> {
    match v {
        Value::Str(s) => {
            if s.iter().any(|&c| (0xD800..=0xDFFF).contains(&c)) {
                return Err("string_unicode");
            }
            Ok(s.clone())
        }
        _ => Err("string_type"),
    }
}

/// `Field(max_length=n)` on a string (length in code points).
pub fn max_len(s: &[u32], n: usize) -> Verdict<()> {
    if s.len() > n { Err("string_too_long") } else { Ok(()) }
}

/// `Field(min_length=n)`.
pub fn min_len(s: &[u32], n: usize) -> Verdict<()> {
    if s.len() < n { Err("string_too_short") } else { Ok(()) }
}

/// The text rule as a validator (`value_error` is what a ValueError in a validator becomes).
pub fn printable(s: &[u32]) -> Verdict<()> {
    printable_text(s).map_err(|_| "value_error")
}

// ---- dates ------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap(y) { 29 } else { 28 },
        _ => 0,
    }
}

/// Days since 1970-01-01 for a date (proleptic Gregorian).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// A game date may be at most one day after `today` (the player's clock can be ahead of the server's).
pub fn not_too_far_ahead(d: Date, today: Date) -> Result<Date, &'static str> {
    let limit = civil_from_days(days_from_civil(today.year, today.month, today.day) + 1);
    if d > limit { Err("value_error") } else { Ok(d) }
}

pub fn civil_from_days(z: i64) -> Date {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Date { year: (if m <= 2 { y + 1 } else { y }) as i32, month: m, day: d }
}

const PARSING: &str = "date_from_datetime_parsing";
const INEXACT: &str = "date_from_datetime_inexact";

/// A date from a Unix timestamp, as pydantic reads numbers: above 20 billion the number is
/// milliseconds; the instant must be inside years 0..9999 and exactly midnight UTC.
/// `whole` is the integer part, `fraction` says whether anything follows the point.
fn date_from_timestamp(whole: i128, fraction: bool, millis: bool) -> Verdict<Date> {
    let (secs, extra) = if millis { (whole.div_euclid(1000), fraction || whole.rem_euclid(1000) != 0) } else { (whole, fraction) };
    // years 0000-01-01 .. 9999-12-31
    if !(-62_167_219_200..=253_402_300_799).contains(&secs) {
        return Err(PARSING);
    }
    if extra || secs.rem_euclid(86_400) != 0 {
        return Err(INEXACT);
    }
    Ok(civil_from_days(secs.div_euclid(86_400) as i64))
}

fn digits(s: &[u32], range: std::ops::Range<usize>) -> Option<u32> {
    let part = s.get(range)?;
    if part.iter().all(|&c| is_ascii_digit(c)) {
        Some(part.iter().fold(0u32, |a, &c| a * 10 + (c - 0x30)))
    } else {
        None
    }
}

/// date from a string: `YYYY-MM-DD`, or that followed by a time that is exactly midnight (the zone
/// offset is ignored, only the clock fields count), or a plain number read as a timestamp.
fn date_from_str(s: &[u32]) -> Verdict<Date> {
    let dashed = s.len() >= 10 && s[4] == '-' as u32 && s[7] == '-' as u32 && digits(s, 0..4).is_some() && digits(s, 5..7).is_some() && digits(s, 8..10).is_some();
    if !dashed {
        return numeric_string_date(s);
    }
    let (y, m, d) = (digits(s, 0..4).unwrap(), digits(s, 5..7).unwrap(), digits(s, 8..10).unwrap());
    // year 0 counts as a leap year; a bad month or day is a parsing error, a good one with year 0 is not a date
    if m == 0 || m > 12 || d == 0 || d > days_in_month(y as i32, m) {
        return Err(PARSING);
    }
    if y == 0 {
        return Err("date_parsing");
    }
    let date = Date { year: y as i32, month: m, day: d };
    if s.len() == 10 {
        return Ok(date);
    }
    // separator: T, t, _ or one space
    if !matches!(char::from_u32(s[10]), Some('T' | 't' | '_' | ' ')) {
        return Err(PARSING);
    }
    let (Some(hh), Some(mm)) = (digits(s, 11..13), digits(s, 14..16)) else { return Err(PARSING) };
    if s.get(13) != Some(&(':' as u32)) || hh > 23 || mm > 59 {
        return Err(PARSING);
    }
    let mut i = 16;
    let mut seconds = 0;
    let mut fraction_zero = true;
    if s.get(i) == Some(&(':' as u32)) {
        let Some(ss) = digits(s, i + 1..i + 3) else { return Err(PARSING) };
        if ss > 59 {
            return Err(PARSING);
        }
        seconds = ss;
        i += 3;
        if s.get(i) == Some(&('.' as u32)) {
            let start = i + 1;
            let mut j = start;
            while s.get(j).is_some_and(|&c| is_ascii_digit(c)) {
                if s[j] != '0' as u32 {
                    fraction_zero = false;
                }
                j += 1;
            }
            if j == start {
                return Err(PARSING);
            }
            i = j;
        }
    }
    // zone: nothing, Z/z, +HH:MM or +HHMM (also with -)
    let rest: Vec<u32> = s[i..].to_vec();
    let zone_ok = match rest.as_slice() {
        [] => true,
        [z] if *z == 'Z' as u32 || *z == 'z' as u32 => true,
        [sign, ..] if *sign == '+' as u32 || *sign == '-' as u32 => {
            let (zh, zm) = match rest.len() {
                6 if rest[3] == ':' as u32 => (digits(&rest, 1..3), digits(&rest, 4..6)),
                5 => (digits(&rest, 1..3), digits(&rest, 3..5)),
                _ => (None, None),
            };
            matches!((zh, zm), (Some(h), Some(m)) if h <= 23 && m <= 59)
        }
        _ => false,
    };
    if !zone_ok {
        return Err(PARSING);
    }
    if hh == 0 && mm == 0 && seconds == 0 && fraction_zero {
        Ok(date)
    } else {
        Err(INEXACT)
    }
}

/// A string that is only a number (`"86400"`, `"+5"`, `".5"`, `"5."`): read as a timestamp.
fn numeric_string_date(s: &[u32]) -> Verdict<Date> {
    let text: String = s.iter().filter_map(|&c| char::from_u32(c)).collect();
    if text.chars().count() != s.len() {
        return Err(PARSING);
    }
    let body = text.strip_prefix(['+', '-']).unwrap_or(&text);
    let (int_part, frac_part) = match body.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (body, None),
    };
    let all_digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(int_part) || !frac_part.is_none_or(all_digits) || (int_part.is_empty() && frac_part.is_none_or(str::is_empty)) {
        return Err(PARSING);
    }
    let negative = text.starts_with('-');
    let int_value: i128 = if int_part.is_empty() { 0 } else { int_part.parse().map_err(|_| PARSING)? };
    if int_value > i64::MAX as i128 {
        return Err(PARSING);
    }
    let millis = int_value > 20_000_000_000;
    let mut whole = int_value;
    let fraction = match frac_part {
        None => false,
        Some(f) if millis => f.bytes().any(|b| b != b'0'),
        Some(f) => {
            // seconds are kept to the microsecond: the 7th decimal digit rounds half up
            let padded: String = f.chars().chain(std::iter::repeat('0')).take(7).collect();
            let tenth_micro: i128 = padded.parse().unwrap_or(0);
            let micro = (tenth_micro + 5) / 10;
            if micro >= 1_000_000 {
                whole += 1;
            }
            micro % 1_000_000 != 0
        }
    };
    let whole = if negative { -whole } else { whole };
    date_from_timestamp(whole, fraction, millis)
}

fn date_from_float(f: f64) -> Verdict<Date> {
    if !f.is_finite() {
        return Err(PARSING);
    }
    let millis = f.abs() > 20_000_000_000.0;
    if f.abs() >= 9.2e18 {
        return Err(PARSING);
    }
    if millis {
        let whole = f.floor();
        return date_from_timestamp(whole as i128, f != whole, true);
    }
    // seconds are kept to the microsecond (rounded); tiny negative fractions behave differently in
    // pydantic and are not copied (a known, documented difference)
    let magnitude = f.abs();
    let mut secs = magnitude.floor();
    let micro = ((magnitude - secs) * 1e6).round();
    if micro >= 1e6 {
        secs += 1.0;
    }
    let inexact = micro % 1e6 != 0.0;
    let signed = if f < 0.0 { -secs } else { secs };
    date_from_timestamp(signed as i128, inexact, false)
}

pub fn date_lax(v: &Value) -> Verdict<Date> {
    match v {
        Value::Str(s) => date_from_str(s),
        Value::Int(i) if i64::try_from(*i).is_ok() => date_from_timestamp(*i, false, i.abs() > 20_000_000_000),
        Value::Int(_) | Value::BigInt(_) => Err(PARSING),
        Value::Float(f) => date_from_float(*f),
        _ => Err("date_type"),
    }
}

// ---- integers from text (path and query values) ---------------------------------------------------

/// int from a string, as pydantic reads path and query values: trimmed, optional sign, digits with
/// single underscores between them, and a fraction that is all zeros (`"5.0"`). Returns the digits
/// as a number (any size), or the error type.
pub fn int_from_str(text: &str) -> Verdict<i128> {
    let t = text.trim();
    let (negative, body) = match t.as_bytes().first() {
        Some(b'+') => (false, &t[1..]),
        Some(b'-') => (true, &t[1..]),
        _ => (false, t),
    };
    let (int_part, frac_part) = match body.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (body, None),
    };
    let underscores_ok = |p: &str| {
        !p.is_empty()
            && p.bytes().all(|b| b.is_ascii_digit() || b == b'_')
            && !p.starts_with('_')
            && !p.ends_with('_')
            && !p.contains("__")
    };
    if !underscores_ok(int_part) {
        return Err("int_parsing");
    }
    if let Some(f) = frac_part {
        if f.is_empty() || !f.bytes().all(|b| b == b'0') {
            return Err("int_parsing");
        }
    }
    let digits: String = int_part.chars().filter(|c| *c != '_').collect();
    match digits.parse::<i128>() {
        Ok(n) => Ok(if negative { -n } else { n }),
        // too many digits for 128 bits: far beyond any limit, and the sign tells which one
        Err(_) => Ok(if negative { i128::MIN } else { i128::MAX }),
    }
}

/// `Path(ge=lo, le=hi)` or `Query(ge=..., le=...)` for an integer: `le` first, then `ge`.
pub fn int_bounded(n: i128, lo: i128, hi: i128) -> Verdict<i128> {
    if n > hi {
        return Err("less_than_equal");
    }
    if n < lo {
        return Err("greater_than_equal");
    }
    Ok(n)
}

/// int from JSON in lax mode (a `Count` field): ints, bools (as 0/1), floats that are whole numbers, and
/// numeric strings. A fraction is `int_from_float`; anything else that is not a number is `int_type`.
pub fn int_lax(v: &Value) -> Verdict<i128> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::BigInt(d) => Ok(if d.starts_with('-') { i128::MIN } else { i128::MAX }),
        Value::Bool(b) => Ok(*b as i128),
        Value::Float(f) if !f.is_finite() => Err("finite_number"),
        Value::Float(f) if f.fract() != 0.0 => Err("int_from_float"),
        // a whole number beyond 64 bits cannot be an int here
        Value::Float(f) if f.abs() >= 9.223372036854775808e18 => Err("int_parsing_size"),
        Value::Float(f) => Ok(*f as i128),
        Value::Str(s) => {
            let text: Option<String> = s.iter().map(|&c| char::from_u32(c)).collect();
            text.ok_or("int_parsing").and_then(|t| int_from_str(&t))
        }
        _ => Err("int_type"),
    }
}
