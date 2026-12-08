//! A subset of `pydantic.EmailStr` (the `email-validator` library without the network checks).
//!
//! Covered: trimming, the "Name <address>" form, one `@`, the local-part and domain rules for
//! ASCII addresses and for letters from other scripts, the length limits, the special-use top-level
//! names, and the lower-casing the API applies. NOT covered (a documented difference): IDNA
//! conversion of non-ASCII domains (`xn--` names are kept as typed, not turned back into letters).
//! A refusal comes with the library's reason, decided at the same point as the refusal itself. Approximations
//! in the reason only: an unusual character is shown as `U+XXXX` where the library prints its Unicode name,
//! and a bracketed IP address always gets the "not allowed here" text.

use unicode_general_category::{GeneralCategory as G, get_general_category};
use unicode_normalization::UnicodeNormalization;

const ATEXT: &str = "!#$%&'*+/=?^_`{|}~-";
const SPECIAL_USE: [&str; 6] = ["arpa", "invalid", "local", "localhost", "onion", "test"];

type Refusal<T> = Result<T, String>;

fn refuse<T>(reason: impl Into<String>) -> Refusal<T> {
    Err(reason.into())
}

fn category(c: char) -> G {
    get_general_category(c)
}

/// A letter, number, punctuation mark or symbol (the categories the library calls safe).
fn visible(c: char) -> bool {
    use G::*;
    !matches!(
        category(c),
        NonspacingMark | SpacingMark | EnclosingMark | SpaceSeparator | LineSeparator | ParagraphSeparator
            | Control | Format | Surrogate | PrivateUse | Unassigned
    )
}

fn mark(c: char) -> bool {
    matches!(category(c), G::NonspacingMark | G::SpacingMark | G::EnclosingMark)
}

/// RFC 3492, as used in `xn--` labels: only the encoded form's text is needed (its length and last character).
fn punycode(label: &str) -> String {
    let digit = |d: u32| char::from(if d < 26 { b'a' + d as u8 } else { b'0' + (d - 26) as u8 });
    let input: Vec<u32> = label.chars().map(u32::from).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut done) = (128u32, 0u32, 72u32, basic);
    while (done as usize) < input.len() {
        let next = input.iter().copied().filter(|&c| c >= n).min().unwrap_or(n);
        delta = delta.saturating_add((next - n).saturating_mul(done + 1));
        n = next;
        for &c in &input {
            if c < n {
                delta = delta.saturating_add(1);
            }
            if c != n {
                continue;
            }
            let (mut q, mut k) = (delta, 36);
            loop {
                let t = if k <= bias { 1 } else { (k - bias).min(26) };
                if q < t {
                    break;
                }
                out.push(digit(t + (q - t) % (36 - t)));
                q = (q - t) / (36 - t);
                k += 36;
            }
            out.push(digit(q));
            let mut d = if done == basic { delta / 700 } else { delta / 2 };
            d += d / (done + 1);
            let mut k = 0;
            while d > 455 {
                d /= 35;
                k += 36;
            }
            bias = k + 36 * d / (d + 38);
            delta = 0;
            done += 1;
        }
        delta = delta.saturating_add(1);
        n += 1;
    }
    out
}

/// The domain as it would be sent: non-ASCII labels in their `xn--` form.
fn ascii_form(domain: &str) -> String {
    let label = |l: &str| if l.is_ascii() { l.to_string() } else { format!("xn--{}", punycode(l)) };
    domain.split('.').map(label).collect::<Vec<_>>().join(".")
}

fn letterlike(c: char) -> bool {
    use G::*;
    matches!(
        category(c),
        UppercaseLetter | LowercaseLetter | TitlecaseLetter | ModifierLetter | OtherLetter
            | NonspacingMark | SpacingMark | EnclosingMark | DecimalNumber | LetterNumber | OtherNumber
    )
}

/// ASCII characters allowed before the @-sign, and the dot.
fn atext_or_dot(c: char) -> bool {
    c == '.' || c == '_' || c.is_ascii_alphanumeric() || ATEXT.contains(c)
}

