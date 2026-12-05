//! The bridge: the Rust `hoops_core` functions, callable from Python, so the same inputs
//! can be sent to both implementations in one process. Nothing here has logic of its own.
//!
//! Text goes in as a list of code points (`[ord(c) for c in s]`) so that lone surrogates,
//! which a Rust string cannot hold, still arrive intact.

use hoops_core::{court, names, text};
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

#[pymodule]
fn hoops_core_py(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(zone_of, m)?)?;
    m.add_function(wrap_pyfunction!(shot_type_of, m)?)?;
    m.add_function(wrap_pyfunction!(is_three, m)?)?;
    m.add_function(wrap_pyfunction!(py_hypot, m)?)?;
    m.add_function(wrap_pyfunction!(corner_length, m)?)?;
    m.add_function(wrap_pyfunction!(printable_text, m)?)?;
    m.add_function(wrap_pyfunction!(py_strip, m)?)?;
    m.add_function(wrap_pyfunction!(casefold, m)?)?;
    m.add_function(wrap_pyfunction!(username_key, m)?)?;
    m.add_function(wrap_pyfunction!(valid_username, m)?)?;
    m.add_function(wrap_pyfunction!(is_common_password, m)?)?;
    Ok(())
}
