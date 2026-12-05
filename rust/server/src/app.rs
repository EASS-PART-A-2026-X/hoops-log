//! The API: routing and the endpoint handlers, written from the Python backend's routers.
//! `handle` is a plain function from a request to a response, so it can be tested without a socket.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use chrono::{Duration, SecondsFormat, Utc};
use hoops_core::pyjson::{self, Value};
use hoops_core::validate;
use hoops_core::{court, names, text as coretext};
use rusqlite::Connection;

use crate::db::{self, ShotRow, User};
use crate::errors::*;
use crate::models::{self, Obj};
use crate::out::{J, echo, obj, s};
use crate::security::{self, RateLimiter};
use crate::{chart, demo};

pub struct Config {
    pub origins: Vec<String>,
    pub client_ip_header: String,
}

pub struct Limiters {
    pub login_attempts: RateLimiter,
    pub login_failures: RateLimiter,
    pub register_attempts: RateLimiter,
}

pub struct App {
    pub conn: Mutex<Connection>,
    pub limits: Mutex<Limiters>,
    pub config: Config,
    pub dummy_hash: String,
}

impl App {
    pub fn new(conn: Connection, config: Config) -> App {
        let limits = Limiters {
            login_attempts: RateLimiter::new(security::env_int("LOGIN_ATTEMPTS", 30), 300.0),
            login_failures: RateLimiter::new(security::env_int("LOGIN_FAILURES", 8), 300.0),
            register_attempts: RateLimiter::new(security::env_int("REGISTER_ATTEMPTS", 10), 3600.0),
        };
        App { conn: Mutex::new(conn), limits: Mutex::new(limits), config, dummy_hash: security::hash_password(&security::new_token()) }
    }
}

/// Lock a mutex even if a handler panicked while holding it: the data (a connection, counters) is
/// still usable, and one panic must not turn into a failure of every later request.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct Req {
    pub method: String,
    pub path: String,
    /// The query string as sent (without the `?`), kept for the redirect.
    pub raw_query: String,
    pub query: Vec<(String, String)>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub peer: Option<String>,
}

impl Req {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|s| s.as_str())
    }
    fn query_last(&self, name: &str) -> Option<&str> {
        self.query.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Route {
    Health,
    Register,
    Login,
    Me,
    Logout,
    Shots,
    Shot,
    Demo,
    Chart,
    Chat,
    ChatStatus,
    ChatHistory,
}

/// A path written so it is safe in a `Location` header: letters, digits and `-._~/` as they are, every other
/// byte as `%XX` (the request path arrives already decoded).
fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The route a path belongs to, the methods it answers, and the `{shot_id}` text if it has one.
fn find(path: &str) -> Option<(Route, &'static [&'static str], Option<String>)> {
    let fixed: [(&str, Route, &[&str]); 11] = [
        ("/health", Route::Health, &["GET"]),
        ("/auth/register", Route::Register, &["POST"]),
        ("/auth/login", Route::Login, &["POST"]),
        ("/auth/me", Route::Me, &["GET"]),
        ("/auth/logout", Route::Logout, &["POST"]),
        ("/shots", Route::Shots, &["GET", "POST"]),
        ("/demo/shots", Route::Demo, &["GET"]),
        ("/chart.svg", Route::Chart, &["GET"]),
        ("/chat", Route::Chat, &["POST"]),
        ("/chat/status", Route::ChatStatus, &["GET"]),
        ("/chat/history", Route::ChatHistory, &["GET", "DELETE"]),
    ];
    for (p, route, methods) in fixed {
        if path == p {
            return Some((route, methods, None));
        }
    }
    if let Some(id) = path.strip_prefix("/shots/") {
        if !id.is_empty() && !id.contains('/') {
            return Some((Route::Shot, &["GET", "PATCH", "DELETE"], Some(id.to_string())));
        }
    }
    None
}

