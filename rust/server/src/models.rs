//! Request bodies: the checks of `ShotCreate`, `ShotUpdate`, `RegisterBody` and `LoginBody`,
//! in the order pydantic runs them (fields in the order the model declares them, then fields
//! nobody declared), built on the field checks in `hoops_core::validate`.

use hoops_core::email::validate_email;
use hoops_core::names;
use hoops_core::pyjson::Value;
use hoops_core::validate::{self, Date};

use crate::errors::{VErr, loc};
use crate::out::{J, echo};

pub type Obj = Vec<(Vec<u32>, Value)>;

pub fn text(cps: &[u32]) -> String {
    cps.iter().map(|&c| char::from_u32(c).unwrap_or('\u{fffd}')).collect()
}

fn key_eq(k: &[u32], name: &str) -> bool {
    k.len() == name.chars().count() && k.iter().zip(name.chars()).all(|(a, b)| *a == b as u32)
}

pub fn get<'a>(o: &'a Obj, name: &str) -> Option<&'a Value> {
    o.iter().find(|(k, _)| key_eq(k, name)).map(|(_, v)| v)
}

fn body_loc(name: &str) -> Vec<J> {
    loc(&["body", name])
}

fn err(typ: &'static str, name: &str, input: &Value) -> VErr {
    VErr::new(typ, body_loc(name), echo(input))
}

/// Fields nobody declared: `extra_forbidden`, one per key, in the order they appeared.
fn extras(o: &Obj, known: &[&str], errors: &mut Vec<VErr>) {
    for (k, v) in o {
        if !known.iter().any(|n| key_eq(k, n)) {
            errors.push(err("extra_forbidden", &text(k), v));
        }
    }
}

pub fn today() -> Date {
    let d = chrono::Local::now().date_naive();
    use chrono::Datelike;
    Date { year: d.year(), month: d.month(), day: d.day() }
}

fn not_too_far_ahead(d: Date) -> Result<Date, &'static str> {
    let limit = validate::civil_from_days(validate::days_from_civil(today().year, today().month, today().day) + 1);
    if d > limit { Err("value_error") } else { Ok(d) }
}

fn x_field(v: &Value) -> Result<f64, &'static str> {
    validate::float_lax(v).and_then(|f| validate::bounded(f, 0.0, 50.0))
}
fn y_field(v: &Value) -> Result<f64, &'static str> {
    validate::float_lax(v).and_then(|f| validate::bounded(f, 0.0, 47.0))
}
fn date_field(v: &Value) -> Result<Date, &'static str> {
    validate::date_lax(v).and_then(not_too_far_ahead)
}
fn note_field(v: &Value) -> Result<String, &'static str> {
    let s = validate::str_stripped(v)?;
    validate::max_len(&s, 200)?;
    validate::printable(&s)?;
    Ok(text(&s))
}

pub struct ShotCreate {
    pub x: f64,
    pub y: f64,
    pub made: bool,
    pub game_date: Date,
    pub note: String,
}

