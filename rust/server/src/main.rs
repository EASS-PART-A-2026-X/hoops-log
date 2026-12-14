//! The Hoops Log API in Rust: the same endpoints as the Python backend, built to be compared with it.
//!
//! By default it cannot touch the real app: it refuses port 8000, a Postgres database that is remote or not named
//! like a test one, and the Python backend's database
//! (`.../data/app.db`), and keeps its own data in `./data/rust-app.db` unless told otherwise.

mod ai;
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

/// `%41` becomes `A` (and `+` a space, in a query). Bad escapes stay as typed; bytes that are not UTF-8 become U+FFFD.
fn percent_decode(text: &str, plus_is_space: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if bytes.get(i + 1).zip(bytes.get(i + 2)).is_some_and(|(a, b)| a.is_ascii_hexdigit() && b.is_ascii_hexdigit()) => {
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
        Err(_) => {
            return Response::builder()
                .status(StatusCode::PAYLOAD_TOO_LARGE)
                .header("content-type", "application/json")
                .body(Body::from(r#"{"detail":"Request body too large"}"#))
                .unwrap();
        }
    };
    let headers: HashMap<String, String> = parts.headers.iter().filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_lowercase(), v.to_string()))).collect();
    let req = app::Req {
        method: parts.method.to_string(),
        path: percent_decode(parts.uri.path(), false),
        raw_query: parts.uri.query().unwrap_or("").to_string(),
        query: parts.uri.query().map(parse_query).unwrap_or_default(),
        headers,
        body: bytes,
        peer: Some(peer.ip().to_string()),
    };
    // hashing a password takes about a tenth of a second: keep it off the async threads
    let resp = match tokio::task::spawn_blocking(move || app::handle(&app, &req)).await {
        Ok(resp) => resp,
        Err(e) => {
            eprintln!("a handler failed: {e}");
            errors::Resp { status: 500, headers: vec![], content_type: Some("text/plain; charset=utf-8"), body: b"Internal Server Error".to_vec() }
        }
    };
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

/// The Postgres address in `url`, or None when it is not one. `postgresql+psycopg://` (the Python backend's
/// spelling) is accepted too. This server is built to be compared with the Python one and must not reach real
/// data by accident, so by default the database must be on this machine (`allow_remote`) and its name must
/// have `test` as a word of it, as in `hoops_test` (`allow_any_name`).
fn postgres_address(url: &str, allow_remote: bool, allow_any_name: bool) -> Result<Option<String>, String> {
    let Some(rest) = ["postgresql+psycopg://", "postgresql://", "postgres://"].iter().find_map(|p| url.strip_prefix(p)) else {
        return Ok(None);
    };
    let address = format!("postgresql://{rest}");
    let config: postgres::Config = address.parse().map_err(|e| format!("DATABASE_URL is not a usable postgresql:// address: {}", db::causes(&e)))?;
    if !db::is_local(&config) && !allow_remote {
        return Err("refusing a database that is not on this machine; set ALLOW_REMOTE_DATABASE=1 to use it".into());
    }
    // with no name in the address, Postgres takes the user's
    let name = config.get_dbname().or(config.get_user()).unwrap_or("");
    let throwaway = name.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| word.eq_ignore_ascii_case("test"));
    if !throwaway && !allow_any_name {
        return Err(format!("refusing the database '{name}': its name has no 'test' word (like hoops_test), so it may hold real data; set ALLOW_ANY_DATABASE=1 to use it"));
    }
    Ok(Some(address))
}