fn finish(mut r: Resp, req: &Req, app: &App) -> Resp {
    r.headers.push(("X-Content-Type-Options".into(), "nosniff".into()));
    if req.path.starts_with("/auth") {
        r.headers.push(("Cache-Control".into(), "no-store".into()));
    }
    if let Some(origin) = req.header("origin") {
        if app.config.origins.iter().any(|o| o == origin) {
            r.headers.push(("Access-Control-Allow-Origin".into(), origin.to_string()));
            r.headers.push(("Access-Control-Expose-Headers".into(), "Retry-After".into()));
            r.headers.push(("Vary".into(), "Origin".into()));
        }
    }
    r
}

pub fn handle(app: &App, req: &Req) -> Resp {
    let r = route(app, req).unwrap_or_else(|r| r);
    finish(r, req, app)
}

fn route(app: &App, req: &Req) -> R<Resp> {
    // a CORS preflight is answered before any routing
    if req.method == "OPTIONS" {
        if let (Some(origin), Some(_)) = (req.header("origin"), req.header("access-control-request-method")) {
            if app.config.origins.iter().any(|o| o == origin) {
                let mut r = Resp { status: 200, headers: vec![], content_type: Some("text/plain; charset=utf-8"), body: b"OK".to_vec() };
                r.headers.push(("Access-Control-Allow-Methods".into(), "GET, POST, PATCH, DELETE".into()));
                r.headers.push(("Access-Control-Allow-Headers".into(), "Content-Type, Authorization".into()));
                r.headers.push(("Access-Control-Max-Age".into(), "600".into()));
                return Ok(r);
            }
            return Ok(Resp { status: 400, headers: vec![], content_type: Some("text/plain; charset=utf-8"), body: b"Disallowed CORS origin".to_vec() });
        }
    }
    let Some((which, methods, id)) = find(&req.path) else {
        // Starlette's redirect_slashes: the same path with the slash added or removed, if that is a route
        if req.path != "/" {
            let toggled = match req.path.strip_suffix('/') {
                Some(p) => p.to_string(),
                None => format!("{}/", req.path),
            };
            if find(&toggled).is_some() {
                let host = req.header("host").unwrap_or("localhost");
                let query = if req.raw_query.is_empty() { String::new() } else { format!("?{}", req.raw_query) };
                return Ok(Resp::empty(307).with_header("Location", format!("http://{host}{}{query}", encode_path(&toggled))));
            }
        }
        return Err(detail(404, "Not Found"));
    };
    if !methods.contains(&req.method.as_str()) {
        return Err(detail(405, "Method Not Allowed").with_header("Allow", methods.join(", ")));
    }
    match (which, req.method.as_str()) {
        (Route::Health, _) => Ok(Resp::json(200, &obj([("status", s("ok"))]))),
        (Route::Register, _) => register(app, req),
        (Route::Login, _) => login(app, req),
        (Route::Me, _) => me(app, req),
        (Route::Logout, _) => logout(app, req),
        (Route::Shots, "GET") => list_shots(app, req),
        (Route::Shots, _) => create_shot(app, req),
        (Route::Shot, "GET") => get_shot(app, req, id.as_deref().unwrap_or("")),
        (Route::Shot, "PATCH") => update_shot(app, req, id.as_deref().unwrap_or("")),
        (Route::Shot, _) => delete_shot(app, req, id.as_deref().unwrap_or("")),
        (Route::Demo, _) => demo_shots(app, req),
        (Route::Chart, _) => chart_svg(app, req),
        (Route::Chat | Route::ChatStatus | Route::ChatHistory, _) => {
            authenticate(app, req)?;
            Err(detail(503, "The AI helper is not part of the Rust port yet"))
        }
    }
}

// --- the body: what FastAPI does before any model sees it ---------------------------------------

enum Body {
    Missing,
    Json(Value),
    Raw(Vec<u8>),
}

