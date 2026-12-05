//! Response bodies: a small JSON value and the way FastAPI writes it
//! (`json.dumps(..., ensure_ascii=False, separators=(",", ":"))`: only quotes, backslashes and control
//! characters are escaped; floats are written like Python's `repr`).

use hoops_core::pyfloat;

#[derive(Debug, Clone)]
pub enum J {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

pub fn obj<const N: usize>(pairs: [(&str, J); N]) -> J {
    J::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

pub fn s(text: impl Into<String>) -> J {
    J::Str(text.into())
}

fn write_str(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

impl J {
    pub fn write(&self, out: &mut String) {
        match self {
            J::Null => out.push_str("null"),
            J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            J::Int(n) => out.push_str(&n.to_string()),
            // NaN and infinity have no JSON form (Python's encoder refuses them): they never come from the
            // range-checked fields, but a damaged stored value must not break an answer, so it reads null
            J::Float(f) if !f.is_finite() => out.push_str("null"),
            J::Float(f) => out.push_str(&pyfloat::repr(*f)),
            J::Str(t) => write_str(out, t),
            J::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            J::Obj(pairs) => {
                out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_str(out, k);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
}

/// Turn a parsed request value back into output (used to echo rejected input in a 422).
pub fn echo(v: &hoops_core::pyjson::Value) -> J {
    use hoops_core::pyjson::Value;
    let text = |cps: &[u32]| cps.iter().map(|&c| char::from_u32(c).unwrap_or('\u{fffd}')).collect::<String>();
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Int(n) => i64::try_from(*n).map(J::Int).unwrap_or_else(|_| J::Str(n.to_string())),
        Value::BigInt(d) => J::Str(d.clone()),
        Value::Float(f) if f.is_finite() => J::Float(*f),
        Value::Float(f) => J::Str(if f.is_nan() { "nan".into() } else if *f > 0.0 { "inf".into() } else { "-inf".into() }),
        Value::Str(t) => J::Str(text(t)),
        Value::Array(a) => J::Arr(a.iter().map(echo).collect()),
        Value::Object(o) => J::Obj(o.iter().map(|(k, v)| (text(k), echo(v))).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_are_written_like_python() {
        assert_eq!(J::Float(25.0).text(), "25.0");
        assert_eq!(J::Float(1e-7).text(), "1e-07");
        assert_eq!(J::Float(0.1).text(), "0.1");
    }

    #[test]
    fn a_value_with_no_json_form_is_null_not_a_panic() {
        assert_eq!(J::Float(f64::NAN).text(), "null");
        assert_eq!(J::Float(f64::INFINITY).text(), "null");
        assert_eq!(J::Float(f64::NEG_INFINITY).text(), "null");
    }

    #[test]
    fn strings_escape_only_what_json_requires() {
        assert_eq!(s("a\"b\\c\n\u{7}é").text(), "\"a\\\"b\\\\c\\n\\u0007é\"");
    }
}