/// `safe_character_display` of the library.
fn display(c: char) -> String {
    match c {
        '\\' => "\"\\\"".to_string(),
        ' ' => "SPACE".to_string(),
        '\'' => "\"'\"".to_string(),
        c if visible(c) => format!("'{c}'"),
        c if (c as u32) < 0xFFFF => format!("U+{:04X}", c as u32),
        c => format!("U+{:08X}", c as u32),
    }
}

/// The bad characters, each once, sorted as the library sorts them.
fn listed(chars: impl Iterator<Item = char>) -> Option<String> {
    let set: std::collections::BTreeSet<String> = chars.map(display).collect();
    if set.is_empty() { None } else { Some(set.into_iter().collect::<Vec<_>>().join(", ")) }
}

fn too_many(n: usize) -> String {
    format!("({n} character{} too many)", if n > 1 { "s" } else { "" })
}

/// Python's `str.isspace`: Unicode white space plus the four information separators.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// pydantic's "Name <address>" pattern: the address between the brackets, or the text unchanged.
fn pretty(value: &str) -> &str {
    let t = value.trim_matches(py_space);
    let Some(inner) = t.strip_suffix('>') else { return value };
    // Python's `\w` is letters and numbers: no combining marks, which Rust's `is_alphanumeric` partly includes
    let word = |c: char| (c.is_alphanumeric() && letterlike(c) && !mark(c)) || c == '.' || c == '_' || ATEXT.contains(c);
    let quoted = |name: &str| name.len() > 2 && name.starts_with('"') && name.ends_with('"');
    let words = |name: &str| name.chars().all(|c| word(c) || py_space(c));
    let opens: Vec<usize> = inner.match_indices('<').map(|(i, _)| i).collect();
    let found = opens
        .iter()
        .rev()
        .find(|&&i| quoted(inner[..i].trim_end_matches(py_space)))
        .or_else(|| opens.iter().find(|&&i| words(&inner[..i])));
    match found {
        Some(&i) if i + 1 < inner.len() => &inner[i + 1..],
        _ => value,
    }
}

/// Split before the first of `specials` that is not inside quotes.
fn split_at<'a>(text: &'a str, specials: &[char]) -> Refusal<(&'a str, &'a str)> {
    let (mut inside, mut escaped) = (false, false);
    for (i, c) in text.char_indices() {
        if inside {
            if c == '\\' && !escaped {
                escaped = true;
            } else {
                inside = !(c == '"' && !escaped);
                escaped = false;
            }
        } else if c == '"' {
            inside = true;
        } else if specials.contains(&c) {
            return Ok((&text[..i], &text[i..]));
        }
    }
    if text.contains('\u{ff20}') {
        return refuse("The email address has the \"full-width\" at-sign (@) character instead of a regular at-sign.");
    }
    if text.contains('\u{fe6b}') {
        return refuse("The email address has the \"small commercial at\" character instead of a regular at-sign.");
    }
    refuse("An email address must have an @-sign.")
}

fn unquote(text: &str) -> Refusal<(String, bool)> {
    let (mut quoted, mut escaped) = (false, false);
    let mut value = String::new();
    for (i, c) in text.char_indices() {
        if !quoted {
            if i == 0 && c == '"' {
                quoted = true;
            } else {
                value.push(c);
            }
        } else if escaped {
            value.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            if i + 1 != text.len() {
                let rest = text[i + 1..].chars().map(display).collect::<Vec<_>>().join(", ");
                return refuse(format!("Extra character(s) found after close quote: {rest}"));
            }
            break;
        } else {
            value.push(c);
        }
    }
    Ok((value, quoted))
}

fn unsafe_chars(s: &str, allow_space: bool) -> Refusal<()> {
    let bad: std::collections::BTreeSet<char> = s
        .chars()
        .enumerate()
        .filter(|&(i, c)| {
            use G::*;
            match category(c) {
                NonspacingMark | SpacingMark | EnclosingMark => i == 0,
                SpaceSeparator => !allow_space,
                _ => !visible(c),
            }
        })
        .map(|(_, c)| c)
        .collect();
    if bad.is_empty() {
        return Ok(());
    }
    let shown = bad.into_iter().map(display).collect::<Vec<_>>().join(", ");
    refuse(format!("The email address contains unsafe characters: {shown}."))
}

