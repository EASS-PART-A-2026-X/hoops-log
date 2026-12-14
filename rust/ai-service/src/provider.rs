//! One call to Groq's chat completions API, and what each kind of failure means. The classification is the
//! one Pydantic AI makes (`_model_errors.py`), reduced to the four things the service tells apart.

use std::io::Read;
use std::time::Duration;

use serde_json::Value as Json;

pub const DEFAULT_BASE: &str = "https://api.groq.com";
pub const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ANSWER: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// The per-minute limit. `wait` is how long the provider says to wait, when it says.
    RateLimit { wait: Option<f64> },
    /// The account's quota or credit is used up: busy, and waiting will not help.
    Quota,
    Timeout,
    Other,
}

pub enum Reply {
    /// The provider's completion object.
    Completion(Json),
    /// Groq refused the model's own tool arguments and sends them back in the error: the answer is in there.
    ToolUseFailed(String),
}

const QUOTA_CODES: [&str; 6] = [
    "insufficient_quota",
    "billing_hard_limit_reached",
    "credit_balance_exhausted",
    "organization_spend_limit_exceeded",
    "project_spend_limit_exceeded",
    "organization_usage_limit_exceeded",
];

/// "Please try again in 3.0075s", "14m22.5s", "250ms" -> seconds.
pub fn wait_in_message(message: &str) -> Option<f64> {
    let lower = message.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("try again in") {
        let rest = &lower[from + at + "try again in".len()..];
        let trimmed = rest.trim_start();
        let span: String = trimmed.chars().take_while(|c| c.is_ascii_digit() || "hms.".contains(*c)).collect();
        if trimmed.len() < rest.len() && !span.is_empty() {
            return duration(&span);
        }
        from += at + 1;
    }
    None
}

/// Every `<number><unit>` in the text, added up. None when there is none.
fn duration(span: &str) -> Option<f64> {
    let bytes = span.as_bytes();
    let mut total = None;
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        }
        let number: f64 = span[start..i].parse().ok()?;
        let rest = &span[i..];
        let (unit, length) = if rest.starts_with("ms") {
            (0.001, 2)
        } else if rest.starts_with('h') {
            (3600.0, 1)
        } else if rest.starts_with('m') {
            (60.0, 1)
        } else if rest.starts_with('s') {
            (1.0, 1)
        } else {
            continue;
        };
        *total.get_or_insert(0.0) += number * unit;
        i += length;
    }
    total
}

/// `retry-after-ms`, else `Retry-After` as seconds or as an HTTP date.
fn wait_in_headers(after_ms: Option<&str>, after: Option<&str>) -> Option<f64> {
    if let Some(ms) = after_ms.and_then(|v| v.trim().parse::<f64>().ok()).filter(|ms| (0.0..f64::INFINITY).contains(ms)) {
        return Some(ms / 1000.0);
    }
    let raw = after?.trim();
    if let Ok(seconds) = raw.parse::<i64>() {
        return (seconds >= 0).then_some(seconds as f64);
    }
    let date = chrono::DateTime::parse_from_rfc2822(raw).ok()?;
    Some(((date.timestamp_millis() - chrono::Utc::now().timestamp_millis()) as f64 / 1000.0).max(0.0))
}

fn field<'a>(body: &'a Json, key: &str) -> Option<&'a str> {
    body.get("error")?.get(key)?.as_str()
}

fn classify(status: u16, body: &Json, text: &str, header_wait: Option<f64>) -> Failure {
    let (code, kind) = (field(body, "code"), field(body, "type"));
    if [code, kind].iter().flatten().any(|c| QUOTA_CODES.contains(c)) {
        return Failure::Quota;
    }
    if [code, kind].iter().flatten().any(|c| c.contains("overloaded")) {
        return Failure::Other;
    }
    match status {
        408 => Failure::Timeout,
        402 => Failure::Quota,
        429 => Failure::RateLimit { wait: header_wait.or_else(|| wait_in_message(text)) },
        _ => Failure::Other,
    }
}

/// The arguments inside Groq's `tool_use_failed` error, if this is one.
fn tool_use_failed(body: &Json) -> Option<String> {
    let inner = body.get("error").unwrap_or(body);
    if inner.get("code")?.as_str()? != "tool_use_failed" || inner.get("type")?.as_str()? != "invalid_request_error" {
        return None;
    }
    inner.get("message")?.as_str()?;
    Some(inner.get("failed_generation")?.as_str()?.to_string())
}

pub fn base_url() -> String {
    std::env::var("GROQ_BASE_URL").unwrap_or_else(|_| DEFAULT_BASE.into()).trim_end_matches('/').to_string()
}

pub fn call(base: &str, key: &str, body: &Json, timeout: Duration) -> Result<Reply, Failure> {
    // no redirects: the key must not travel to another host
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let failed = |e: &ureq::Error| match e {
        ureq::Error::Timeout(_) => Failure::Timeout,
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => Failure::Timeout,
        _ => Failure::Other,
    };
    let mut response = agent
        .post(format!("{base}/openai/v1/chat/completions"))
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|e| failed(&e))?;
    let status = response.status().as_u16();
    let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let header_wait = wait_in_headers(header("retry-after-ms").as_deref(), header("retry-after").as_deref());
    let mut bytes = Vec::new();
    response.body_mut().as_reader().take(MAX_ANSWER).read_to_end(&mut bytes).map_err(|e| match e.kind() {
        std::io::ErrorKind::TimedOut => Failure::Timeout,
        _ => Failure::Other,
    })?;
    let text = String::from_utf8_lossy(&bytes);
    let parsed: Option<Json> = serde_json::from_str(&text).ok();
    if (200..300).contains(&status) {
        return parsed.map(Reply::Completion).ok_or(Failure::Other);
    }
    let parsed = parsed.unwrap_or(Json::Null);
    if status == 400 {
        if let Some(generation) = tool_use_failed(&parsed) {
            return Ok(Reply::ToolUseFailed(generation));
        }
    }
    Err(classify(status, &parsed, &text, header_wait))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_is_read_from_the_message() {
        assert_eq!(wait_in_message("Please try again in 3.0075s."), Some(3.0075));
        assert_eq!(wait_in_message("Try Again In 14m22.5s"), Some(862.5));
        assert_eq!(wait_in_message("try again in 250ms"), Some(0.25));
        assert_eq!(wait_in_message("try again in 1h"), Some(3600.0));
        for none in ["slow down", "try again in a while", "try again in 5"] {
            assert_eq!(wait_in_message(none), None, "{none}");
        }
    }

    #[test]
    fn the_headers_come_first_and_bad_ones_are_ignored() {
        assert_eq!(wait_in_headers(Some("200"), Some("9")), Some(0.2));
        assert_eq!(wait_in_headers(Some("-1"), Some("9")), Some(9.0));
        assert_eq!(wait_in_headers(None, Some("-3")), None);
        assert_eq!(wait_in_headers(None, Some("Wed, 21 Oct 2015 07:28:00 GMT")), Some(0.0));
        assert_eq!(wait_in_headers(None, Some("soon")), None);
    }
}
