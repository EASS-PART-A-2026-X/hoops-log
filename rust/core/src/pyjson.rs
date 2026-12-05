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

/// Python gives up on very deep nesting with a RecursionError (the server answers 400 for it), but only at
/// 65,172 levels (CPython 3.14.8 on this machine: `json.loads('[' * n + ']' * n)`). Going that deep takes this
/// parser about 100 MB of stack, so a 130-byte request could make a thread touch that much memory. The limit
/// here is lower on purpose: 5,000 levels need between 8 and 12 MB (measured, debug build), and the server's threads have 64 MB. A difference,
/// documented in the server README: documents nested between 5,001 and 65,172 levels are refused here.
pub const MAX_DEPTH: usize = 5_000;
pub const RECURSION: &str = "RecursionError";
/// Python refuses to turn an integer of more than 4300 digits into a number (`sys.int_info.default_max_str_digits`):
/// `json.loads` raises ValueError (not JSONDecodeError), which FastAPI answers with its generic 400.
pub const INT_LIMIT: &str = "ValueError";
const MAX_INT_DIGITS: usize = 4300;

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
            _ => self.number(idx),
        }
    }

    /// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?`
    fn number(&self, idx: usize) -> Result<Option<(Value, usize)>, ParseError> {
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
            return Ok(None);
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
            return Ok(Some((Value::Float(text.parse::<f64>().unwrap_or(f64::NAN)), i)));
        }
        let digits = &text[..];
        if digits.trim_start_matches('-').len() > MAX_INT_DIGITS {
            return Err(ParseError { msg: INT_LIMIT.to_string(), pos: 0 });
        }
        let value = match digits.parse::<i128>() {
            Ok(n) => Value::Int(n),
            Err(_) => Value::BigInt(digits.to_string()),
        };
        let _ = int_end;
        Ok(Some((value, i)))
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
        // where each key already is, so a repeated key is found at once (a scan per key made a body of
        // 300,000 keys take minutes)
        let mut index: std::collections::HashMap<Vec<u32>, usize> = std::collections::HashMap::new();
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
                match index.get(&key) {
                    Some(&at) => pairs[at].1 = value,
                    None => {
                        index.insert(key.clone(), pairs.len());
                        pairs.push((key, value));
                    }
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
    fn a_huge_object_parses_in_linear_time() {
        // 300,000 different short keys (about 3.9 MB): with a scan per key this took minutes
        let mut text = String::from("{");
        for i in 0..300_000 {
            if i > 0 {
                text.push(',');
            }
            text.push_str(&format!("\"{i}\":0"));
        }
        text.push('}');
        let started = std::time::Instant::now();
        let v = parse(&cps(&text)).unwrap();
        assert!(started.elapsed().as_secs_f64() < 5.0, "parsing took {:?}", started.elapsed());
        match v {
            Value::Object(o) => assert_eq!(o.len(), 300_000),
            _ => panic!(),
        }
        // a repeated key keeps its first place and its last value
        let v = parse(&cps(r#"{"a":1,"b":2,"a":3}"#)).unwrap();
        assert_eq!(canonical(&v), "{s61:i3,s62:i2}");
    }

    #[test]
    fn integers_of_more_than_4300_digits_are_python_value_errors() {
        let ok = format!("[{}]", "9".repeat(4300));
        assert!(parse(&cps(&ok)).is_ok());
        let too_long = format!("[{}]", "9".repeat(4301));
        assert_eq!(parse(&cps(&too_long)).unwrap_err().msg, INT_LIMIT);
        let negative = format!("-{}", "9".repeat(4301));
        assert_eq!(parse(&cps(&negative)).unwrap_err().msg, INT_LIMIT);
        // a float of any length is fine
        assert!(parse(&cps(&format!("{}.5", "9".repeat(5000)))).is_ok());
    }

    /// Parse (and drop) a document on a thread with `stack` bytes, returning whether it parsed.
    fn parse_deep(depth: usize, stack: usize) -> bool {
        std::thread::Builder::new()
            .stack_size(stack)
            .spawn(move || {
                let text = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
                parse(&cps(&text)).is_ok()
            })
            .unwrap()
            .join()
            .unwrap()
    }

    #[test]
    fn deep_nesting_is_refused_not_a_stack_overflow() {
        const SERVER_STACK: usize = 64 << 20; // what main.rs gives the server's threads
        // Python's own limit (3.14.8 here): that deep is fine, one more is a RecursionError
        assert!(parse_deep(MAX_DEPTH, SERVER_STACK));
        // the refusal comes only after the parser has gone that deep, so it also needs the big stack
        let refused = std::thread::Builder::new()
            .stack_size(SERVER_STACK)
            .spawn(|| {
                let deep = "[".repeat(100_000);
                parse(&cps(&deep)).unwrap_err().msg
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(refused, RECURSION);
        let ok = format!("{}1{}", "[".repeat(100), "]".repeat(100));
        assert!(parse(&cps(&ok)).is_ok());
    }

    #[test]
    #[ignore = "measuring aid: MIB=8 cargo test -p hoops_core --lib stack_needed -- --ignored"]
    fn stack_needed_for_the_deepest_parse() {
        let mib: usize = std::env::var("MIB").expect("set MIB").parse().unwrap();
        assert!(parse_deep(MAX_DEPTH, mib << 20));
    }
}
