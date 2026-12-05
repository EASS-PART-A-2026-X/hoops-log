//! Python's `json.loads`, including its quirks, so the Rust server accepts and refuses exactly what
//! the FastAPI backend does: `NaN`, `Infinity` and `-Infinity` are accepted, lone surrogates in
//! `\ud800` escapes are kept, the last of two equal keys wins, big integers stay exact, and every
//! error carries the same character position (`JSONDecodeError.pos`) and message text.
//!
//! The scanner follows CPython's accelerated one (`Modules/_json.c`), which is what runs by default.
//! Input is a slice of code points (a Python `str`); `parse_bytes` does the bytes-to-`str` step the
//! way `json.loads(bytes)` does.

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// An integer that fits in 128 bits.
    Int(i128),
    /// An integer too big for that: its decimal digits (with a leading `-` when negative).
    BigInt(String),
    Float(f64),
    /// Code points (a lone surrogate is a code point here).
    Str(Vec<u32>),
    Array(Vec<Value>),
    /// Insertion order of first appearance; a repeated key keeps its first place and its last value.
    Object(Vec<(Vec<u32>, Value)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub msg: String,
    /// Index of the code point where Python reports the error.
    pub pos: usize,
}

fn err<T>(msg: &str, pos: usize) -> Result<T, ParseError> {
    Err(ParseError { msg: msg.to_string(), pos })
}

struct Scanner<'a> {
    s: &'a [u32],
    depth: std::cell::Cell<usize>,
}

/// Python gives up on very deep nesting with a RecursionError (the server answers 400 for it); the
/// exact depth depends on the interpreter, so this is only a stand-in that keeps the stack safe.
pub const MAX_DEPTH: usize = 900;
pub const RECURSION: &str = "RecursionError";

const WS: [u32; 4] = [0x20, 0x09, 0x0A, 0x0D];

