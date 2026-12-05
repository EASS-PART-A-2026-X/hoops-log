//! Names and passwords: `username_key`, the username pattern and the common-password
//! list from `backend/app/users.py`.

use caseless::default_case_fold_str;
use unicode_normalization::UnicodeNormalization;

use crate::text::py_strip;

/// Apply `f` to every run of real characters; lone surrogates pass through unchanged,
/// as they do in Python (they have no case and no decomposition, and they block
/// composition, so cutting the text at them changes nothing).
fn map_runs(code_points: &[u32], f: impl Fn(&str) -> String) -> Vec<u32> {
    let mut out = Vec::with_capacity(code_points.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut Vec<u32>| {
        if !run.is_empty() {
            out.extend(f(run).chars().map(|c| c as u32));
            run.clear();
        }
    };
    for &cp in code_points {
        match char::from_u32(cp) {
            Some(c) => run.push(c), // surrogates are not `char`s: they fall to the arm below
            None => {
                flush(&mut run, &mut out);
                out.push(cp);
            }
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Python's `str.casefold()`: full Unicode case folding.
pub fn casefold(code_points: &[u32]) -> Vec<u32> {
    map_runs(code_points, default_case_fold_str)
}

/// `unicodedata.normalize("NFKC", value).casefold()`: one key per account whatever the
/// capitals or the width of the letters.
pub fn username_key(code_points: &[u32]) -> Vec<u32> {
    let nfkc = map_runs(code_points, |s| s.nfkc().collect());
    casefold(&nfkc)
}

/// The username rule on an ALREADY stripped name (the API strips with `validate::pydantic_strip`):
pub fn valid_username_stripped(stripped: &[u32]) -> bool {
    (3..=30).contains(&stripped.len())
        && stripped.iter().all(|&c| char::from_u32(c).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))
}

/// The username rule with Python's own `strip()` (what the phase 1 twin did): strip, then 3 to 30 characters of letters, digits, `_`, `.`, `-`
/// (ASCII only). Returns the stripped name, or None when the rule refuses it.
pub fn valid_username(code_points: &[u32]) -> Option<Vec<u32>> {
    let stripped = py_strip(code_points);
    let ok = (3..=30).contains(&stripped.len())
        && stripped.iter().all(|&c| {
            char::from_u32(c).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        });
    ok.then(|| stripped.to_vec())
}

const COMMON_PASSWORDS: [&str; 18] = [
    "0123456789",
    "1234567890",
    "12345678910",
    "1q2w3e4r5t",
    "abcdefghij",
    "admin12345",
    "basketball",
    "iloveyou123",
    "letmein123",
    "password",
    "password1",
    "password12",
    "password123",
    "password1234",
    "passw0rd123",
    "qwertyuiop",
    "qwerty12345",
    "welcome123",
];

/// `value.casefold() in COMMON_PASSWORDS`.
pub fn is_common_password(code_points: &[u32]) -> bool {
    let folded = casefold(code_points);
    COMMON_PASSWORDS
        .iter()
        .any(|p| p.chars().map(|c| c as u32).eq(folded.iter().copied()))
}