fn read_body(req: &Req) -> R<Body> {
    if req.body.is_empty() {
        return Ok(Body::Missing);
    }
    let json_type = match req.header("content-type") {
        None => true,
        Some(ct) => {
            let essence = ct.split(';').next().unwrap_or("").trim().to_lowercase();
            match essence.split_once('/') {
                Some(("application", sub)) => sub == "json" || sub.ends_with("+json"),
                _ => false,
            }
        }
    };
    if !json_type {
        return Ok(Body::Raw(req.body.clone()));
    }
    let generic = || detail(400, "There was an error parsing the body");
    let cps = pyjson::decode_utf8(&req.body).map_err(|_| generic())?;
    match pyjson::parse(&cps) {
        Ok(v) => Ok(Body::Json(v)),
        Err(e) if e.msg == pyjson::RECURSION || e.msg == pyjson::INT_LIMIT => Err(generic()),
        Err(e) => Err(unprocessable(&[VErr::new("json_invalid", vec![s("body"), J::Int(e.pos as i64)], obj([])).with_msg("JSON decode error")])),
    }
}

/// The body as an object, or the errors a model would give for anything else.
fn object_of(body: &Body) -> Result<(&Obj, Value), Vec<VErr>> {
    match body {
        // no body, or a JSON `null`: FastAPI treats both as a missing body
        Body::Missing | Body::Json(Value::Null) => Err(vec![VErr::new("missing", loc(&["body"]), J::Null)]),
        Body::Raw(bytes) => Err(vec![VErr::new("model_attributes_type", loc(&["body"]), s(String::from_utf8_lossy(bytes)))]),
        Body::Json(Value::Object(o)) => Ok((o, Value::Object(o.clone()))),
        Body::Json(other) => Err(vec![VErr::new("model_attributes_type", loc(&["body"]), echo(other))]),
    }
}

// --- who is calling ------------------------------------------------------------------------------

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn authenticate(app: &App, req: &Req) -> R<(User, i64)> {
    let header = req.header("authorization").ok_or_else(unauthorized)?;
    let (scheme, token) = match header.split_once(' ') {
        Some((a, b)) => (a, b),
        None => (header, ""),
    };
    if scheme.to_lowercase() != "bearer" || token.is_empty() {
        return Err(unauthorized());
    }
    let conn = locked(&app.conn);
    let (token_id, user_id) = db::find_login(&conn, &security::token_hash(token), &now_iso()).map_err(internal)?.ok_or_else(unauthorized)?;
    let user = db::user_by_id(&conn, user_id).map_err(internal)?.ok_or_else(unauthorized)?;
    Ok((user, token_id))
}

fn internal(e: rusqlite::Error) -> Resp {
    eprintln!("database error: {e}");
    Resp { status: 500, headers: vec![], content_type: Some("text/plain; charset=utf-8"), body: b"Internal Server Error".to_vec() }
}

fn client_ip(app: &App, req: &Req) -> String {
    let header = app.config.client_ip_header.trim().to_lowercase();
    if !header.is_empty() {
        if let Some(found) = req.header(&header).and_then(security::normalise_ip) {
            return found;
        }
    }
    let peer = req.peer.clone().unwrap_or_else(|| "unknown".into());
    security::normalise_ip(&peer).unwrap_or(peer)
}

fn user_public(u: &User) -> J {
    obj([("id", J::Int(u.id)), ("email", s(&u.email)), ("username", s(&u.username))])
}

fn token_response(app: &App, user: &User) -> R<Resp> {
    let raw = security::new_token();
    let now = Utc::now();
    let created = now.to_rfc3339_opts(SecondsFormat::Micros, true);
    let expires_dt = now + Duration::days(db::TOKEN_LIFETIME_DAYS);
    let expires = expires_dt.to_rfc3339_opts(SecondsFormat::Micros, true);
    {
        let conn = locked(&app.conn);
        db::insert_token(&conn, user.id, &security::token_hash(&raw), &created, &expires).map_err(internal)?;
    }
    let shown = expires_dt.to_rfc3339_opts(if expires_dt.timestamp_subsec_micros() == 0 { SecondsFormat::Secs } else { SecondsFormat::Micros }, true);
    Ok(Resp::json(201, &obj([("token", s(raw)), ("token_type", s("bearer")), ("expires_at", s(shown)), ("user", user_public(user))])))
}

// --- /auth ---------------------------------------------------------------------------------------

fn units(t: &str) -> Vec<u32> {
    t.chars().map(|c| c as u32).collect()
}