impl Scanner<'_> {
    fn at(&self, i: usize) -> Option<u32> {
        self.s.get(i).copied()
    }

    fn skip_ws(&self, mut i: usize) -> usize {
        while self.at(i).is_some_and(|c| WS.contains(&c)) {
            i += 1;
        }
        i
    }

    fn starts_with(&self, i: usize, word: &str) -> bool {
        word.chars().enumerate().all(|(k, c)| self.at(i + k) == Some(c as u32))
    }

    /// `scan_once`: Ok(None) is Python's StopIteration (no value starts here).
    fn scan_once(&self, idx: usize) -> Result<Option<(Value, usize)>, ParseError> {
        let Some(c) = self.at(idx) else { return Ok(None) };
        match char::from_u32(c) {
            Some('"') => self.scan_string(idx + 1).map(|(s, end)| Some((Value::Str(s), end))),
            Some(open @ ('{' | '[')) => {
                if self.depth.get() >= MAX_DEPTH {
                    return err(RECURSION, idx);
                }
                self.depth.set(self.depth.get() + 1);
                let r = if open == '{' { self.object(idx + 1) } else { self.array(idx + 1) };
                self.depth.set(self.depth.get() - 1);
                r.map(Some)
            }
            Some('n') if self.starts_with(idx, "null") => Ok(Some((Value::Null, idx + 4))),
            Some('t') if self.starts_with(idx, "true") => Ok(Some((Value::Bool(true), idx + 4))),
            Some('f') if self.starts_with(idx, "false") => Ok(Some((Value::Bool(false), idx + 5))),
            Some('N') if self.starts_with(idx, "NaN") => Ok(Some((Value::Float(f64::NAN), idx + 3))),
            Some('I') if self.starts_with(idx, "Infinity") => Ok(Some((Value::Float(f64::INFINITY), idx + 8))),
            Some('-') if self.starts_with(idx, "-Infinity") => Ok(Some((Value::Float(f64::NEG_INFINITY), idx + 9))),
            _ => Ok(self.number(idx)),
        }
    }

    /// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?`
    fn number(&self, idx: usize) -> Option<(Value, usize)> {
        let digit = |i: usize| self.at(i).is_some_and(|c| (0x30..=0x39).contains(&c));
        let mut i = idx;
        if self.at(i) == Some('-' as u32) {
            i += 1;
        }
        if self.at(i) == Some('0' as u32) {
            i += 1;
        } else if self.at(i).is_some_and(|c| (0x31..=0x39).contains(&c)) {
            while digit(i) {
                i += 1;
            }
        } else {
            return None;
        }
        let int_end = i;
        let mut is_float = false;
        if self.at(i) == Some('.' as u32) && digit(i + 1) {
            i += 1;
            while digit(i) {
                i += 1;
            }
            is_float = true;
        }
        if matches!(self.at(i), Some(0x65 | 0x45)) {
            let mut j = i + 1;
            if matches!(self.at(j), Some(0x2B | 0x2D)) {
                j += 1;
            }
            if digit(j) {
                while digit(j) {
                    j += 1;
                }
                i = j;
                is_float = true;
            }
        }
        let text: String = self.s[idx..i].iter().map(|&c| char::from_u32(c).unwrap()).collect();
        if is_float {
            return Some((Value::Float(text.parse::<f64>().unwrap_or(f64::NAN)), i));
        }
        let digits = &text[..];
        let value = match digits.parse::<i128>() {
            Ok(n) => Value::Int(n),
            Err(_) => Value::BigInt(digits.to_string()),
        };
        let _ = int_end;
        Some((value, i))
    }

    /// `scanstring_unicode` of `_json.c` (strict): `end` is the index just after the opening quote.
    fn scan_string(&self, mut end: usize) -> Result<(Vec<u32>, usize), ParseError> {
        let len = self.s.len();
        let begin = end - 1;
        let mut out: Vec<u32> = Vec::new();
        loop {
            // plain characters up to the next quote or backslash; a control character is refused
            let mut next = end;
            let mut stop = 0u32;
            while next < len {
                let d = self.s[next];
                stop = d;
                if d == '"' as u32 || d == '\\' as u32 {
                    break;
                }
                if d <= 0x1F {
                    return err("Invalid control character at", next);
                }
                next += 1;
            }
            let c = if next < len { stop } else { 0 };
            if c != '"' as u32 && c != '\\' as u32 {
                return err("Unterminated string starting at", begin);
            }
            out.extend_from_slice(&self.s[end..next]);
            next += 1;
            if c == '"' as u32 {
                return Ok((out, next));
            }
            if next == len {
                return err("Unterminated string starting at", begin);
            }
            let esc = self.s[next];
            if esc != 'u' as u32 {
                end = next + 1;
                let ch = match char::from_u32(esc) {
                    Some('"') => 0x22,
                    Some('\\') => 0x5C,
                    Some('/') => 0x2F,
                    Some('b') => 0x08,
                    Some('f') => 0x0C,
                    Some('n') => 0x0A,
                    Some('r') => 0x0D,
                    Some('t') => 0x09,
                    _ => return err("Invalid \\escape", end - 2),
                };
                out.push(ch);
                continue;
            }
            // \uXXXX: `next` is just after the 'u'
            next += 1;
            end = next + 4;
            if end >= len {
                return err("Invalid \\uXXXX escape", next - 1);
            }
            let Some(mut c) = hex4(self.s, next) else {
                return err("Invalid \\uXXXX escape", end - 5);
            };
            // a high surrogate followed by \uXXXX: join when the second one is a low surrogate
            if (0xD800..=0xDBFF).contains(&c)
                && end + 6 < len
                && self.s[end] == '\\' as u32
                && self.s[end + 1] == 'u' as u32
            {
                end += 6;
                let Some(c2) = hex4(self.s, end - 4) else {
                    return err("Invalid \\uXXXX escape", end - 5);
                };
                if (0xDC00..=0xDFFF).contains(&c2) {
                    c = 0x10000 + (((c - 0xD800) << 10) | (c2 - 0xDC00));
                } else {
                    end -= 6;
                }
            }
            out.push(c);
        }
    }

    /// `_parse_object_unicode`: `idx` is just after the `{`.
    fn object(&self, mut idx: usize) -> Result<(Value, usize), ParseError> {
        let mut pairs: Vec<(Vec<u32>, Value)> = Vec::new();
        idx = self.skip_ws(idx);
        if self.at(idx) != Some('}' as u32) {
            loop {
                if self.at(idx) != Some('"' as u32) {
                    return err("Expecting property name enclosed in double quotes", idx);
                }
                let (key, next) = self.scan_string(idx + 1)?;
                idx = self.skip_ws(next);
                if self.at(idx) != Some(':' as u32) {
                    return err("Expecting ':' delimiter", idx);
                }
                idx = self.skip_ws(idx + 1);
                let Some((value, next)) = self.scan_once(idx)? else {
                    return err("Expecting value", idx);
                };
                match pairs.iter_mut().find(|(k, _)| *k == key) {
                    Some(slot) => slot.1 = value,
                    None => pairs.push((key, value)),
                }
                idx = self.skip_ws(next);
                if self.at(idx) == Some('}' as u32) {
                    break;
                }
                if self.at(idx) != Some(',' as u32) {
                    return err("Expecting ',' delimiter", idx);
                }
                let comma = idx;
                idx = self.skip_ws(idx + 1);
                if self.at(idx) == Some('}' as u32) {
                    return err("Illegal trailing comma before end of object", comma);
                }
            }
        }
        Ok((Value::Object(pairs), idx + 1))
    }

    /// `_parse_array_unicode`: `idx` is just after the `[`.
    fn array(&self, mut idx: usize) -> Result<(Value, usize), ParseError> {
        let mut values = Vec::new();
        idx = self.skip_ws(idx);
        if self.at(idx) != Some(']' as u32) {
            loop {
                let Some((value, next)) = self.scan_once(idx)? else {
                    return err("Expecting value", idx);
                };
                values.push(value);
                idx = self.skip_ws(next);
                if self.at(idx) == Some(']' as u32) {
                    break;
                }
                if self.at(idx) != Some(',' as u32) {
                    return err("Expecting ',' delimiter", idx);
                }
                let comma = idx;
                idx = self.skip_ws(idx + 1);
                if self.at(idx) == Some(']' as u32) {
                    return err("Illegal trailing comma before end of array", comma);
                }
            }
        }
        Ok((Value::Array(values), idx + 1))
    }
}