fn local_part(local: &str, quoted: bool) -> Refusal<()> {
    if local.is_empty() {
        return refuse("There must be something before the @-sign.");
    }
    let allowed = |c: char| atext_or_dot(c) || !c.is_ascii();
    let dot_atom = local.split('.').all(|atom| !atom.is_empty() && atom.chars().all(allowed));
    if dot_atom {
        return unsafe_chars(local, false);
    }
    if quoted {
        if let Some(bad) = listed(local.chars().filter(|&c| c.is_ascii() && !(' '..='~').contains(&c))) {
            return refuse(format!("The email address contains invalid characters in quotes before the @-sign: {bad}."));
        }
        return unsafe_chars(local, true);
    }
    if let Some(bad) = listed(local.chars().filter(|&c| !allowed(c))) {
        return refuse(format!("The email address contains invalid characters before the @-sign: {bad}."));
    }
    if local.ends_with('.') {
        return refuse("An email address cannot have a period immediately before the @-sign.");
    }
    if local.starts_with('.') {
        return refuse("An email address cannot start with a period.");
    }
    refuse("An email address cannot have two periods in a row.")
}

/// The normalized domain (NFKC and lower case) and its ASCII form, checked label by label.
fn domain_name(original: &str) -> Refusal<(String, String)> {
    let domain = original;
    let hostname = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.' || !c.is_ascii();
    let invalid = |bad: String| format!("The part after the @-sign contains invalid characters: {bad}.");
    if let Some(bad) = listed(domain.chars().filter(|&c| !hostname(c))) {
        return Err(invalid(bad));
    }
    unsafe_chars(domain, false)?;
    // a character that only turns into a period when normalized (U+2024) is refused; the full-width one is allowed
    if let Some(bad) = listed(domain.chars().filter(|&c| !c.is_ascii() && c != '\u{ff0e}' && std::iter::once(c).nfkd().any(|d| d == '.'))) {
        return Err(invalid(bad));
    }
    let domain: String = domain.nfkc().collect::<String>().to_lowercase().replace('\u{3002}', ".");
    if let Some(bad) = listed(domain.chars().filter(|&c| !hostname(c))) {
        return refuse(format!("The part after the @-sign contains invalid characters after Unicode normalization: {bad}."));
    }
    let after = "immediately after the @-sign.";
    for (broken, reason) in [
        (domain.ends_with('.'), "An email address cannot end with a period.".to_string()),
        (domain.starts_with('.'), format!("An email address cannot have a period {after}")),
        (domain.contains(".."), "An email address cannot have two periods in a row.".to_string()),
        (domain.ends_with('-'), "An email address cannot end with a hyphen.".to_string()),
        (domain.starts_with('-'), format!("An email address cannot have a hyphen {after}")),
        (domain.contains(".-") || domain.contains("-."), "An email address cannot have a period and a hyphen next to each other.".to_string()),
    ] {
        if broken {
            return Err(reason);
        }
    }
    for label in domain.split('.') {
        let c: Vec<char> = label.chars().take(4).collect();
        if c.len() == 4 && c[2] == '-' && c[3] == '-' && !(c[0] == 'x' && c[1] == 'n') {
            return refuse("An email address cannot have two letters followed by two dashes immediately after the @-sign or after a period, except Punycode.");
        }
    }
    if let Some(bad) = listed(domain.chars().filter(|&c| !c.is_ascii() && !letterlike(c))) {
        return Err(invalid(bad));
    }
    // a non-ASCII label that is too long once encoded is refused while encoding, with the encoder's words
    if domain.split('.').any(|l| !l.is_ascii() && punycode(l).len() + 4 > 63) {
        return refuse("The part after the @-sign is invalid (Label too long).");
    }
    let ascii = ascii_form(&domain);
    if ascii.len() > 253 {
        let diff = ascii.len() - 253;
        return refuse(if ascii == original {
            format!("The email address is too long after the @-sign {}.", too_many(diff))
        } else {
            format!("The email address is too long after the @-sign ({diff} byte{} too many after IDNA encoding).", if diff == 1 { "" } else { "s" })
        });
    }
    if let Some(label) = ascii.split('.').find(|l| l.len() > 63) {
        return refuse(format!("After the @-sign, periods cannot be separated by so many characters {}.", too_many(label.len() - 63)));
    }
    if !domain.contains('.') {
        return refuse("The part after the @-sign is not valid. It should have a period.");
    }
    if !ascii.ends_with(|c: char| c.is_ascii_alphabetic()) {
        return refuse("The part after the @-sign is not valid. It is not within a valid top-level domain.");
    }
    if SPECIAL_USE.iter().any(|d| domain.rsplit('.').next() == Some(*d)) {
        return refuse("The part after the @-sign is a special-use or reserved name that cannot be used with email.");
    }
    Ok((domain, ascii))
}