pub fn shot_create(o: &Obj, whole: &Value) -> Result<ShotCreate, Vec<VErr>> {
    let mut errors = Vec::new();
    let missing = |name: &str| VErr::new("missing", body_loc(name), echo(whole));
    let x = match get(o, "x") {
        None => {
            errors.push(missing("x"));
            None
        }
        Some(v) => x_field(v).map_err(|t| errors.push(err(t, "x", v))).ok(),
    };
    let y = match get(o, "y") {
        None => {
            errors.push(missing("y"));
            None
        }
        Some(v) => y_field(v).map_err(|t| errors.push(err(t, "y", v))).ok(),
    };
    let made = match get(o, "made") {
        None => {
            errors.push(missing("made"));
            None
        }
        Some(v) => validate::bool_lax(v).map_err(|t| errors.push(err(t, "made", v))).ok(),
    };
    let date = match get(o, "game_date") {
        None => Some(today()),
        Some(v) => date_field(v).map_err(|t| errors.push(err(t, "game_date", v))).ok(),
    };
    let note = match get(o, "note") {
        None => Some(String::new()),
        Some(v) => note_field(v).map_err(|t| errors.push(err(t, "note", v))).ok(),
    };
    extras(o, &["x", "y", "made", "game_date", "note"], &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(ShotCreate { x: x.unwrap(), y: y.unwrap(), made: made.unwrap(), game_date: date.unwrap(), note: note.unwrap() })
}

#[derive(Default)]
pub struct ShotUpdate {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub made: Option<bool>,
    pub game_date: Option<Date>,
    pub note: Option<String>,
}

pub fn shot_update(o: &Obj) -> Result<ShotUpdate, Vec<VErr>> {
    let mut errors = Vec::new();
    let mut out = ShotUpdate::default();
    let present = |name: &str| get(o, name).filter(|v| !matches!(v, Value::Null));
    if let Some(v) = present("x") {
        match x_field(v) {
            Ok(f) => out.x = Some(f),
            Err(t) => errors.push(err(t, "x", v)),
        }
    }
    if let Some(v) = present("y") {
        match y_field(v) {
            Ok(f) => out.y = Some(f),
            Err(t) => errors.push(err(t, "y", v)),
        }
    }
    if let Some(v) = present("made") {
        match validate::bool_lax(v) {
            Ok(b) => out.made = Some(b),
            Err(t) => errors.push(err(t, "made", v)),
        }
    }
    if let Some(v) = present("game_date") {
        match date_field(v) {
            Ok(d) => out.game_date = Some(d),
            Err(t) => errors.push(err(t, "game_date", v)),
        }
    }
    if let Some(v) = present("note") {
        match note_field(v) {
            Ok(n) => out.note = Some(n),
            Err(t) => errors.push(err(t, "note", v)),
        }
    }
    extras(o, &["x", "y", "made", "game_date", "note"], &mut errors);
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

pub struct Register {
    pub email: String,
    pub username: String,
    pub password: String,
}

const COMMON_MSG: &str = "that password is too common, pick another one";

fn password_field(v: &Value) -> Result<String, (&'static str, Option<&'static str>)> {
    let s = match v {
        Value::Str(s) => s,
        _ => return Err(("string_type", None)),
    };
    if s.iter().any(|&c| (0xD800..=0xDFFF).contains(&c)) {
        return Err(("string_unicode", None));
    }
    validate::min_len(s, 10).map_err(|t| (t, None))?;
    validate::max_len(s, 128).map_err(|t| (t, None))?;
    validate::printable(s).map_err(|t| (t, None))?;
    if names::is_common_password(s) {
        return Err(("value_error", Some(COMMON_MSG)));
    }
    Ok(text(s))
}

pub fn register(o: &Obj, whole: &Value) -> Result<Register, Vec<VErr>> {
    let mut errors = Vec::new();
    let missing = |name: &str, errors: &mut Vec<VErr>| errors.push(VErr::new("missing", body_loc(name), echo(whole)));
    let mut email = None;
    match get(o, "email") {
        None => missing("email", &mut errors),
        Some(v) => match validate::str_raw(v) {
            Err(t) => errors.push(err(t, "email", v)),
            Ok(s) => match validate_email(&text(&s)) {
                Some(e) => email = Some(e),
                None => errors.push(err("value_error", "email", v).with_msg("Value error, value is not a valid email address")),
            },
        },
    }
    let mut username: Option<Vec<u32>> = None;
    match get(o, "username") {
        None => missing("username", &mut errors),
        Some(v) => match validate::str_stripped(v) {
            Err(t) => errors.push(err(t, "username", v)),
            Ok(s) if !names::valid_username_stripped(&s) => {
                errors.push(err("value_error", "username", v).with_msg("Value error, username must be 3 to 30 characters: letters, digits, _ . or -"))
            }
            Ok(s) => username = Some(s),
        },
    }
    let mut password = None;
    match get(o, "password") {
        None => missing("password", &mut errors),
        Some(v) => match password_field(v) {
            Ok(p) => password = Some(p),
            Err((t, msg)) => {
                let e = err(t, "password", v);
                errors.push(match msg {
                    Some(m) => e.with_msg(format!("Value error, {m}")),
                    None => e,
                })
            }
        },
    }
    let mut confirm = None;
    match get(o, "password_confirm") {
        None => missing("password_confirm", &mut errors),
        Some(v) => match validate::str_raw(v).and_then(|s| validate::max_len(&s, 128).map(|_| s)) {
            Ok(s) => confirm = Some(text(&s)),
            Err(t) => errors.push(err(t, "password_confirm", v)),
        },
    }
    extras(o, &["email", "username", "password", "password_confirm"], &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    let (email, username, password, confirm) = (email.unwrap(), username.unwrap(), password.unwrap(), confirm.unwrap());
    let model_error = |msg: &str| vec![VErr::new("value_error", loc(&["body"]), echo(whole)).with_msg(format!("Value error, {msg}"))];
    if password != confirm {
        return Err(model_error("the two passwords do not match"));
    }
    let folded = |t: &str| text(&names::casefold(&t.chars().map(|c| c as u32).collect::<Vec<_>>()));
    let local = email.split('@').next().unwrap_or("");
    let forbidden = [folded(&text(&username)), folded(local)];
    if forbidden.contains(&folded(&password)) {
        return Err(model_error("the password cannot be your username or your email"));
    }
    Ok(Register { email, username: text(&username), password })
}

pub struct Login {
    pub login: String,
    pub password: String,
}

pub fn login(o: &Obj, whole: &Value) -> Result<Login, Vec<VErr>> {
    let mut errors = Vec::new();
    let take = |name: &'static str, max: usize, errors: &mut Vec<VErr>| -> Option<String> {
        match get(o, name) {
            None => {
                errors.push(VErr::new("missing", body_loc(name), echo(whole)));
                None
            }
            Some(v) => match validate::str_raw(v).and_then(|s| {
                validate::min_len(&s, 1)?;
                validate::max_len(&s, max)?;
                Ok(s)
            }) {
                Ok(s) => Some(text(&s)),
                Err(t) => {
                    errors.push(err(t, name, v));
                    None
                }
            },
        }
    };
    let login = take("login", 254, &mut errors);
    let password = take("password", 128, &mut errors);
    extras(o, &["login", "password"], &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(Login { login: login.unwrap(), password: password.unwrap() })
}
