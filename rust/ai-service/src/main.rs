//! Deni's brain in Rust: the same `/chat` and `/health` as `ai-service/`, to be compared with it.
//!
//! Same settings: `AI_MODEL` (`test`, a `groq:` name, or a comma-separated chain), `GROQ_API_KEY`,
//! `GROQ_BASE_URL`, `AI_SERVICE_TOKEN`, `AI_REQUIRE_TOKEN`. Only Groq is supported.

mod agent;
mod output;
mod provider;
mod request;

use std::net::SocketAddr;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde_json::{Value as Json, json};

use agent::{Error, Setup};
use provider::Failure;
use request::Prompt;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default().trim().to_string()
}

fn configured_model() -> Option<String> {
    Some(env("AI_MODEL")).filter(|m| !m.is_empty())
}

/// Fails closed: anything except an empty value or a clear no counts as yes.
fn token_required(value: &str) -> bool {
    !matches!(value.to_lowercase().as_str(), "" | "0" | "false" | "no" | "off")
}

/// Compares every byte whatever happens, so the time taken does not say how much was right.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

enum Model {
    Test,
    Groq(Setup),
}

/// None: no model configured. Err: the model is set up wrong.
fn model(spec: Option<String>) -> Result<Option<Model>, ()> {
    let Some(spec) = spec else { return Ok(None) };
    let names: Vec<&str> = spec.split(',').map(str::trim).filter(|n| !n.is_empty()).collect();
    let chain = names.len() > 1;
    if names == ["test"] {
        return Ok(Some(Model::Test));
    }
    let models: Option<Vec<String>> = names.iter().map(|n| n.strip_prefix("groq:").map(str::to_string)).collect();
    let key = std::env::var("GROQ_API_KEY").unwrap_or_default();
    match models {
        Some(models) if !models.is_empty() && !key.is_empty() => {
            Ok(Some(Model::Groq(Setup { models, base: provider::base_url(), key })))
        }
        // a single bad name is only noticed when it is used; a chain at once
        _ if chain => Err(()),
        _ => Ok(Some(Model::Groq(Setup { models: vec![], base: String::new(), key: String::new() }))),
    }
}

fn reply(status: u16, body: &Json) -> (u16, String) {
    (status, body.to_string())
}

fn detail(status: u16, message: &str) -> (u16, String) {
    reply(status, &json!({"detail": message}))
}

const NOT_SET_UP: &str = "The AI model is not set up correctly.";

fn failed(error: &Error) -> (u16, String) {
    let busy = |f: &Failure| matches!(f, Failure::RateLimit { .. } | Failure::Quota);
    match error {
        Error::Provider(all) if all.iter().any(busy) => detail(429, "The AI model is busy. Try again in a minute."),
        Error::Provider(all) if all.iter().all(|f| *f == Failure::Timeout) => detail(504, "The AI model took too long to answer."),
        Error::Deadline => detail(504, "The AI model took too long to answer."),
        Error::Crash => detail(500, "The AI service had an unexpected problem."),
        _ => detail(502, "The AI model could not give a usable answer."),
    }
}