/// The file a `DATABASE_URL` names, or ":memory:". Written like SQLAlchemy's SQLite addresses:
/// `sqlite://` and `sqlite:///` are in memory, `sqlite:///dir/x.db` is a relative file, `sqlite:////abs/x.db` an
/// absolute one. Refuses any file named `app.db`: that is the Python backend's own database name, and this
/// server must never open it (its default is `./data/rust-app.db`).
fn database_path(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("sqlite://")
        .ok_or("DATABASE_URL must start with sqlite:// or postgresql://")?;
    let path = rest.strip_prefix('/').unwrap_or(rest);
    if path.is_empty() || path == ":memory:" {
        return Ok(":memory:".into());
    }
    let file_name = path.replace('\\', "/").rsplit('/').next().unwrap_or("").to_string();
    if file_name.eq_ignore_ascii_case("app.db") || path.starts_with("file:") {
        return Err(format!("refusing '{path}': a file named app.db (any capitals) is the Python backend's database, and file: addresses are not accepted. Use another name (default: ./data/rust-app.db)."));
    }
    Ok(path.to_string())
}

/// Threads get a 64 MB stack: a JSON document nested 5,000 levels deep (the limit) needs 8 to 12 MB of it.
/// Only the pages a thread touches are used, but the address space is reserved, so the number of threads
/// that can run requests at once is capped (64 x 64 MB = 4 GB of address space at most).
const THREAD_STACK: usize = 64 << 20;
const MAX_REQUEST_THREADS: usize = 64;

fn fail(message: String) -> ! {
    eprintln!("{message}");
    std::process::exit(2);
}

/// Open what `DATABASE_URL` names; also says what to print about it (never the password).
fn open_database() -> (db::Db, String) {
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:///./data/rust-app.db".into());
    let allowed = |name: &str| std::env::var(name).is_ok_and(|v| v == "1");
    if let Some(address) = postgres_address(&url, allowed("ALLOW_REMOTE_DATABASE"), allowed("ALLOW_ANY_DATABASE")).unwrap_or_else(|e| fail(e)) {
        let conn = db::open_postgres(&address).unwrap_or_else(|e| fail(format!("cannot open the Postgres database: {e}")));
        return (conn, "postgresql".into());
    }
    let path = database_path(&url).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    if path != ":memory:" {
        // a link with another name that leads to app.db is caught here, once the real file name is known
        if let Ok(real) = std::fs::canonicalize(&path) {
            if real.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("app.db")) {
                eprintln!("refusing '{path}': it leads to {}, the Python backend's database", real.display());
                std::process::exit(2);
            }
        }
        if let Some(dir) = std::path::Path::new(&path).parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).expect("can create the database folder");
        }
    }
    let conn = db::open(&path).expect("can open the database");
    (conn, path)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str, default: &str| -> String {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| default.to_string())
    };
    let host = arg("--host", "127.0.0.1");
    let port: u16 = arg("--port", "8030").parse().unwrap_or_else(|_| fail("--port must be a number".into()));
    if port == 8000 {
        fail("refusing port 8000: that is the Python backend's port (and your real data)".into());
    }
    // Arguments and port first, the database last: a Postgres client must never be dropped inside the async
    // runtime (its own runtime then panics), so nothing that can fail may come after it.
    let addr: SocketAddr = format!("{host}:{port}").parse().unwrap_or_else(|_| fail(format!("--host '{host}' is not an IP address")));
    let listener = std::net::TcpListener::bind(addr).unwrap_or_else(|e| fail(format!("cannot listen on {addr}: {e}")));
    listener.set_nonblocking(true).unwrap_or_else(|e| fail(format!("cannot listen on {addr}: {e}")));
    let (conn, shown) = open_database();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(THREAD_STACK)
        .max_blocking_threads(MAX_REQUEST_THREADS)
        .build()
        .expect("can start the runtime")
        .block_on(run(conn, shown, listener));
}

