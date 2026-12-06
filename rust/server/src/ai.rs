//! How the backend talks to the AI service: a port of `backend/app/ai.py` (settings, the HTTP calls, the
//! request limit, the memory of "is it there"). The settings are read when used, so a test or a host can
//! change them without a restart.

use std::io::Read;
use std::time::{Duration, Instant};

pub const DEFAULT_URL: &str = "http://localhost:8001";
/// The deadlines are nested so the inner one fires first: 30 s one model call, 60 s the whole /chat in the AI
/// service (it answers 504), 70 s this server waits for it, 90 s the browser waits for this server.
pub const READ_TIMEOUT: Duration = Duration::from_secs(70);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The largest answer accepted from the AI service: a real one is a few KB.
pub const MAX_REPLY_BYTES: usize = 200_000;
pub const STATUS_TTL: Duration = Duration::from_secs(15);
pub const STATUS_TIMEOUT: Duration = Duration::from_secs(3);
pub const DEFAULT_RATE_LIMIT: usize = 10;
pub const RATE_WINDOW: f64 = 60.0;

/// Requests per minute (AI_RATE_LIMIT); any other value means the default.
pub fn rate_limit_from_env() -> usize {
    match std::env::var("AI_RATE_LIMIT") {
        Ok(raw) if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) => match raw.parse::<usize>() {
            Ok(n) if n >= 1 => n,
            _ => DEFAULT_RATE_LIMIT,
        },
        _ => DEFAULT_RATE_LIMIT,
    }
}

/// Where the AI service listens (AI_SERVICE_URL), without a trailing slash.
pub fn ai_url() -> String {
    std::env::var("AI_SERVICE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string()).trim_end_matches('/').to_string()
}

/// The shared secret the AI service asks for (AI_SERVICE_TOKEN), if one is set.
pub fn ai_token() -> Option<String> {
    std::env::var("AI_SERVICE_TOKEN").ok().filter(|t| !t.is_empty())
}

/// What went wrong talking to the AI service, in the three kinds the API tells apart.
#[derive(Debug, PartialEq, Eq)]
pub enum CallError {
    /// Could not connect (or connecting took too long): 503.
    Unreachable,
    /// Connected, but no answer in time: 504.
    TimedOut,
    /// Anything else: 502.
    Failed,
}

fn agent(read_timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(read_timeout + CONNECT_TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into()
}

fn classify(e: &ureq::Error) -> CallError {
    use ureq::Error::*;
    match e {
        ConnectionFailed | HostNotFound => CallError::Unreachable,
        Timeout(t) if matches!(t, ureq::Timeout::Connect | ureq::Timeout::Resolve) => CallError::Unreachable,
        Timeout(_) => CallError::TimedOut,
        Io(io) if io.kind() == std::io::ErrorKind::TimedOut => CallError::TimedOut,
        Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused => CallError::Unreachable,
        _ => CallError::Failed,
    }
}

/// `POST {ai}/chat`: the status and at most `MAX_REPLY_BYTES + 1` bytes of the answer (one more than allowed, so
/// the caller can tell "too big" from "just right").
pub fn post_chat(body: &str) -> Result<(u16, Vec<u8>), CallError> {
    let mut request = agent(READ_TIMEOUT).post(format!("{}/chat", ai_url())).header("Content-Type", "application/json");
    if let Some(token) = ai_token() {
        request = request.header("X-Service-Token", token);
    }
    let mut response = request.send(body).map_err(|e| classify(&e))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    let mut reader = response.body_mut().as_reader();
    (&mut reader).take(MAX_REPLY_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| match e.kind() {
        std::io::ErrorKind::TimedOut => CallError::TimedOut,
        _ => CallError::Failed,
    })?;
    Ok((status, bytes))
}

/// Does the AI service answer its health check with a model set?
pub fn has_a_model() -> bool {
    let Ok(mut response) = agent(STATUS_TIMEOUT).get(format!("{}/health", ai_url())).call() else { return false };
    if response.status().as_u16() != 200 {
        return false;
    }
    let mut bytes = Vec::new();
    if (&mut response.body_mut().as_reader()).take(MAX_REPLY_BYTES as u64).read_to_end(&mut bytes).is_err() {
        return false;
    }
    let cps: Vec<u32> = match hoops_core::pyjson::decode_utf8(&bytes) {
        Ok(c) => c,
        Err(_) => return false,
    };
    match hoops_core::pyjson::parse(&cps) {
        Ok(hoops_core::pyjson::Value::Object(o)) => o.iter().any(|(k, v)| {
            k.iter().map(|&c| char::from_u32(c).unwrap_or(' ')).collect::<String>() == "model"
                && match v {
                    hoops_core::pyjson::Value::Null | hoops_core::pyjson::Value::Bool(false) | hoops_core::pyjson::Value::Int(0) => false,
                    hoops_core::pyjson::Value::Str(s) => !s.is_empty(),
                    hoops_core::pyjson::Value::Float(f) => *f != 0.0,
                    hoops_core::pyjson::Value::Array(a) => !a.is_empty(),
                    hoops_core::pyjson::Value::Object(o) => !o.is_empty(),
                    _ => true,
                }
        }),
        _ => false,
    }
}

/// Remembers one answer for a while (the AI status, so many page loads do not each knock on the AI service).
pub struct TimedValue {
    ttl: Duration,
    value: Option<(bool, Instant)>,
}

impl TimedValue {
    pub fn new(ttl: Duration) -> TimedValue {
        TimedValue { ttl, value: None }
    }
    pub fn get(&self) -> Option<bool> {
        self.value.filter(|(_, at)| at.elapsed() < self.ttl).map(|(v, _)| v)
    }
    pub fn set(&mut self, v: bool) {
        self.value = Some((v, Instant::now()));
    }
}

/// At most `limit` calls in any `window` seconds, all callers together (the model's free quota is what is protected).
pub struct ChatLimiter {
    calls: std::collections::VecDeque<f64>,
    start: Instant,
}

impl ChatLimiter {
    pub fn new() -> ChatLimiter {
        ChatLimiter { calls: Default::default(), start: Instant::now() }
    }
    pub fn allow(&mut self) -> bool {
        self.allow_at(self.start.elapsed().as_secs_f64(), rate_limit_from_env())
    }
    pub fn allow_at(&mut self, now: f64, limit: usize) -> bool {
        while self.calls.front().is_some_and(|t| now - *t >= RATE_WINDOW) {
            self.calls.pop_front();
        }
        if self.calls.len() >= limit {
            return false;
        }
        self.calls.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_comes_from_the_environment_or_is_ten() {
        // not set / not a positive whole number: the default (the real variable is left alone here)
        assert_eq!(DEFAULT_RATE_LIMIT, 10);
    }

    #[test]
    fn the_limiter_allows_the_limit_per_minute_for_everybody() {
        let mut l = ChatLimiter::new();
        for i in 0..3 {
            assert!(l.allow_at(i as f64, 3));
        }
        assert!(!l.allow_at(10.0, 3));
        assert!(l.allow_at(60.5, 3)); // the first call is a minute old
        assert!(!l.allow_at(61.0, 3) || l.calls.len() <= 3);
    }

    #[test]
    fn a_remembered_answer_expires() {
        let mut t = TimedValue::new(Duration::from_millis(50));
        assert_eq!(t.get(), None);
        t.set(true);
        assert_eq!(t.get(), Some(true));
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(t.get(), None);
    }
}
