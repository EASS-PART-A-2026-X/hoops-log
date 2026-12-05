//! A subset of `pydantic.EmailStr` (the `email-validator` library without the network checks).
//!
//! Covered: trimming, the "Name <address>" form, one `@`, the local-part and domain rules for
//! ASCII addresses and for letters from other scripts, the length limits, the special-use top-level
//! names, and the lower-casing the API applies. NOT covered (a documented difference): IDNA
//! conversion of non-ASCII domains (`xn--` names are kept as typed, not turned back into letters).

use unicode_general_category::{GeneralCategory as G, get_general_category};
use unicode_normalization::UnicodeNormalization;

const ATEXT: &str = "!#$%&'*+/=?^_`{|}~-";
const SPECIAL_USE: [&str; 6] = ["arpa", "invalid", "local", "localhost", "onion", "test"];

fn letterlike(c: char) -> bool {
    use G::*;
    matches!(
        get_general_category(c),
        UppercaseLetter | LowercaseLetter | TitlecaseLetter | ModifierLetter | OtherLetter
            | NonspacingMark | SpacingMark | EnclosingMark | DecimalNumber | LetterNumber | OtherNumber
    )
}

/// The normalized, lower-cased address, or None when it is not a valid one.
pub fn validate_email(text: &str) -> Option<String> {
    if text.chars().count() > 2048 {
        return None;
    }
    let mut value = text;
    // "Name <a@b.com>": only the part in the angle brackets is the address
    if let (Some(open), true) = (text.rfind('<'), text.trim_end().ends_with('>')) {
        value = &text[open + 1..text.trim_end().len() - 1];
    }
    let email = value.trim();
    if email.chars().any(|c| (c as u32) < 0x20 || c == '\u{7f}') {
        return None;
    }
    let at = email.rfind('@')?;
    let (local, domain) = (&email[..at], &email[at + 1..]);
    if local.is_empty() || domain.is_empty() {
        return None;
    }
    // local part
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return None;
    }
    let local_ok = local.chars().all(|c| {
        c == '.' || c.is_ascii_alphanumeric() || ATEXT.contains(c) || (!c.is_ascii() && letterlike(c))
    });
    if !local_ok {
        return None;
    }
    // domain: NFKC and lower case, then each label
    let domain: String = domain.nfkc().collect::<String>().to_lowercase();
    if domain.len() > 253 || !domain.contains('.') {
        return None;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    for label in &labels {
        if label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-') {
            return None;
        }
        if !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || (!c.is_ascii() && letterlike(c))) {
            return None;
        }
    }
    let tld = labels.last()?;
    // a top-level name that ends in a digit (`com1`, `a0`, `123`) is refused by email-validator (found by testing)
    if tld.ends_with(|c: char| c.is_ascii_digit()) || SPECIAL_USE.contains(tld) {
        return None;
    }
    Some(format!("{local}@{domain}").to_lowercase())
}
