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
    rate_limit(std::env::var("AI_RATE_LIMIT").ok().as_deref())
}

fn rate_limit(raw: Option<&str>) -> usize {
    raw.filter(|r| r.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|r| r.parse::<usize>().ok())
        .filter(|n| *n >= 1)
        .unwrap_or(DEFAULT_RATE_LIMIT)
}

/// Where the AI service listens (AI_SERVICE_URL), without a trailing slash.
pub fn ai_url() -> String {
    std::env::var("AI_SERVICE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string()).trim_end_matches('/').to_string()
}

/// The shared secret the AI service asks for (AI_SERVICE_TOKEN), if one is set.
pub fn ai_token() -> Option<String> {
    std::env::var("AI_SERVICE_TOKEN").ok().filter(|t| !t.is_empty())
}

/// What went wrong talking to the AI service, in the three kinds the API tells apart. The text is for the log.
#[derive(Debug, PartialEq, Eq)]
pub enum CallError {
    /// Could not connect (or connecting took too long): 503.
    Unreachable(String),
    /// Connected, but no answer in time: 504.
    TimedOut(String),
    /// Anything else: 502.
    Failed(String),
}

/// No redirects: the service token must not travel to another host, and the Python backend follows none
/// (a 3xx comes back as an ordinary status).
fn agent(connect: Duration, total: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(connect))
        .timeout_global(Some(total))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into()
}

/// Did this I/O error happen before there was a connection? (`httpx.ConnectError` in the Python backend.)
/// A failed name lookup has no error kind of its own, only the standard library's message.
fn never_connected(io: &std::io::Error) -> bool {
    use std::io::ErrorKind::*;
    matches!(io.kind(), ConnectionRefused | HostUnreachable | NetworkUnreachable | NetworkDown | AddrNotAvailable)
        || io.to_string().starts_with("failed to lookup address")
}

/// `https` says the address was one: a TLS handshake that fails arrives as an I/O error with invalid data.
fn classify(e: &ureq::Error, https: bool) -> CallError {
    use ureq::Error::*;
    let why = e.to_string();
    match e {
        ConnectionFailed | HostNotFound | Tls(_) | Rustls(_) => CallError::Unreachable(why),
        Timeout(t) if matches!(t, ureq::Timeout::Connect | ureq::Timeout::Resolve) => CallError::Unreachable(why),
        Timeout(_) => CallError::TimedOut(why),
        Io(io) if io.kind() == std::io::ErrorKind::TimedOut => CallError::TimedOut(why),
        Io(io) if never_connected(io) => CallError::Unreachable(why),
        Io(io) if https && io.kind() == std::io::ErrorKind::InvalidData => CallError::Unreachable(why),
        _ => CallError::Failed(why),
    }
}

/// `POST {ai}/chat`: the status and at most `MAX_REPLY_BYTES + 1` bytes of the answer (one more than allowed, so
/// the caller can tell "too big" from "just right").
pub fn post_chat(base: &str, body: &str) -> Result<(u16, Vec<u8>), CallError> {
    let mut request = agent(CONNECT_TIMEOUT, CONNECT_TIMEOUT + READ_TIMEOUT)
        .post(format!("{base}/chat"))
        .header("Content-Type", "application/json");
    if let Some(token) = ai_token() {
        request = request.header("X-Service-Token", token);
    }
    let mut response = request.send(body).map_err(|e| classify(&e, base.starts_with("https:")))?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    let mut reader = response.body_mut().as_reader();
    (&mut reader).take(MAX_REPLY_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| match e.kind() {
        std::io::ErrorKind::TimedOut => CallError::TimedOut(e.to_string()),
        _ => CallError::Failed(e.to_string()),
    })?;
    Ok((status, bytes))
}

/// Does the AI service answer its health check with a model set?
pub fn has_a_model(base: &str) -> bool {
    let Ok(mut response) = agent(STATUS_TIMEOUT, STATUS_TIMEOUT).get(format!("{base}/health")).call() else { return false };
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
        assert_eq!(rate_limit(Some("5")), 5);
        for raw in [None, Some(""), Some("0"), Some("-1"), Some("+5"), Some("abc")] {
            assert_eq!(rate_limit(raw), 10, "{raw:?}");
        }
    }

    #[test]
    fn an_unknown_host_or_a_closed_port_is_unreachable() {
        // port 9 on this machine: nothing listens there; `.invalid` never resolves
        for base in ["http://ai.invalid:8001", "http://127.0.0.1:9"] {
            let got = post_chat(base, "{}");
            assert!(matches!(got, Err(CallError::Unreachable(_))), "{base}: {got:?}");
        }
        for kind in [std::io::ErrorKind::HostUnreachable, std::io::ErrorKind::NetworkUnreachable] {
            assert!(matches!(classify(&ureq::Error::Io(kind.into()), false), CallError::Unreachable(_)), "{kind:?}");
        }
        assert!(matches!(classify(&ureq::Error::Io(std::io::ErrorKind::ConnectionReset.into()), false), CallError::Failed(_)));
    }

    /// Answers one request with `answer`; the request's head comes back on the channel.
    fn one_answer(answer: String) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (seen, head) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buffer = [0u8; 4096];
                let n = stream.read(&mut buffer).unwrap();
                let _ = seen.send(String::from_utf8_lossy(&buffer[..n]).into_owned());
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        (base, head)
    }

    #[test]
    fn a_failed_tls_handshake_is_unreachable() {
        // https:// in front of a server that speaks plain HTTP
        let (base, _seen) = one_answer("HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into());
        let got = post_chat(&base.replace("http:", "https:"), "{}");
        assert!(matches!(got, Err(CallError::Unreachable(_))), "{got:?}");
    }

    #[test]
    fn a_redirect_is_not_followed() {
        let (other, other_seen) = one_answer("HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into());
        let moved = format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {other}/chat\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let (base, _seen) = one_answer(moved);
        assert_eq!(post_chat(&base, "{}").unwrap().0, 307);
        assert!(!has_a_model(&base));
        assert!(other_seen.try_recv().is_err(), "the second host was called");
    }

    #[test]
    fn the_status_check_gives_up_after_three_seconds() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); // accepts, never answers
        let base = format!("http://{}", listener.local_addr().unwrap());
        let started = Instant::now();
        assert!(!has_a_model(&base));
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }

    #[test]
    fn the_limiter_allows_the_limit_per_minute_for_everybody() {
        let mut l = ChatLimiter::new();
        for i in 0..3 {
            assert!(l.allow_at(i as f64, 3));
        }
        assert!(!l.allow_at(10.0, 3));
        assert!(l.allow_at(60.5, 3)); // the first call is a minute old
        assert!(l.allow_at(61.0, 3)); // and now the second
        assert!(!l.allow_at(61.5, 3));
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
