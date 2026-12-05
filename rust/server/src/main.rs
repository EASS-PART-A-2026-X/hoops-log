//! The Hoops Log API in Rust: the same endpoints as the Python backend, built to be compared with it.
//!
//! It never touches the real app: it refuses port 8000 and the Python backend's database
//! (`.../data/app.db`), and keeps its own data in `./data/rust-app.db` unless told otherwise.

mod app;
mod chart;
mod db;
mod demo;
mod errors;
mod models;
mod out;
mod security;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use axum::response::Response;

fn percent_decode(text: &str, plus_is_space: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() + 0 && bytes.get(i + 1).zip(bytes.get(i + 2)).is_some_and(|(a, b)| a.is_ascii_hexdigit() && b.is_ascii_hexdigit()) => {
                out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap());
                i += 3;
            }
            b'+' if plus_is_space => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (percent_decode(k, true), percent_decode(v, true)),
            None => (percent_decode(p, true), String::new()),
        })
        .collect()
}

async fn entry(State(app): State<Arc<app::App>>, ConnectInfo(peer): ConnectInfo<SocketAddr>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match axum::body::to_bytes(body, 4 * 1024 * 1024).await {
        Ok(b) => b.to_vec(),
        Err(_) => return Response::builder().status(StatusCode::PAYLOAD_TOO_LARGE).body(Body::empty()).unwrap(),
    };
    let headers: HashMap<String, String> = parts.headers.iter().filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_lowercase(), v.to_string()))).collect();
    let req = app::Req {
        method: parts.method.to_string(),
        path: percent_decode(parts.uri.path(), false),
        query: parts.uri.query().map(parse_query).unwrap_or_default(),
        headers,
        body: bytes,
        peer: Some(peer.ip().to_string()),
    };
    // hashing a password takes about a tenth of a second: keep it off the async threads
    let resp = tokio::task::spawn_blocking(move || app::handle(&app, &req)).await.expect("handler did not panic");
    let mut builder = Response::builder().status(resp.status);
    if let Some(ct) = resp.content_type {
        builder = builder.header("content-type", ct);
    }
    for (k, v) in &resp.headers {
        if let (Ok(k), Ok(v)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
            builder = builder.header(k, v);
        }
    }
    builder.body(Body::from(resp.body)).unwrap()
}

fn database_path(url: &str) -> Result<String, String> {
    let rest = url.strip_prefix("sqlite://").ok_or("DATABASE_URL must start with sqlite:// (the Rust server supports SQLite only for now)")?;
    let path = match rest.strip_prefix('/') {
        Some("") | None if rest.is_empty() => return Ok(":memory:".into()),
        Some(p) => p.to_string(), // sqlite:///relative.db -> relative.db ; sqlite:////abs.db -> /abs.db
        None => rest.to_string(),
    };
    let normalized = path.replace('\\', "/");
    if normalized.ends_with("data/app.db") || normalized == "app.db" {
        return Err(format!("refusing '{path}': that is the Python backend's own database file. Use another name (default: ./data/rust-app.db)."));
    }
    Ok(path)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str, default: &str| -> String {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| default.to_string())
    };
    let host = arg("--host", "127.0.0.1");
    let port: u16 = arg("--port", "8030").parse().expect("--port must be a number");
    if port == 8000 {
        eprintln!("refusing port 8000: that is the Python backend's port (and your real data)");
        std::process::exit(2);
    }
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:///./data/rust-app.db".into());
    let path = database_path(&url).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    if path != ":memory:" {
        if let Some(dir) = std::path::Path::new(&path).parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).expect("can create the database folder");
        }
    }
    let conn = db::open(&path).expect("can open the database");
    let origins = std::env::var("FRONTEND_ORIGINS")
        .unwrap_or_else(|_| "http://localhost:5173,http://127.0.0.1:5173".into())
        .split(',')
        .map(|o| o.trim().to_string())
        .filter(|o| !o.is_empty())
        .collect();
    let config = app::Config { origins, client_ip_header: std::env::var("CLIENT_IP_HEADER").unwrap_or_default() };
    let app = Arc::new(app::App::new(conn, config));
    let router = Router::new().fallback(entry).with_state(app);
    let addr: SocketAddr = format!("{host}:{port}").parse().expect("valid --host and --port");
    let listener = tokio::net::TcpListener::bind(addr).await.expect("can bind the port");
    println!("hoops-server listening on http://{addr} (database: {path})");
    axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
}