fn register(app: &App, req: &Req) -> R<Resp> {
    let body = read_body(req)?;
    let (o, whole) = object_of(&body).map_err(|e| unprocessable(&e))?;
    let reg = models::register(o, &whole).map_err(|e| unprocessable(&e))?;
    if let Some(wait) = locked(&app.limits).register_attempts.hit(&client_ip(app, req)) {
        return Err(too_many(wait));
    }
    let key = models::text(&names::username_key(&units(&reg.username)));
    let hash = security::hash_password(&reg.password);
    let user = {
        let conn = locked(&app.conn);
        if db::user_by_email(&conn, &reg.email).map_err(internal)?.is_some() {
            return Err(conflict("email"));
        }
        if db::user_by_key(&conn, &key).map_err(internal)?.is_some() {
            return Err(conflict("username"));
        }
        match db::insert_user(&conn, &reg.email, &reg.username, &key, &hash, &now_iso()) {
            Ok(id) => User { id, email: reg.email.clone(), username: reg.username.clone(), password_hash: hash },
            Err(true) => {
                return Err(if db::user_by_email(&conn, &reg.email).map_err(internal)?.is_some() { conflict("email") } else { conflict("username") });
            }
            Err(false) => return Err(detail(500, "Internal Server Error")),
        }
    };
    token_response(app, &user)
}

const BAD_LOGIN: &str = "Wrong username, email or password";

fn login(app: &App, req: &Req) -> R<Resp> {
    let body = read_body(req)?;
    let (o, whole) = object_of(&body).map_err(|e| unprocessable(&e))?;
    let b = models::login(o, &whole).map_err(|e| unprocessable(&e))?;
    let ip = client_ip(app, req);
    let mut wait = locked(&app.limits).login_attempts.hit(&ip);
    // `login.strip().casefold()`: Python's strip, then full case folding
    let name = models::text(&names::casefold(coretext::py_strip(&units(&b.login))));
    let key = models::text(&names::username_key(&units(&name)));
    let user = {
        let conn = locked(&app.conn);
        if name.contains('@') { db::user_by_email(&conn, &name) } else { db::user_by_key(&conn, &key) }.map_err(internal)?
    };
    let who = match &user {
        Some(u) => format!("account:{}", u.id),
        None => format!("unknown:{key}"),
    };
    let failures_key = format!("{ip}|{who}");
    if wait.is_none() {
        wait = locked(&app.limits).login_failures.retry_after(&failures_key);
    }
    if let Some(w) = wait {
        return Err(too_many(w));
    }
    let stored = user.as_ref().map(|u| u.password_hash.as_str()).unwrap_or(&app.dummy_hash);
    if !security::verify_password(&b.password, stored) || user.is_none() {
        locked(&app.limits).login_failures.hit(&failures_key);
        return Err(detail(401, BAD_LOGIN));
    }
    locked(&app.limits).login_failures.clear(&failures_key);
    let mut r = token_response(app, user.as_ref().unwrap())?;
    r.status = 200;
    Ok(r)
}

fn me(app: &App, req: &Req) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    Ok(Resp::json(200, &user_public(&user)))
}

fn logout(app: &App, req: &Req) -> R<Resp> {
    let (_, token_id) = authenticate(app, req)?;
    db::delete_token(&locked(&app.conn), token_id).map_err(internal)?;
    Ok(Resp::no_content())
}

// --- /shots --------------------------------------------------------------------------------------

const MAX_ID: i128 = (1 << 31) - 1;

fn shot_json(sh: &ShotRow) -> J {
    obj([
        ("x", J::Float(sh.x)),
        ("y", J::Float(sh.y)),
        ("made", J::Bool(sh.made)),
        ("game_date", s(&sh.game_date)),
        ("note", s(&sh.note)),
        ("player", s(&sh.player)),
        ("id", J::Int(sh.id)),
        ("zone", s(court::zone_of(sh.x, sh.y).as_str())),
        ("shot_type", s(court::shot_type_of(sh.x, sh.y).as_str())),
    ])
}

/// A path or query integer with limits, as an error entry on failure.
fn int_param(place: &str, name: &str, text: &str, lo: i128, hi: i128) -> Result<i64, VErr> {
    validate::int_from_str(text)
        .and_then(|n| validate::int_bounded(n, lo, hi))
        .map(|n| n as i64)
        .map_err(|t| VErr::new(t, loc(&[place, name]), s(text)))
}