/// Four hex digits at `at` (upper or lower case), as the C scanner reads them.
fn hex4(s: &[u32], at: usize) -> Option<u32> {
    (0..4).try_fold(0u32, |acc, k| {
        let d = char::from_u32(*s.get(at + k)?)?.to_digit(16)?;
        Some(acc * 16 + d)
    })
}

/// `json.loads(str)`.
pub fn parse(s: &[u32]) -> Result<Value, ParseError> {
    let sc = Scanner { s, depth: std::cell::Cell::new(0) };
    let start = sc.skip_ws(0);
    let Some((value, end)) = sc.scan_once(start)? else {
        return err("Expecting value", start);
    };
    let end = sc.skip_ws(end);
    if end != s.len() {
        return err("Extra data", end);
    }
    Ok(value)
}

/// Why bytes could not even become text (Python raises a different error there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError;

/// The bytes-to-text step of `json.loads(bytes)` for UTF-8 (with a BOM allowed). Like Python's
/// `surrogatepass`, the 3-byte encoding of a lone surrogate is accepted and kept.
pub fn decode_utf8(bytes: &[u8]) -> Result<Vec<u32>, DecodeError> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let (len, init) = match b {
            0x00..=0x7F => (1, b as u32),
            0xC2..=0xDF => (2, (b & 0x1F) as u32),
            0xE0..=0xEF => (3, (b & 0x0F) as u32),
            0xF0..=0xF4 => (4, (b & 0x07) as u32),
            _ => return Err(DecodeError),
        };
        if i + len > bytes.len() {
            return Err(DecodeError);
        }
        let mut cp = init;
        for k in 1..len {
            let c = bytes[i + k];
            if c & 0xC0 != 0x80 {
                return Err(DecodeError);
            }
            cp = (cp << 6) | (c & 0x3F) as u32;
        }
        let overlong = (len == 3 && cp < 0x800) || (len == 4 && cp < 0x10000);
        if overlong || cp > 0x10FFFF {
            return Err(DecodeError);
        }
        out.push(cp); // 0xD800..=0xDFFF allowed (surrogatepass)
        i += len;
    }
    Ok(out)
}

/// A fixed, language-neutral text form of a value, for comparing against Python.
pub fn canonical(v: &Value) -> String {
    match v {
        Value::Null => "N".into(),
        Value::Bool(true) => "T".into(),
        Value::Bool(false) => "F".into(),
        Value::Int(n) => format!("i{n}"),
        Value::BigInt(d) => format!("i{d}"),
        Value::Float(f) if f.is_nan() => "fnan".into(),
        Value::Float(f) => format!("f{:016x}", f.to_bits()),
        Value::Str(s) => format!("s{}", s.iter().map(|c| format!("{c:x}")).collect::<Vec<_>>().join(".")),
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}:{}", canonical(&Value::Str(k.clone())), canonical(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cps(s: &str) -> Vec<u32> {
        s.chars().map(|c| c as u32).collect()
    }

    #[test]
    fn deep_nesting_is_refused_not_a_stack_overflow() {
        let deep = "[".repeat(100_000);
        let e = parse(&cps(&deep)).unwrap_err();
        assert_eq!(e.msg, RECURSION);
        let ok = format!("{}1{}", "[".repeat(100), "]".repeat(100));
        assert!(parse(&cps(&ok)).is_ok());
    }
}
