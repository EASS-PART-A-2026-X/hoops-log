//! The bridge: the Rust `hoops_core` functions, callable from Python, so the same inputs
//! can be sent to both implementations in one process. Nothing here has logic of its own.
//!
//! Text goes in as a list of code points (`[ord(c) for c in s]`) so that lone surrogates,
//! which a Rust string cannot hold, still arrive intact.

use hoops_core::{chat, court, email, names, pyfloat, pyjson, text, validate};
use pyo3::prelude::*;

#[pyfunction]
fn zone_of(x: f64, y: f64) -> &'static str {
    court::zone_of(x, y).as_str()
}

#[pyfunction]
fn shot_type_of(x: f64, y: f64) -> &'static str {
    court::shot_type_of(x, y).as_str()
}

#[pyfunction]
fn is_three(x: f64, y: f64) -> bool {
    court::is_three(x, y)
}

#[pyfunction]
fn py_hypot(a: f64, b: f64) -> f64 {
    hoops_core::pyfloat::hypot(a, b)
}

#[pyfunction]
fn corner_length() -> f64 {
    court::corner_length()
}

/// None when the text is fine, else the backend's error message.
#[pyfunction]
fn printable_text(cps: Vec<u32>) -> Option<&'static str> {
    text::printable_text(&cps).err().map(|e| e.message())
}

#[pyfunction]
fn py_strip(cps: Vec<u32>) -> Vec<u32> {
    text::py_strip(&cps).to_vec()
}

#[pyfunction]
fn casefold(cps: Vec<u32>) -> Vec<u32> {
    names::casefold(&cps)
}

#[pyfunction]
fn username_key(cps: Vec<u32>) -> Vec<u32> {
    names::username_key(&cps)
}

#[pyfunction]
fn valid_username(cps: Vec<u32>) -> Option<Vec<u32>> {
    names::valid_username(&cps)
}

#[pyfunction]
fn is_common_password(cps: Vec<u32>) -> bool {
    names::is_common_password(&cps)
}

/// ("ok", canonical text, 0) or ("err", message, position), for `json.loads` of a text.
#[pyfunction]
fn json_loads(cps: Vec<u32>) -> (&'static str, String, usize) {
    match pyjson::parse(&cps) {
        Ok(v) => ("ok", pyjson::canonical(&v), 0),
        Err(e) => ("err", e.msg, e.pos),
    }
}

/// The text a body of bytes decodes to (UTF-8, surrogatepass), or None when it cannot be decoded.
#[pyfunction]
fn json_decode_utf8(data: Vec<u8>) -> Option<Vec<u32>> {
    pyjson::decode_utf8(&data).ok()
}

fn parsed(cps: &[u32]) -> Option<pyjson::Value> {
    pyjson::parse(cps).ok()
}

fn verdict<T>(r: validate::Verdict<T>, show: impl Fn(T) -> String) -> (bool, String) {
    match r {
        Ok(v) => (true, show(v)),
        Err(t) => (false, t.to_string()),
    }
}

/// (ok?, bits as hex | error type) for the float check of the JSON value in `cps`.
#[pyfunction]
fn validate_float(cps: Vec<u32>) -> (bool, String) {
    let v = parsed(&cps).expect("valid json");
    verdict(validate::float_lax(&v), |f| if f.is_nan() { "nan".into() } else { format!("{:016x}", f.to_bits()) })
}

#[pyfunction]
fn validate_float_bounded(cps: Vec<u32>, lo: f64, hi: f64) -> (bool, String) {
    let v = parsed(&cps).expect("valid json");
    verdict(validate::float_lax(&v).and_then(|f| validate::bounded(f, lo, hi)), |f| format!("{:016x}", f.to_bits()))
}

#[pyfunction]
fn validate_bool(cps: Vec<u32>) -> (bool, String) {
    let v = parsed(&cps).expect("valid json");
    verdict(validate::bool_lax(&v), |b| b.to_string())
}

#[pyfunction]
fn validate_date(cps: Vec<u32>) -> (bool, String) {
    let v = parsed(&cps).expect("valid json");
    verdict(validate::date_lax(&v), |d| d.iso())
}