fn owned_shot(app: &App, user: &User, id: i64) -> R<ShotRow> {
    owned_shot_in(&locked(&app.conn), user, id)
}

fn owned_shot_in(conn: &Connection, user: &User, id: i64) -> R<ShotRow> {
    match db::shot_by_id(conn, id).map_err(internal)? {
        Some(sh) if sh.owner_id == Some(user.id) => Ok(sh),
        _ => Err(not_found("Shot not found")),
    }
}

fn list_shots(app: &App, req: &Req) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    let mut errors = Vec::new();
    let offset = req.query_last("offset").map_or(Ok(0), |t| int_param("query", "offset", t, 0, MAX_ID));
    let limit = req.query_last("limit").map_or(Ok(50), |t| int_param("query", "limit", t, 1, 100));
    if let Err(e) = &offset {
        errors.push(e.clone());
    }
    if let Err(e) = &limit {
        errors.push(e.clone());
    }
    if !errors.is_empty() {
        return Err(unprocessable(&errors));
    }
    let rows = db::shots_of(&locked(&app.conn), user.id, offset.unwrap(), limit.unwrap()).map_err(internal)?;
    Ok(Resp::json(200, &J::Arr(rows.iter().map(shot_json).collect())))
}

fn create_shot(app: &App, req: &Req) -> R<Resp> {
    let body = read_body(req)?;
    let (user, _) = authenticate(app, req)?;
    let (o, whole) = object_of(&body).map_err(|e| unprocessable(&e))?;
    let c = models::shot_create(o, &whole).map_err(|e| unprocessable(&e))?;
    let mut row = ShotRow { id: 0, x: c.x, y: c.y, made: c.made, game_date: c.game_date.iso(), note: c.note, player: user.username.clone(), owner_id: Some(user.id) };
    row.id = db::insert_shot(&locked(&app.conn), &row).map_err(internal)?;
    Ok(Resp::json(201, &shot_json(&row)))
}

fn shot_id(id_text: &str) -> Result<i64, VErr> {
    int_param("path", "shot_id", id_text, 1, MAX_ID)
}

fn get_shot(app: &App, req: &Req, id_text: &str) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    let id = shot_id(id_text).map_err(|e| unprocessable(&[e]))?;
    Ok(Resp::json(200, &shot_json(&owned_shot(app, &user, id)?)))
}

fn update_shot(app: &App, req: &Req, id_text: &str) -> R<Resp> {
    let body = read_body(req)?;
    let (user, _) = authenticate(app, req)?;
    let id = shot_id(id_text);
    let mut errors = Vec::new();
    if let Err(e) = &id {
        errors.push(e.clone());
    }
    let upd = match object_of(&body) {
        Err(e) => {
            errors.extend(e);
            None
        }
        Ok((o, _)) => match models::shot_update(o) {
            Ok(u) => Some(u),
            Err(e) => {
                errors.extend(e);
                None
            }
        },
    };
    if !errors.is_empty() {
        return Err(unprocessable(&errors));
    }
    let (id, upd) = (id.unwrap(), upd.unwrap());
    // read, change and write under ONE lock, so two PATCHes (or a PATCH and a DELETE) cannot interleave
    let conn = locked(&app.conn);
    let mut shot = owned_shot_in(&conn, &user, id)?;
    #[cfg(test)]
    tests::pause_between_read_and_write();
    if let Some(x) = upd.x {
        shot.x = x;
    }
    if let Some(y) = upd.y {
        shot.y = y;
    }
    if let Some(m) = upd.made {
        shot.made = m;
    }
    if let Some(d) = upd.game_date {
        shot.game_date = d.iso();
    }
    if let Some(n) = upd.note {
        shot.note = n;
    }
    db::update_shot(&conn, &shot).map_err(internal)?;
    Ok(Resp::json(200, &shot_json(&shot)))
}