async fn run(conn: db::Db, shown: String, listener: std::net::TcpListener) {
    let origins = std::env::var("FRONTEND_ORIGINS")
        .unwrap_or_else(|_| "http://localhost:5173,http://127.0.0.1:5173".into())
        .split(',')
        .map(|o| o.trim().to_string())
        .filter(|o| !o.is_empty())
        .collect();
    let config = app::Config { origins, client_ip_header: std::env::var("CLIENT_IP_HEADER").unwrap_or_default() };
    let app = Arc::new(app::App::new(conn, config));
    let router = Router::new().fallback(entry).with_state(app);
    let listener = tokio::net::TcpListener::from_std(listener).expect("the socket is ready for the runtime");
    let addr = listener.local_addr().expect("a bound socket has an address");
    println!("hoops-server listening on http://{addr} (database: {shown})");
    axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("/shots/%31", false), "/shots/1");
        assert_eq!(percent_decode("a+b", false), "a+b");
        assert_eq!(percent_decode("a+b%20c", true), "a b c");
        assert_eq!(percent_decode("100%", false), "100%");
        assert_eq!(percent_decode("%zz%4", false), "%zz%4");
        assert_eq!(percent_decode("%C3%A9", false), "é");
        assert_eq!(percent_decode("%FF", false), "\u{fffd}");
    }

    #[test]
    fn query_parsing() {
        assert_eq!(parse_query("a=1&b=2"), [("a".into(), "1".into()), ("b".into(), "2".into())]);
        assert_eq!(parse_query("player=%E2%82%AA&x"), [("player".into(), "\u{20aa}".into()), ("x".into(), "".into())]);
        assert_eq!(parse_query("a=1&&a=2"), [("a".into(), "1".into()), ("a".into(), "2".into())]);
        assert!(parse_query("").is_empty());
        assert_eq!(parse_query("q=a+b=c"), [("q".into(), "a b=c".into())]);
    }

    #[test]
    fn database_addresses() {
        assert_eq!(database_path("sqlite:///./data/rust-app.db").unwrap(), "./data/rust-app.db");
        assert_eq!(database_path("sqlite:////tmp/x.db").unwrap(), "/tmp/x.db");
        assert_eq!(database_path("sqlite://").unwrap(), ":memory:");
        assert_eq!(database_path("sqlite:///").unwrap(), ":memory:");
        assert_eq!(database_path("sqlite:///:memory:").unwrap(), ":memory:");
        // the Python backend's database, however it is spelled
        for bad in ["sqlite:///app.db", "sqlite:///./app.db", "sqlite:///./data/app.db", "sqlite:////home/u/backend/data/app.db", "sqlite:///data\\app.db"] {
            assert!(database_path(bad).is_err(), "{bad} must be refused");
        }
        for bad in ["sqlite:///App.DB", "sqlite:///data/APP.db", "sqlite:///file:app.db?mode=rw", "sqlite:///file:other.db"] {
            assert!(database_path(bad).is_err(), "{bad} must be refused");
        }
        assert!(database_path("postgresql://x/y").is_err());
        assert!(database_path("sqlite:///my-app.db").is_ok());
    }

    #[test]
    fn postgres_addresses() {
        for local in ["postgresql://u:p@127.0.0.1:5432/x_test", "postgres://u@localhost/test", "postgresql+psycopg://u@[::1]/x_test", "postgresql://test@localhost"] {
            assert!(postgres_address(local, false, false).unwrap().unwrap().starts_with("postgresql://"), "{local}");
        }
        for remote in ["postgresql://u:p@db.example.com/x_test", "postgresql://u@localhost,db.example.com/x_test", "postgresql://u@localhost/x_test?hostaddr=10.0.0.1"] {
            assert!(postgres_address(remote, false, true).is_err(), "{remote} must be refused");
            assert!(postgres_address(remote, true, false).unwrap().is_some(), "{remote}");
        }
        // a database on this machine that does not look like a throwaway one
        for real in ["postgresql://u@localhost/hoops", "postgresql://u@localhost/latest", "postgresql://u@localhost/contest_results", "postgresql://postgres@127.0.0.1"] {
            assert!(postgres_address(real, true, false).is_err(), "{real} must be refused");
            assert!(postgres_address(real, false, true).unwrap().is_some(), "{real}");
        }
        assert!(postgres_address("postgresql://u@localhost/x_test?sslmode=verify-full", false, false).unwrap_err().contains("sslmode"));
        assert_eq!(postgres_address("sqlite:///x.db", false, false), Ok(None));
    }
}
