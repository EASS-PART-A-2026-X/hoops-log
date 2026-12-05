//! The text rule of the backend (`printable_text` in `backend/app/models.py`).

use unicode_general_category::{GeneralCategory, get_general_category};

/// Why a text was refused. The two messages are the backend's own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    CannotBeStored,
    ControlCharacter,
}

impl TextError {
    pub fn message(self) -> &'static str {
        match self {
            TextError::CannotBeStored => "text contains a character that cannot be stored",
            TextError::ControlCharacter => "text contains a control character",
        }
    }
}

fn is_surrogate(cp: u32) -> bool {
    (0xD800..=0xDFFF).contains(&cp)
}

/// Reject text that cannot be stored or drawn: lone surrogates, U+FFFE/U+FFFF, and
/// control characters other than tab, newline and carriage return. The first bad
/// character decides the error, as in the Python loop.
pub fn printable_text(code_points: &[u32]) -> Result<(), TextError> {
    for &cp in code_points {
        if is_surrogate(cp) || cp == 0xFFFE || cp == 0xFFFF {
            return Err(TextError::CannotBeStored);
        }
        let is_control = char::from_u32(cp)
            .is_some_and(|c| get_general_category(c) == GeneralCategory::Control);
        if is_control && !matches!(cp, 0x09 | 0x0A | 0x0D) {
            return Err(TextError::ControlCharacter);
        }
    }
    Ok(())
}

/// Python's `str.isspace` for one code point: the Unicode White_Space characters plus
/// the four separators U+001C..U+001F, which Python also counts.
pub fn is_py_space(cp: u32) -> bool {
    char::from_u32(cp).is_some_and(|c| c.is_whitespace()) || (0x1C..=0x1F).contains(&cp)
}

/// Python's `str.strip()` with no argument.
pub fn py_strip(code_points: &[u32]) -> &[u32] {
    let start = code_points.iter().position(|&c| !is_py_space(c));
    let Some(start) = start else { return &[] };
    let end = code_points.iter().rposition(|&c| !is_py_space(c)).unwrap();
    &code_points[start..=end]
}