fn delete_shot(app: &App, req: &Req, id_text: &str) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    let id = shot_id(id_text).map_err(|e| unprocessable(&[e]))?;
    let conn = locked(&app.conn);
    owned_shot_in(&conn, &user, id)?;
    db::delete_shot(&conn, id).map_err(internal)?;
    Ok(Resp::no_content())
}

// --- demo and chart ---------------------------------------------------------------------------------

fn demo_shots(app: &App, req: &Req) -> R<Resp> {
    authenticate(app, req)?;
    let t = models::today();
    let rows = demo::demo_shots(t);
    Ok(Resp::json(200, &J::Arr(rows.iter().map(shot_json).collect())))
}

fn chart_svg(app: &App, req: &Req) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    let player = req.query_last("player");
    if let Some(p) = player {
        let n = p.chars().count();
        if n < 1 || n > 50 {
            let t = if n < 1 { "string_too_short" } else { "string_too_long" };
            return Err(unprocessable(&[VErr::new(t, loc(&["query", "player"]), s(p))]));
        }
    }
    let mut shots = db::all_shots_of(&locked(&app.conn), user.id).map_err(internal)?;
    if let Some(p) = player {
        let wanted = names::casefold(coretext::py_strip(&units(p)));
        shots.retain(|sh| names::casefold(&units(&sh.player)) == wanted);
    }
    let svg = chart::render_chart(&shots);
    Ok(Resp { status: 200, headers: vec![], content_type: Some("image/svg+xml"), body: svg.into_bytes() })
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Set by the race test: PATCH then waits between reading and writing, so a missing lock shows up every time.
    static SLOW_PATCH: AtomicBool = AtomicBool::new(false);

    pub fn pause_between_read_and_write() {
        if SLOW_PATCH.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_micros(500));
        }
    }

    fn app() -> App {
        let conn = db::open(":memory:").unwrap();
        App::new(conn, Config { origins: vec!["http://localhost:5173".into()], client_ip_header: String::new() })
    }

    fn req(method: &str, path: &str, token: Option<&str>, body: Option<&str>) -> Req {
        let mut headers = HashMap::new();
        if let Some(t) = token {
            headers.insert("authorization".to_string(), format!("Bearer {t}"));
        }
        headers.insert("host".to_string(), "localhost".to_string());
        Req { method: method.into(), path: path.into(), raw_query: String::new(), query: vec![], headers, body: body.unwrap_or("").as_bytes().to_vec(), peer: Some("127.0.0.1".into()) }
    }

    fn json(r: &Resp) -> Value {
        let cps: Vec<u32> = String::from_utf8(r.body.clone()).unwrap().chars().map(|c| c as u32).collect();
        pyjson::parse(&cps).unwrap()
    }

    fn field<'a>(v: &'a Value, name: &str) -> &'a Value {
        match v {
            Value::Object(o) => models::get(o, name).unwrap(),
            _ => panic!("not an object"),
        }
    }

    fn text_of(v: &Value) -> String {
        match v {
            Value::Str(s) => models::text(s),
            _ => panic!("not text"),
        }
    }

    fn register(a: &App, name: &str) -> String {
        let body = format!(r#"{{"email":"{name}@example.com","username":"{name}","password":"correct horse battery","password_confirm":"correct horse battery"}}"#);
        let r = handle(a, &req("POST", "/auth/register", None, Some(&body)));
        assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
        text_of(field(&json(&r), "token"))
    }

    #[test]
    fn health_and_routing() {
        let a = app();
        assert_eq!(handle(&a, &req("GET", "/health", None, None)).status, 200);
        assert_eq!(handle(&a, &req("GET", "/nope", None, None)).status, 404);
        assert_eq!(handle(&a, &req("PUT", "/shots", None, None)).status, 405);
        assert_eq!(handle(&a, &req("GET", "/shots/", None, None)).status, 307);
        assert_eq!(handle(&a, &req("GET", "/health/", None, None)).status, 307);
        let r = handle(&a, &req("GET", "/auth/me", None, None));
        assert_eq!(r.status, 401);
        assert!(r.headers.iter().any(|(k, v)| k == "WWW-Authenticate" && v == "Bearer"));
        assert!(r.headers.iter().any(|(k, v)| k == "Cache-Control" && v == "no-store"));
    }

    #[test]
    fn accounts_login_and_logout() {
        let a = app();
        let token = register(&a, "ana");
        let me = handle(&a, &req("GET", "/auth/me", Some(&token), None));
        assert_eq!(text_of(field(&json(&me), "username")), "ana");
        // same name in other capitals, and the same email: 409
        let dup = r#"{"email":"x@example.com","username":"ANA","password":"correct horse battery","password_confirm":"correct horse battery"}"#;
        assert_eq!(handle(&a, &req("POST", "/auth/register", None, Some(dup))).status, 409);
        let wrong = r#"{"login":"ana","password":"wrong wrong wrong"}"#;
        assert_eq!(handle(&a, &req("POST", "/auth/login", None, Some(wrong))).status, 401);
        let ok = r#"{"login":"ANA@example.com","password":"correct horse battery"}"#;
        assert_eq!(handle(&a, &req("POST", "/auth/login", None, Some(ok))).status, 200);
        assert_eq!(handle(&a, &req("POST", "/auth/logout", Some(&token), None)).status, 204);
        assert_eq!(handle(&a, &req("GET", "/auth/me", Some(&token), None)).status, 401);
    }

    #[test]
    fn shots_crud_and_ownership() {
        let a = app();
        let ana = register(&a, "ana");
        let bob = register(&a, "bob");
        let made = handle(&a, &req("POST", "/shots", Some(&ana), Some(r#"{"x":25,"y":6,"made":true,"game_date":"2026-11-01","note":" layup "}"#)));
        assert_eq!(made.status, 201);
        let shot = json(&made);
        assert_eq!(text_of(field(&shot, "zone")), "restricted_area");
        assert_eq!(text_of(field(&shot, "note")), "layup");
        assert!(String::from_utf8_lossy(&made.body).contains("\"x\":25.0"));
        // bob cannot see, change or delete it: it answers like a missing shot
        for method in ["GET", "PATCH", "DELETE"] {
            assert_eq!(handle(&a, &req(method, "/shots/1", Some(&bob), Some("{}"))).status, 404, "{method}");
        }
        let moved = handle(&a, &req("PATCH", "/shots/1", Some(&ana), Some(r#"{"x":2.5,"y":3,"made":null}"#)));
        assert_eq!(text_of(field(&json(&moved), "zone")), "left_corner_3");
        let bad = handle(&a, &req("POST", "/shots", Some(&ana), Some(r#"{"x":51,"y":1,"made":"maybe","zone":"paint"}"#)));
        assert_eq!(bad.status, 422);
        let types: Vec<String> = match field(&json(&bad), "detail") {
            Value::Array(list) => list.iter().map(|e| text_of(field(e, "type"))).collect(),
            _ => panic!(),
        };
        assert_eq!(types, ["less_than_equal", "bool_parsing", "extra_forbidden"]);
        assert_eq!(handle(&a, &req("DELETE", "/shots/1", Some(&ana), None)).status, 204);
        assert_eq!(handle(&a, &req("DELETE", "/shots/1", Some(&ana), None)).status, 404);
    }

    #[test]
    fn bodies_the_way_fastapi_reads_them() {
        let a = app();
        let t = register(&a, "ana");
        let post = |body: &str| handle(&a, &req("POST", "/shots", Some(&t), Some(body)));
        let first_type = |r: &Resp| match field(&json(r), "detail") {
            Value::Array(l) => text_of(field(&l[0], "type")),
            _ => panic!(),
        };
        assert_eq!(first_type(&post("null")), "missing");
        assert_eq!(first_type(&post("[]")), "model_attributes_type");
        assert_eq!(first_type(&post("{not json")), "json_invalid");
        assert_eq!(first_type(&post("")), "missing");
        // NaN is accepted by Python's JSON reader and then fails the range check
        assert_eq!(first_type(&post(r#"{"x":NaN,"y":1,"made":true}"#)), "less_than_equal");
        // a bad JSON body is reported even without a login
        assert_eq!(handle(&a, &req("POST", "/shots", None, Some("{oops"))).status, 422);
    }

    #[test]
    fn two_patches_at_once_do_not_undo_each_other() {
        use std::sync::atomic::AtomicUsize;
        SLOW_PATCH.store(true, Ordering::SeqCst);
        let a = app();
        let t = register(&a, "ana");
        handle(&a, &req("POST", "/shots", Some(&t), Some(r#"{"x":1,"y":1,"made":true}"#)));
        let finished = AtomicUsize::new(0);
        // Thread X only ever raises x, thread Y only ever raises y (values stay inside the court: x up to 50,
        // y up to 47). A third thread only reads. If a PATCH read the shot, then wrote back a stale copy after
        // the other thread's write, the reader would see a field go DOWN.
        std::thread::scope(|scope| {
            for field in ["x", "y"] {
                let (a, t, finished) = (&a, &t, &finished);
                scope.spawn(move || {
                    for i in 2..=45 {
                        let body = format!(r#"{{"{field}":{i}}}"#);
                        assert_eq!(handle(a, &req("PATCH", "/shots/1", Some(t), Some(&body))).status, 200);
                    }
                    finished.fetch_add(1, Ordering::SeqCst);
                });
            }
            let (a, t, finished) = (&a, &t, &finished);
            scope.spawn(move || {
                let (mut last_x, mut last_y) = (1.0, 1.0);
                while finished.load(Ordering::SeqCst) < 2 {
                    let shot = json(&handle(a, &req("GET", "/shots/1", Some(t), None)));
                    let (Value::Float(x), Value::Float(y)) = (field(&shot, "x"), field(&shot, "y")) else { panic!("not numbers") };
                    assert!(*x >= last_x && *y >= last_y, "a field went back: x {last_x} -> {x}, y {last_y} -> {y}: a lost update");
                    (last_x, last_y) = (*x, *y);
                }
            });
        });
        SLOW_PATCH.store(false, Ordering::SeqCst);
    }

    #[test]
    fn the_redirect_location_is_safe_to_send() {
        let a = app();
        // the path arrives decoded: a newline in it must not reach the header as it is
        let resp = handle(&a, &req("GET", "/shots/\n/", None, None));
        assert_eq!(resp.status, 307);
        assert!(resp.headers.iter().any(|(k, v)| k == "Location" && v == "http://localhost/shots/%0A"));
        let mut r = req("GET", "/health/", None, None);
        r.headers.insert("host".into(), "example.org:8031".into());
        let resp = handle(&a, &r);
        assert!(resp.headers.iter().any(|(k, v)| k == "Location" && v == "http://example.org:8031/health"));
        assert_eq!(encode_path("/a b/é\n"), "/a%20b/%C3%A9%0A");
    }

    #[test]
    fn the_slash_redirect_keeps_the_query_string() {
        let a = app();
        let mut r = req("GET", "/shots/", None, None);
        r.raw_query = "limit=5&offset=2".into();
        let resp = handle(&a, &r);
        assert_eq!(resp.status, 307);
        assert!(resp.headers.iter().any(|(k, v)| k == "Location" && v == "http://localhost/shots?limit=5&offset=2"));
    }

    #[test]
    fn a_poisoned_lock_does_not_stop_later_requests() {
        let a = app();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = a.conn.lock().unwrap();
            panic!("a handler failed while holding the connection");
        }));
        assert!(result.is_err());
        assert!(a.conn.is_poisoned());
        assert_eq!(handle(&a, &req("GET", "/health", None, None)).status, 200);
        register(&a, "ana"); // the database still works
    }

    #[test]
    fn chart_and_demo() {
        let a = app();
        let t = register(&a, "ana");
        handle(&a, &req("POST", "/shots", Some(&t), Some(r#"{"x":10,"y":10,"made":false}"#)));
        let chart = handle(&a, &req("GET", "/chart.svg", Some(&t), None));
        assert_eq!(chart.content_type, Some("image/svg+xml"));
        assert!(String::from_utf8(chart.body).unwrap().starts_with("<svg"));
        let demo = handle(&a, &req("GET", "/demo/shots", Some(&t), None));
        match json(&demo) {
            Value::Array(l) => assert_eq!(l.len(), 150),
            _ => panic!(),
        }
    }
}