/// A shot note: strip, max 200 characters, then the text rule.
#[pyfunction]
fn validate_note(cps: Vec<u32>) -> (bool, String) {
    let v = parsed(&cps).expect("valid json");
    let r = validate::str_stripped(&v).and_then(|s| {
        validate::max_len(&s, 200)?;
        validate::printable(&s)?;
        Ok(s)
    });
    verdict(r, |s| s.iter().map(|c| format!("{c:x}")).collect::<Vec<_>>().join("."))
}

#[pyfunction]
fn float_repr(f: f64) -> String {
    pyfloat::repr(f)
}

/// (ok?, number as text | error type): an integer from path/query text with `ge`/`le` limits.
#[pyfunction]
fn validate_int_text(text: String, lo: i64, hi: i64) -> (bool, String) {
    verdict(validate::int_from_str(&text).and_then(|n| validate::int_bounded(n, lo as i128, hi as i128)), |n| n.to_string())
}

/// The normalized address, or None.
#[pyfunction]
fn validate_email(text: String) -> Option<String> {
    email::validate_email(&text)
}

fn loc_text(loc: &[chat::Loc]) -> String {
    loc.iter()
        .map(|l| match l {
            chat::Loc::Key(k) => k.clone(),
            chat::Loc::Idx(i) => i.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The address, or the reason for refusing it.
#[pyfunction]
fn check_email(text: String) -> (bool, String) {
    match email::check(&text) {
        Ok(address) => (true, address),
        Err(reason) => (false, reason),
    }
}

/// For a `POST /chat` body (JSON text): (errors as (type, path, message) in order, the JSON forwarded to the AI service).
#[pyfunction]
fn chat_request(cps: Vec<u32>) -> (Vec<(String, String, String)>, Option<String>) {
    let v = parsed(&cps).expect("valid json");
    let pyjson::Value::Object(o) = &v else { return (vec![("model_attributes_type".into(), String::new(), hoops_core::messages::message("model_attributes_type", &hoops_core::messages::NONE))], None) };
    match chat::request(o, &v) {
        Ok(r) => (vec![], Some(r.to_json())),
        Err(issues) => (issues.iter().map(|i| (i.typ.to_string(), loc_text(&i.loc), i.message())).collect(), None),
    }
}

/// For the AI service's answer (JSON text) and the date today as (year, month, day): (ok?, the JSON the browser gets).
#[pyfunction]
fn chat_reply(cps: Vec<u32>, today: (i32, u32, u32)) -> (bool, Option<String>) {
    let v = parsed(&cps).expect("valid json");
    match chat::reply(&v, validate::Date { year: today.0, month: today.1, day: today.2 }) {
        Ok(r) => (true, Some(r.to_json())),
        Err(_) => (false, None),
    }
}

#[pymodule]
fn hoops_core_py(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(zone_of, m)?)?;
    m.add_function(wrap_pyfunction!(shot_type_of, m)?)?;
    m.add_function(wrap_pyfunction!(is_three, m)?)?;
    m.add_function(wrap_pyfunction!(py_hypot, m)?)?;
    m.add_function(wrap_pyfunction!(json_loads, m)?)?;
    m.add_function(wrap_pyfunction!(chat_request, m)?)?;
    m.add_function(wrap_pyfunction!(check_email, m)?)?;
    m.add_function(wrap_pyfunction!(chat_reply, m)?)?;
    m.add_function(wrap_pyfunction!(float_repr, m)?)?;
    m.add_function(wrap_pyfunction!(validate_int_text, m)?)?;
    m.add_function(wrap_pyfunction!(validate_email, m)?)?;
    m.add_function(wrap_pyfunction!(validate_float, m)?)?;
    m.add_function(wrap_pyfunction!(validate_float_bounded, m)?)?;
    m.add_function(wrap_pyfunction!(validate_bool, m)?)?;
    m.add_function(wrap_pyfunction!(validate_date, m)?)?;
    m.add_function(wrap_pyfunction!(validate_note, m)?)?;
    m.add_function(wrap_pyfunction!(json_decode_utf8, m)?)?;
    m.add_function(wrap_pyfunction!(corner_length, m)?)?;
    m.add_function(wrap_pyfunction!(printable_text, m)?)?;
    m.add_function(wrap_pyfunction!(py_strip, m)?)?;
    m.add_function(wrap_pyfunction!(casefold, m)?)?;
    m.add_function(wrap_pyfunction!(username_key, m)?)?;
    m.add_function(wrap_pyfunction!(valid_username, m)?)?;
    m.add_function(wrap_pyfunction!(is_common_password, m)?)?;
    Ok(())
}
