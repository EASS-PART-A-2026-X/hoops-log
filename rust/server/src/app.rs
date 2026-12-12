//! The API: routing and the endpoint handlers, written from the Python backend's routers.
//! `handle` is a plain function from a request to a response, so it can be tested without a socket.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use chrono::{Duration, SecondsFormat, Utc};
use hoops_core::pyjson::{self, Value};
use hoops_core::validate;
use hoops_core::{chat, court, names, text as coretext};

use crate::db::{self, Db, ShotRow, User};
use crate::errors::*;
use crate::models::{self, Obj};
use crate::out::{J, echo, obj, s};
use crate::security::{self, RateLimiter};
use crate::{ai, chart, demo};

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
    pub conn: Mutex<Db>,
    pub ai_limiter: Mutex<ai::ChatLimiter>,
    pub ai_status: Mutex<ai::TimedValue>,
    /// Each "Start over" leaves a new number for the account; a chat saves only if the number is still the one
    /// it saw when it began (in memory: right for one server process).
    pub started_over: Mutex<HashMap<String, u64>>,
    pub generation: std::sync::atomic::AtomicU64,
    pub limits: Mutex<Limiters>,
    pub config: Config,
    pub dummy_hash: String,
}

impl App {
    pub fn new(conn: Db, config: Config) -> App {
        let limits = Limiters {
            login_attempts: RateLimiter::new(security::env_int("LOGIN_ATTEMPTS", 30), 300.0),
            login_failures: RateLimiter::new(security::env_int("LOGIN_FAILURES", 8), 300.0),
            register_attempts: RateLimiter::new(security::env_int("REGISTER_ATTEMPTS", 10), 3600.0),
        };
        App {
            conn: Mutex::new(conn),
            ai_limiter: Mutex::new(ai::ChatLimiter::new()),
            ai_status: Mutex::new(ai::TimedValue::new(ai::STATUS_TTL)),
            started_over: Mutex::new(HashMap::new()),
            generation: std::sync::atomic::AtomicU64::new(1),
            limits: Mutex::new(limits),
            config,
            dummy_hash: security::hash_password(&security::new_token()),
        }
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

/// The answer to a CORS preflight (an OPTIONS request that names the method it is about): the same rules as
/// Starlette's `CORSMiddleware` with this API's settings. A request for an origin, method or header outside the
/// allow-lists is a 400 saying which ("Disallowed CORS origin, method"), and only an allowed origin is echoed back.
fn preflight(app: &App, req: &Req) -> Resp {
    const METHODS: [&str; 4] = ["DELETE", "GET", "PATCH", "POST"];
    // what a browser may always send, plus what this API allows (Content-Type, Authorization), lower case
    const HEADERS: [&str; 5] = ["accept", "accept-language", "authorization", "content-language", "content-type"];
    let origin = req.header("origin").unwrap_or("");
    let method = req.header("access-control-request-method").unwrap_or("");
    let mut failures: Vec<&str> = Vec::new();
    let mut headers = vec![
        ("Access-Control-Allow-Methods".to_string(), "DELETE, GET, PATCH, POST".to_string()),
        ("Access-Control-Max-Age".to_string(), "600".to_string()),
        ("Access-Control-Allow-Headers".to_string(), "Accept, Accept-Language, Authorization, Content-Language, Content-Type".to_string()),
    ];
    if app.config.origins.iter().any(|o| o == origin) {
        headers.push(("Access-Control-Allow-Origin".to_string(), origin.to_string()));
        headers.push(("Vary".to_string(), "Origin".to_string()));
    } else {
        failures.push("origin");
    }
    if !METHODS.contains(&method) {
        failures.push("method");
    }
    if let Some(asked) = req.header("access-control-request-headers") {
        for h in asked.split(',') {
            if !HEADERS.contains(&h.trim().to_lowercase().as_str()) {
                failures.push("headers");
                break;
            }
        }
    }
    let (status, body) = if failures.is_empty() { (200, "OK".to_string()) } else { (400, format!("Disallowed CORS {}", failures.join(", "))) };
    Resp { status, headers, content_type: Some("text/plain; charset=utf-8"), body: body.into_bytes() }
}

fn finish(mut r: Resp, req: &Req, app: &App) -> Resp {
    r.headers.push(("X-Content-Type-Options".into(), "nosniff".into()));
    if req.path.starts_with("/auth") {
        r.headers.push(("Cache-Control".into(), "no-store".into()));
    }
    // a preflight answer already carries its own CORS headers: never add them twice
    let has_cors = r.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Access-Control-Allow-Origin"));
    if let Some(origin) = req.header("origin").filter(|_| !has_cors) {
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
    // a CORS preflight is answered before any routing, by Starlette's CORSMiddleware rules
    if req.method == "OPTIONS" && req.header("origin").is_some() && req.header("access-control-request-method").is_some() {
        return Ok(preflight(app, req));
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
        (Route::Chat, _) => chat_post(app, req),
        (Route::ChatStatus, _) => chat_status(app, req),
        (Route::ChatHistory, "GET") => chat_history(app, req),
        (Route::ChatHistory, _) => chat_start_over(app, req),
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
    let mut conn = database(app)?;
    let (token_id, user_id) = db::find_login(&mut conn, &security::token_hash(token), &now_iso()).map_err(internal)?.ok_or_else(unauthorized)?;
    let user = db::user_by_id(&mut conn, user_id).map_err(internal)?.ok_or_else(unauthorized)?;
    Ok((user, token_id))
}

/// The database, locked, with its connection checked (see `Db::ready`).
fn database(app: &App) -> R<MutexGuard<'_, Db>> {
    let mut db = locked(&app.conn);
    db.ready().map_err(internal)?;
    Ok(db)
}

fn internal(e: db::DbError) -> Resp {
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
        let mut conn = database(app)?;
        db::insert_token(&mut conn, user.id, &security::token_hash(&raw), &created, &expires).map_err(internal)?;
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
        let mut conn = database(app)?;
        if db::user_by_email(&mut conn, &reg.email).map_err(internal)?.is_some() {
            return Err(conflict("email"));
        }
        if db::user_by_key(&mut conn, &key).map_err(internal)?.is_some() {
            return Err(conflict("username"));
        }
        match db::insert_user(&mut conn, &reg.email, &reg.username, &key, &hash, &now_iso()) {
            Ok(id) => User { id, email: reg.email.clone(), username: reg.username.clone(), password_hash: hash },
            Err(true) => {
                return Err(if db::user_by_email(&mut conn, &reg.email).map_err(internal)?.is_some() { conflict("email") } else { conflict("username") });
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
        let mut conn = database(app)?;
        if name.contains('@') { db::user_by_email(&mut conn, &name) } else { db::user_by_key(&mut conn, &key) }.map_err(internal)?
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
    db::delete_token(&mut *database(app)?, token_id).map_err(internal)?;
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
        .map_err(|t| VErr::new(t, loc(&[place, name]), s(text)).with_msg(hoops_core::messages::message(t, &hoops_core::messages::bounds(&lo.to_string(), &hi.to_string()))))
}

fn owned_shot(app: &App, user: &User, id: i64) -> R<ShotRow> {
    owned_shot_in(&mut *database(app)?, user, id)
}

fn owned_shot_in(conn: &mut Db, user: &User, id: i64) -> R<ShotRow> {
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
    let rows = db::shots_of(&mut *database(app)?, user.id, offset.unwrap(), limit.unwrap()).map_err(internal)?;
    Ok(Resp::json(200, &J::Arr(rows.iter().map(shot_json).collect())))
}

fn create_shot(app: &App, req: &Req) -> R<Resp> {
    let body = read_body(req)?;
    let (user, _) = authenticate(app, req)?;
    let (o, whole) = object_of(&body).map_err(|e| unprocessable(&e))?;
    let c = models::shot_create(o, &whole).map_err(|e| unprocessable(&e))?;
    let mut row = ShotRow { id: 0, x: c.x, y: c.y, made: c.made, game_date: c.game_date.iso(), note: c.note, player: user.username.clone(), owner_id: Some(user.id) };
    row.id = db::insert_shot(&mut *database(app)?, &row).map_err(internal)?;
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
    let mut conn = database(app)?;
    let mut shot = owned_shot_in(&mut conn, &user, id)?;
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
    db::update_shot(&mut conn, &shot).map_err(internal)?;
    Ok(Resp::json(200, &shot_json(&shot)))
}

fn delete_shot(app: &App, req: &Req, id_text: &str) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    let id = shot_id(id_text).map_err(|e| unprocessable(&[e]))?;
    let mut conn = database(app)?;
    owned_shot_in(&mut conn, &user, id)?;
    db::delete_shot(&mut conn, id).map_err(internal)?;
    Ok(Resp::no_content())
}

// --- chat -------------------------------------------------------------------------------------------------

const UNAVAILABLE: &str = "Deni's AI helper is not available right now. You can still add shots by hand.";
const TIMED_OUT: &str = "Deni's AI helper took too long to answer. Try again.";
const BUSY: &str = "Deni's AI helper is busy: the free AI model has a usage limit and it is used up for now. Try again in a minute.";
const UNUSABLE: &str = "Deni's AI helper could not give a usable answer. Try again, or add the shots by hand.";

fn user_key(user: &User) -> String {
    models::text(&names::username_key(&units(&user.username)))
}

fn issues_to_verrs(issues: &[chat::Issue]) -> Vec<VErr> {
    issues
        .iter()
        .map(|i| {
            let mut path = vec![s("body")];
            path.extend(i.loc.iter().map(|l| match l {
                chat::Loc::Key(k) => s(k),
                chat::Loc::Idx(n) => J::Int(*n as i64),
            }));
            VErr::new(i.typ, path, echo(&i.input)).with_msg(i.message())
        })
        .collect()
}

fn chat_status(app: &App, req: &Req) -> R<Resp> {
    authenticate(app, req)?;
    let cached = locked(&app.ai_status).get();
    let available = match cached {
        Some(v) => v,
        None => {
            // asked without holding any lock: the AI service may take its three seconds
            let v = ai::has_a_model(&ai::ai_url());
            locked(&app.ai_status).set(v);
            v
        }
    };
    Ok(Resp::json(200, &obj([("available", J::Bool(available))])))
}

fn chat_history(app: &App, req: &Req) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    let lines = db::history(&mut *database(app)?, &user_key(&user)).map_err(internal)?;
    let list = lines.iter().map(|(role, text)| obj([("role", s(role)), ("text", s(text))])).collect();
    Ok(Resp::json(200, &obj([("lines", J::Arr(list))])))
}

fn chat_start_over(app: &App, req: &Req) -> R<Resp> {
    let (user, _) = authenticate(app, req)?;
    let key = user_key(&user);
    let marker = app.generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    locked(&app.started_over).insert(key.clone(), marker);
    db::forget(&mut *database(app)?, &key).map_err(internal)?;
    Ok(Resp::no_content())
}

fn chat_post(app: &App, req: &Req) -> R<Resp> {
    let body = read_body(req)?;
    let (user, _) = authenticate(app, req)?;
    let (o, whole) = object_of(&body).map_err(|e| unprocessable(&e))?;
    let request = chat::request(o, &whole).map_err(|issues| unprocessable(&issues_to_verrs(&issues)))?;
    // here, after the body was checked, so a request that ends in a 422 is not counted
    if !locked(&app.ai_limiter).allow() {
        return Err(detail(429, "Too many requests to the AI helper. Wait a minute and try again."));
    }
    let key = user_key(&user);
    let generation = locked(&app.started_over).get(&key).copied();
    // every failure is logged with its reason: the player only sees a general sentence
    let unusable = |why: String| {
        eprintln!("{why}");
        detail(502, UNUSABLE)
    };
    let (status, bytes) = ai::post_chat(&ai::ai_url(), &request.to_json()).map_err(|e| match e {
        ai::CallError::Unreachable(why) => {
            eprintln!("AI service unreachable: {why}");
            detail(503, UNAVAILABLE)
        }
        ai::CallError::TimedOut(why) => {
            eprintln!("AI service timed out: {why}");
            detail(504, TIMED_OUT)
        }
        ai::CallError::Failed(why) => unusable(format!("AI service call failed: {why}")),
    })?;
    match status {
        429 => return Err(detail(429, BUSY)),
        503 => return Err(detail(503, UNAVAILABLE)),
        504 => return Err(detail(504, TIMED_OUT)),
        200 => {}
        other => {
            let start: String = String::from_utf8_lossy(&bytes).chars().take(200).collect();
            return Err(unusable(format!("AI service answered {other}: {start:?}")));
        }
    }
    if bytes.len() > ai::MAX_REPLY_BYTES {
        return Err(unusable(format!("AI service sent more than {} bytes", ai::MAX_REPLY_BYTES)));
    }
    // never trust another program's answer: it must obey this server's own rules
    let value = pyjson::decode_utf8(&bytes)
        .ok()
        .and_then(|cps| pyjson::parse(&cps).ok())
        .ok_or_else(|| unusable("AI service sent an answer that is not JSON".into()))?;
    let answer = chat::reply(&value, models::today()).map_err(|issues| {
        // the kind and place of each problem, not the player's words
        let found: Vec<String> = issues.iter().map(|i| format!("{} at {:?}", i.typ, i.loc)).collect();
        unusable(format!("AI service sent an answer that breaks the rules: {}", found.join("; ")))
    })?;
    // The connection is taken BEFORE the marker is compared: a Start over marks first and deletes second, so it
    // either shows here (nothing is saved) or deletes after these lines are in.
    let mut conn = locked(&app.conn);
    // no database: the reply still goes back, and nothing is tried on a connection that may never answer
    let reachable = match conn.ready() {
        Ok(()) => true,
        Err(e) => {
            eprintln!("could not save the conversation: {e}");
            false
        }
    };
    // a Start over pressed while this was being answered: this chat is not saved
    if reachable && locked(&app.started_over).get(&key).copied() == generation {
        #[cfg(test)]
        if tests::SLOW_SAVE.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        // only a conversation that worked is kept; keeping it is a bonus (a failure here still returns the reply)
        let lines = [("user", request.messages.last().map(|m| m.text.as_str()).unwrap_or("")), ("deni", answer.reply.as_str())];
        if let Err(e) = db::remember(&mut conn, &key, &lines, &now_iso()) {
            eprintln!("could not save the conversation: {e}");
        }
    }
    Ok(Resp::raw_json(200, answer.to_json()))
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
            return Err(unprocessable(&[VErr::new(t, loc(&["query", "player"]), s(p)).with_msg(hoops_core::messages::message(t, &hoops_core::messages::length(1, 50)))]));
        }
    }
    let mut shots = db::all_shots_of(&mut *database(app)?, user.id).map_err(internal)?;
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

    /// Set by the race test: a chat then waits between the Start over check and saving.
    pub(super) static SLOW_SAVE: AtomicBool = AtomicBool::new(false);

    /// A stand-in AI service for one chat, held back: it says when the request arrived and answers when told to.
    fn held_ai() -> (u16, std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (arrived, was_asked) = std::sync::mpsc::channel();
        let (answer, may_answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0u8; 4096]).unwrap();
            arrived.send(()).unwrap();
            may_answer.recv().unwrap();
            let body = r#"{"reply":"nice","proposals":[],"model":"fake"}"#;
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(format!("{head}{body}").as_bytes()).unwrap();
        });
        (port, was_asked, answer)
    }

    fn history_after_a_chat_with_start_over(delay_before_start_over_ms: Option<u64>) -> String {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let (port, was_asked, answer) = held_ai();
        point_at(port);
        let a = app();
        let t = register(&a, "ana");
        std::thread::scope(|scope| {
            let chat = scope.spawn(|| handle(&a, &req("POST", "/chat", Some(&t), Some(r#"{"messages":[{"role":"user","text":"hi"}]}"#))));
            was_asked.recv().unwrap();
            let start_over = || assert_eq!(handle(&a, &req("DELETE", "/chat/history", Some(&t), None)).status, 204);
            match delay_before_start_over_ms {
                None => {
                    start_over();
                    answer.send(()).unwrap();
                }
                Some(ms) => {
                    answer.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    start_over();
                }
            }
            assert_eq!(chat.join().unwrap().status, 200);
        });
        String::from_utf8(handle(&a, &req("GET", "/chat/history", Some(&t), None)).body).unwrap()
    }

    #[test]
    fn a_chat_started_over_while_in_flight_is_not_saved() {
        assert_eq!(history_after_a_chat_with_start_over(None), r#"{"lines":[]}"#);
    }

    #[test]
    fn a_start_over_while_a_chat_is_being_saved_still_forgets_it() {
        SLOW_SAVE.store(true, Ordering::SeqCst);
        let history = history_after_a_chat_with_start_over(Some(100));
        SLOW_SAVE.store(false, Ordering::SeqCst);
        assert_eq!(history, r#"{"lines":[]}"#);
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
    fn preflights_follow_the_cors_rules() {
        let a = app();
        let ask = |origin: &str, method: &str, headers: Option<&str>| {
            let mut r = req("OPTIONS", "/shots", None, None);
            r.headers.insert("origin".into(), origin.into());
            r.headers.insert("access-control-request-method".into(), method.into());
            if let Some(h) = headers {
                r.headers.insert("access-control-request-headers".into(), h.into());
            }
            handle(&a, &r)
        };
        let echoed = |r: &Resp| r.headers.iter().find(|(k, _)| k == "Access-Control-Allow-Origin").map(|(_, v)| v.clone());
        let ok = ask("http://localhost:5173", "POST", Some("content-type, Authorization"));
        assert_eq!((ok.status, echoed(&ok).as_deref(), ok.body.as_slice()), (200, Some("http://localhost:5173"), b"OK".as_slice()));
        let put = ask("http://localhost:5173", "PUT", None);
        assert_eq!((put.status, put.body.as_slice()), (400, b"Disallowed CORS method".as_slice()));
        assert_eq!(echoed(&put).as_deref(), Some("http://localhost:5173"));
        let odd = ask("http://localhost:5173", "GET", Some("x-custom"));
        assert_eq!((odd.status, odd.body.as_slice()), (400, b"Disallowed CORS headers".as_slice()));
        assert_eq!(ask("http://localhost:5173", "GET", Some("cookie")).status, 400);
        let evil = ask("https://evil.example", "POST", None);
        assert_eq!((evil.status, echoed(&evil), evil.body.as_slice()), (400, None, b"Disallowed CORS origin".as_slice()));
        let both = ask("https://evil.example", "PUT", Some("x-custom"));
        assert_eq!(both.body.as_slice(), b"Disallowed CORS origin, method, headers");
        // an OPTIONS request that is not a preflight is just a wrong method
        assert_eq!(handle(&a, &req("OPTIONS", "/shots", None, None)).status, 405);
        // one Access-Control-Allow-Origin header, not two
        let once = ask("http://localhost:5173", "POST", None);
        assert_eq!(once.headers.iter().filter(|(k, _)| k == "Access-Control-Allow-Origin").count(), 1);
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

    // ---- chat, against a fake AI service on a loopback port ---------------------------------------------

    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    /// The settings of the AI service are process-wide (environment variables): chat tests run one at a time.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct FakeAi {
        port: u16,
        seen: Arc<Mutex<Vec<(String, String, String)>>>, // request line, lower-cased headers, body
    }

    /// A fake AI service: `POST /chat` gets `chat` (status, body), `GET /health` gets `health`.
    fn fake_ai(chat: (u16, &str), health: (u16, &str)) -> FakeAi {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (chat_status, chat_body) = (chat.0, chat.1.to_string());
        let (health_status, health_body) = (health.0, health.1.to_string());
        let log = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head_end, length) = loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break (buf.len(), 0);
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                        break (i + 4, len);
                    }
                };
                while buf.len() < head_end + length {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..head_end.saturating_sub(4).min(buf.len())]).to_string();
                let body = String::from_utf8_lossy(&buf[head_end.min(buf.len())..]).to_string();
                let request_line = head.lines().next().unwrap_or("").to_string();
                log.lock().unwrap().push((request_line.clone(), head.to_lowercase(), body));
                let (status, reply) = if request_line.starts_with("GET /health") { (health_status, health_body.clone()) } else { (chat_status, chat_body.clone()) };
                let text = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
                let _ = stream.write_all(text.as_bytes());
            }
        });
        FakeAi { port, seen }
    }

    fn point_at(port: u16) {
        // SAFETY: tests that touch the environment hold ENV_LOCK, so nothing reads it at the same time
        unsafe {
            std::env::set_var("AI_SERVICE_URL", format!("http://127.0.0.1:{port}"));
            std::env::remove_var("AI_SERVICE_TOKEN");
            std::env::set_var("AI_RATE_LIMIT", "1000");
        }
    }

    fn today_text() -> String {
        models::today().iso()
    }

    fn good_reply() -> String {
        format!(r#"{{"reply":"Got it: a layup.","proposals":[{{"x":25,"y":7,"made":true,"game_date":"{}","note":"layup","quote":"I hit a layup"}}],"model":"fake"}}"#, today_text())
    }

    const HI: &str = r#"{"messages":[{"role":"user","text":"I hit a layup"}]}"#;

    fn json_text(r: &Resp) -> String {
        String::from_utf8_lossy(&r.body).to_string()
    }

    #[test]
    fn a_chat_round_trip_is_saved_and_start_over_forgets_it() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let fake = fake_ai((200, &good_reply()), (200, r#"{"status":"ok","model":"fake"}"#));
        point_at(fake.port);
        let a = app();
        let t = register(&a, "ana");
        let r = handle(&a, &req("POST", "/chat", Some(&t), Some(HI)));
        assert_eq!(r.status, 200, "{}", json_text(&r));
        let reply = json(&r);
        assert_eq!(text_of(field(&reply, "model")), "fake");
        match field(&reply, "proposals") {
            Value::Array(p) => assert_eq!(text_of(field(&p[0], "zone")), "restricted_area"),
            _ => panic!(),
        }
        let history = json(&handle(&a, &req("GET", "/chat/history", Some(&t), None)));
        match field(&history, "lines") {
            Value::Array(lines) => {
                assert_eq!(lines.len(), 2);
                assert_eq!((text_of(field(&lines[0], "role")), text_of(field(&lines[1], "role"))), ("user".to_string(), "deni".to_string()));
            }
            _ => panic!(),
        }
        // what the AI service was sent: the checked request, compact, and no login token header unless one is set
        let seen = fake.seen.lock().unwrap();
        let (line, headers, body) = &seen[0];
        assert!(line.starts_with("POST /chat"));
        assert!(!headers.contains("x-service-token"));
        assert_eq!(body, r#"{"messages":[{"role":"user","text":"I hit a layup"}]}"#);
        drop(seen);
        assert_eq!(handle(&a, &req("DELETE", "/chat/history", Some(&t), None)).status, 204);
        let after = json(&handle(&a, &req("GET", "/chat/history", Some(&t), None)));
        assert!(matches!(field(&after, "lines"), Value::Array(l) if l.is_empty()));
    }

    #[test]
    fn the_service_token_is_sent_when_one_is_set() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let fake = fake_ai((200, &good_reply()), (200, "{}"));
        point_at(fake.port);
        unsafe { std::env::set_var("AI_SERVICE_TOKEN", "s3cret") };
        let a = app();
        let t = register(&a, "ana");
        assert_eq!(handle(&a, &req("POST", "/chat", Some(&t), Some(HI))).status, 200);
        unsafe { std::env::remove_var("AI_SERVICE_TOKEN") };
        assert!(fake.seen.lock().unwrap()[0].1.contains("x-service-token: s3cret"));
    }

    #[test]
    fn what_goes_wrong_with_the_ai_service_is_said_in_plain_words() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let a = app();
        let t = register(&a, "ana");
        // nothing listening
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        point_at(closed);
        let r = handle(&a, &req("POST", "/chat", Some(&t), Some(HI)));
        assert_eq!(r.status, 503);
        assert!(json_text(&r).contains("not available right now"));
        for (status, body, want) in [(429, "{}", 429), (503, "{}", 503), (504, "{}", 504), (500, "{}", 502), (401, "{}", 502), (200, "not json", 502), (200, r#"{"reply":"","proposals":[],"model":"m"}"#, 502)] {
            let fake = fake_ai((status, body), (200, "{}"));
            point_at(fake.port);
            assert_eq!(handle(&a, &req("POST", "/chat", Some(&t), Some(HI))).status, want, "AI answered {status} {body}");
        }
        // an answer that breaks the backend's rules (a shot outside the court) is not passed on
        let bad = format!(r#"{{"reply":"x","proposals":[{{"x":99,"y":3,"made":true,"game_date":"{}"}}],"model":"m"}}"#, today_text());
        let fake = fake_ai((200, &bad), (200, "{}"));
        point_at(fake.port);
        assert_eq!(handle(&a, &req("POST", "/chat", Some(&t), Some(HI))).status, 502);
        // and nothing was saved from the failures
        let history = json(&handle(&a, &req("GET", "/chat/history", Some(&t), None)));
        assert!(matches!(field(&history, "lines"), Value::Array(l) if l.is_empty()));
    }

    #[test]
    fn the_request_limit_counts_only_requests_that_passed_validation() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let fake = fake_ai((200, &good_reply()), (200, "{}"));
        point_at(fake.port);
        unsafe { std::env::set_var("AI_RATE_LIMIT", "2") };
        let a = app();
        let t = register(&a, "ana");
        for _ in 0..5 {
            assert_eq!(handle(&a, &req("POST", "/chat", Some(&t), Some(r#"{"messages":[]}"#))).status, 422);
        }
        assert_eq!(handle(&a, &req("POST", "/chat", Some(&t), Some(HI))).status, 200);
        assert_eq!(handle(&a, &req("POST", "/chat", Some(&t), Some(HI))).status, 200);
        let r = handle(&a, &req("POST", "/chat", Some(&t), Some(HI)));
        assert_eq!(r.status, 429);
        assert!(json_text(&r).contains("Too many requests to the AI helper"));
        unsafe { std::env::set_var("AI_RATE_LIMIT", "1000") };
    }

    #[test]
    fn chat_needs_a_login_but_a_broken_body_is_reported_first() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let a = app();
        assert_eq!(handle(&a, &req("POST", "/chat", None, Some(HI))).status, 401);
        assert_eq!(handle(&a, &req("GET", "/chat/status", None, None)).status, 401);
        assert_eq!(handle(&a, &req("GET", "/chat/history", None, None)).status, 401);
        assert_eq!(handle(&a, &req("DELETE", "/chat/history", None, None)).status, 401);
        assert_eq!(handle(&a, &req("POST", "/chat", None, Some("{oops"))).status, 422);
        assert_eq!(handle(&a, &req("GET", "/chat", None, None)).status, 405);
    }

    #[test]
    fn the_status_says_whether_a_model_is_set() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let a = app();
        let t = register(&a, "ana");
        let available = |a: &App, t: &str| matches!(field(&json(&handle(a, &req("GET", "/chat/status", Some(t), None))), "available"), Value::Bool(true));
        let with_model = fake_ai((200, "{}"), (200, r#"{"status":"ok","model":"m"}"#));
        point_at(with_model.port);
        assert!(available(&a, &t));
        for health in [r#"{"status":"ok"}"#, r#"{"model":""}"#, "[]", "not json"] {
            let fake = fake_ai((200, "{}"), (200, health));
            point_at(fake.port);
            let a = app(); // a fresh server has no remembered answer
            let t = register(&a, "bob");
            assert!(!available(&a, &t), "health {health}");
        }
        point_at(TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port());
        let a = app();
        let t = register(&a, "cleo");
        assert!(!available(&a, &t), "nothing listening");
    }

    #[test]
    fn only_the_newest_hundred_lines_are_kept() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let a = app();
        let t = register(&a, "ana");
        let user = authenticate(&a, &req("GET", "/auth/me", Some(&t), None)).unwrap().0;
        let key = user_key(&user);
        for i in 0..70 {
            let (u, d) = (format!("question {i}"), format!("answer {i}"));
            db::remember(&mut locked(&a.conn), &key, &[("user", u.as_str()), ("deni", d.as_str())], "now").unwrap();
        }
        let lines = db::history(&mut locked(&a.conn), &key).unwrap();
        assert_eq!(lines.len(), 100);
        assert_eq!(lines.first().unwrap().1, "question 20"); // 140 lines were saved: the first 40 are gone
        assert_eq!(lines.last().unwrap().1, "answer 69");
        // another account's lines are separate
        assert!(db::history(&mut locked(&a.conn), "someone-else").unwrap().is_empty());
    }
}
