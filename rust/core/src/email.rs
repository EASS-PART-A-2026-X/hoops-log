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

fn display(c: char) -> String {
    if c == ' ' { "SPACE".to_string() } else { format!("'{c}'") }
}

/// The reason `email-validator` gives for refusing this address (the text after "value is not a valid email
/// address: "); the same checks as `validate_email`, in the library's order. Best effort for the rarer reasons.
pub fn reason(text: &str) -> String {
    if text.chars().count() > 2048 {
        return "the email address is too long".to_string();
    }
    let email = text.trim();
    if email.chars().any(|c| (c as u32) < 0x20 || c == '\u{7f}') {
        return "The email address contains invalid characters before the @-sign: CONTROL.".to_string();
    }
    let Some(at) = email.rfind('@') else { return "An email address must have an @-sign.".to_string() };
    let (local, domain) = (&email[..at], &email[at + 1..]);
    if local.is_empty() {
        return "There must be something before the @-sign.".to_string();
    }
    if domain.is_empty() {
        return "There must be something after the @-sign.".to_string();
    }
    if local.starts_with('.') {
        return "An email address cannot start with a period.".to_string();
    }
    if local.ends_with('.') {
        return "An email address cannot have a period immediately before the @-sign.".to_string();
    }
    if local.contains("..") {
        return "An email address cannot have two periods in a row.".to_string();
    }
    let bad: Vec<String> = local
        .chars()
        .filter(|c| !(*c == '.' || c.is_ascii_alphanumeric() || ATEXT.contains(*c) || (!c.is_ascii() && letterlike(*c))))
        .map(display)
        .collect();
    if !bad.is_empty() {
        let mut seen = Vec::new();
        for b in bad {
            if !seen.contains(&b) {
                seen.push(b);
            }
        }
        return format!("The email address contains invalid characters before the @-sign: {}.", seen.join(", "));
    }
    let domain: String = domain.nfkc().collect::<String>().to_lowercase();
    if domain.starts_with('-') {
        return "An email address cannot have a hyphen immediately after the @-sign.".to_string();
    }
    if domain.starts_with('.') {
        return "An email address cannot have a period immediately after the @-sign.".to_string();
    }
    if domain.contains("..") {
        return "An email address cannot have two periods in a row.".to_string();
    }
    if !domain.contains('.') {
        return "The part after the @-sign is not valid. It should have a period.".to_string();
    }
    for label in domain.split('.') {
        if label.len() > 63 {
            return format!("After the @-sign, periods cannot be separated by so many characters ({} characters too many).", label.len() - 63);
        }
    }
    if domain.ends_with('.') {
        return "An email address cannot end with a period.".to_string();
    }
    let bad: Vec<String> = domain
        .chars()
        .filter(|c| !(c.is_ascii_alphanumeric() || *c == '-' || *c == '.' || (!c.is_ascii() && letterlike(*c))))
        .map(display)
        .collect();
    if !bad.is_empty() {
        return format!("The part after the @-sign contains invalid characters: {}.", bad.join(", "));
    }
    if domain.split('.').any(|l| l.ends_with('-')) {
        return "An email address cannot have a hyphen immediately before the period.".to_string();
    }
    let tld = domain.rsplit('.').next().unwrap_or("");
    if SPECIAL_USE.contains(&tld) {
        return "The part after the @-sign is a special-use or reserved name that cannot be used with email.".to_string();
    }
    if domain.len() > 253 {
        return format!("The email address is too long after the @-sign ({} characters too many).", domain.len() - 253);
    }
    "The part after the @-sign is not valid. It is not within a valid top-level domain.".to_string()
}