fn total_length(address: &str, after: Option<&str>) -> Refusal<()> {
    if address.len() <= 254 {
        return Ok(());
    }
    let diff = address.len() - 254;
    let s = if diff > 1 { "s" } else { "" };
    let reason = match after {
        Some(what) => format!("{what} ({diff} byte{s} too many)"),
        None if address.is_ascii() => too_many(diff),
        None => {
            let widest = address.chars().map(char::len_utf8).max().unwrap_or(1);
            let least = (diff / widest).max(1);
            if least == diff { format!("({diff} character{s} too many)") } else { format!("({least}-{diff} character{s} too many)") }
        }
    };
    refuse(format!("The email address is too long {reason}."))
}

/// The normalized, lower-cased address, or the reason `email-validator` gives for refusing it (the text after
/// "value is not a valid email address: ").
pub fn check(text: &str) -> Result<String, String> {
    if text.chars().count() > 2048 {
        return refuse("Length must not exceed 2048 characters");
    }
    if text.contains(['\r', '\n']) {
        return refuse("Carriage return and line feed characters are not allowed");
    }
    let email = pretty(text).trim_matches(py_space);
    let (mut local, mut domain) = split_at(email, &['@', '<'])?;
    let mut display_name = false;
    if domain.starts_with('<') {
        display_name = true;
        let (name, quoted) = unquote(local.trim_end_matches(py_space))?;
        if !quoted {
            if let Some(bad) = listed(name.chars().filter(|&c| (!atext_or_dot(c) && c != ' ') || c == '.')) {
                return refuse(format!("The display name contains invalid characters when not quoted: {bad}."));
            }
        }
        unsafe_chars(&name, true)?;
        if !domain.contains('>') {
            return refuse("An open angle bracket at the start of the email address has to be followed by a close angle bracket at the end.");
        }
        let Some(address) = domain.trim_end_matches(' ').strip_suffix('>') else {
            return refuse("There can't be anything after the email address.");
        };
        (local, domain) = split_at(address[1..].trim_end_matches('>'), &['@'])?;
    }
    let domain = domain.strip_prefix('@').unwrap_or(domain);
    let (local, quoted) = unquote(local)?;
    local_part(&local, quoted)?;
    // the library hands back the NFC form, and checks that form too
    let composed: String = local.nfc().collect();
    if composed != local {
        local_part(&composed, quoted).map_err(|why| format!("After Unicode normalization: {why}"))?;
    }
    if quoted {
        return refuse("Quoting the part before the @-sign is not allowed here.");
    }
    if domain.is_empty() {
        return refuse("There must be something after the @-sign.");
    }
    if domain.starts_with('[') && domain.ends_with(']') {
        return refuse("A bracketed IP address after the @-sign is not allowed here.");
    }
    let (normalized_domain, ascii_domain) = domain_name(domain)?;
    let normalized = format!("{composed}@{normalized_domain}");
    total_length(&format!("{local}@{domain}"), None)?;
    total_length(&normalized, Some("after normalization"))?;
    total_length(&format!("{composed}@{ascii_domain}"), Some("when the part after the @-sign is converted to IDNA ASCII"))?;
    if display_name {
        return refuse("A display name and angle brackets around the email address are not permitted here.");
    }
    Ok(normalized.to_lowercase())
}

/// The normalized, lower-cased address, or None when it is not a valid one.
pub fn validate_email(text: &str) -> Option<String> {
    check(text).ok()
}