/// `POST /chat`, in FastAPI's order: the body is read, then the token, then the model, then the body is checked.
fn chat(content_type: Option<&str>, token: Option<&str>, raw: &[u8]) -> (u16, String) {
    let body = match request::read(content_type, raw) {
        Ok(body) => body,
        Err(refusal) => return refusal,
    };
    let expected = env("AI_SERVICE_TOKEN");
    let wrong = if expected.is_empty() {
        token_required(&env("AI_REQUIRE_TOKEN"))
    } else {
        !token.is_some_and(|t| same(t.as_bytes(), expected.as_bytes()))
    };
    if wrong {
        return detail(401, "Missing or wrong service token.");
    }
    let spec = configured_model();
    let Ok(model) = model(spec) else { return detail(503, NOT_SET_UP) };
    let asked = match request::check(&body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let Some(model) = model else { return detail(503, "No AI model is configured (set AI_MODEL).") };
    let setup = match model {
        Model::Test => return reply(200, &json!({"reply": "a", "proposals": [], "model": "test"})),
        Model::Groq(setup) if setup.models.is_empty() => return detail(503, NOT_SET_UP),
        Model::Groq(setup) => setup,
    };
    let mut marker = [0u8; 6];
    if getrandom::fill(&mut marker).is_err() {
        return detail(500, "The AI service had an unexpected problem.");
    }
    let marker: String = marker.iter().map(|b| format!("{b:02x}")).collect();
    match agent::chat(&setup, &asked.prompt(&format!("chat-{marker}")), request::today()) {
        Ok(done) => {
            eprintln!("INFO: chat used {} model calls, {} input and {} output tokens", done.calls, done.input_tokens, done.output_tokens);
            let proposals: Vec<Json> = done
                .answer
                .proposals
                .iter()
                .map(|s| {
                    let d = s.game_date;
                    json!({"x": s.x, "y": s.y, "made": s.made, "game_date": format!("{:04}-{:02}-{:02}", d.year, d.month, d.day), "note": s.note, "quote": s.quote})
                })
                .collect();
            reply(200, &json!({"reply": done.answer.reply, "proposals": proposals, "model": done.model}))
        }
        Err(error) => {
            eprintln!("WARNING: AI model failed: {error:?}");
            failed(&error)
        }
    }
}

async fn entry(request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let header = |name: &str| parts.headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let method = parts.method.as_str().to_string();
    let allowed = match parts.uri.path() {
        "/chat" => "POST",
        "/health" => "GET",
        _ => return answer(detail(404, "Not Found"), None),
    };
    if method != allowed {
        return answer(detail(405, "Method Not Allowed"), Some(allowed));
    }
    if allowed == "GET" {
        return answer(reply(200, &json!({"status": "ok", "model": configured_model()})), None);
    }
    let bytes = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(error) if std::error::Error::source(&error).is_some_and(|s| s.is::<http_body_util::LengthLimitError>()) => {
            return answer(detail(413, "Request body too large"), None);
        }
        // the caller hung up or sent a broken body: not a size problem
        Err(_) => return answer(detail(400, "The request body could not be read."), None),
    };
    let (content_type, token) = (header("content-type"), header("x-service-token"));
    // the model call takes seconds: keep it off the async threads
    let result = tokio::task::spawn_blocking(move || chat(content_type.as_deref(), token.as_deref(), &bytes)).await;
    answer(result.unwrap_or_else(|_| detail(500, "The AI service had an unexpected problem.")), None)
}

fn answer((status, body): (u16, String), allow: Option<&str>) -> Response {
    let mut builder = Response::builder().status(StatusCode::from_u16(status).expect("a status")).header(header::CONTENT_TYPE, "application/json");
    if let Some(allow) = allow {
        builder = builder.header(header::ALLOW, allow);
    }
    builder.body(Body::from(body)).expect("a response")
}

fn arguments() -> Result<SocketAddr, String> {
    let (mut host, mut port) = ("127.0.0.1".to_string(), None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next().ok_or(format!("{arg} needs a value"))?;
        match arg.as_str() {
            "--host" => host = value,
            "--port" => port = Some(value.parse::<u16>().map_err(|_| "--port must be a number".to_string())?),
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    let port = port.ok_or("usage: hoops_ai --port N [--host 127.0.0.1]")?;
    format!("{host}:{port}").parse().map_err(|_| "--host must be an IP address".to_string())
}

/// The JSON reader goes 5,000 levels deep, which needs about 12 MB of stack.
const THREAD_STACK: usize = 64 * 1024 * 1024;
const MAX_REQUEST_THREADS: usize = 64;
const MAX_BODY: usize = 4 * 1024 * 1024;

fn main() {
    let address = arguments().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    if token_required(&env("AI_REQUIRE_TOKEN")) && env("AI_SERVICE_TOKEN").is_empty() {
        eprintln!("AI_REQUIRE_TOKEN is set but AI_SERVICE_TOKEN is empty: set the token (the same value the backend sends) or unset AI_REQUIRE_TOKEN");
        std::process::exit(3);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(THREAD_STACK)
        .max_blocking_threads(MAX_REQUEST_THREADS)
        .build()
        .expect("can start the runtime");
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(address).await.unwrap_or_else(|e| {
            eprintln!("cannot listen on {address}: {e}");
            std::process::exit(2);
        });
        axum::serve(listener, Router::new().fallback(entry)).await.expect("serve");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_requirement_fails_closed() {
        for no in ["", "0", "False", "no", "OFF"] {
            assert!(!token_required(no), "{no}");
        }
        for yes in ["1", "true", "ture", "yes"] {
            assert!(token_required(yes), "{yes}");
        }
    }

    #[test]
    fn the_status_says_the_most_useful_true_thing() {
        let status = |f: &[Failure]| failed(&Error::Provider(f.to_vec())).0;
        assert_eq!(status(&[Failure::Other, Failure::Quota]), 429);
        assert_eq!(status(&[Failure::Timeout, Failure::Timeout]), 504);
        assert_eq!(status(&[Failure::Timeout, Failure::Other]), 502);
        assert_eq!(failed(&Error::Unusable).0, 502);
        assert_eq!(failed(&Error::Deadline).0, 504);
    }
}
