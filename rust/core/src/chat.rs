//! The chat request and reply: the checks of `ChatRequest` (what the browser sends to `POST /chat`) and
//! `ChatReply` (what the AI service answers), as `backend/app/routers/chat.py` makes them, down to the error
//! type and the path of each error (`messages.0.text`, `stats.zones.2.zone`). Compared with the real models
//! in `rust/equiv/tests/test_chat_equiv.py`.

use crate::messages::{self, Ctx};
use crate::pyjson::Value;
use crate::text::printable_text;
use crate::validate::{self, Date};

pub const MAX_TEXT: usize = 2000;
pub const MAX_TURNS: usize = 12;
pub const MAX_REPLY: usize = 1500;
pub const MAX_PROPOSALS: usize = 20;
pub const MAX_ZONES: usize = 12;
pub const MAX_MODEL_NAME: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub enum Loc {
    Key(String),
    Idx(usize),
}

#[derive(Debug, Clone)]
pub struct Issue {
    pub typ: &'static str,
    pub loc: Vec<Loc>,
    pub input: Value,
}

type Obj = Vec<(Vec<u32>, Value)>;

fn name(cps: &[u32]) -> String {
    cps.iter().map(|&c| char::from_u32(c).unwrap_or('\u{fffd}')).collect()
}

fn get<'a>(o: &'a Obj, key: &str) -> Option<&'a Value> {
    o.iter().find(|(k, _)| name(k) == key).map(|(_, v)| v)
}

fn at(path: &[Loc], key: &str) -> Vec<Loc> {
    let mut p = path.to_vec();
    p.push(Loc::Key(key.to_string()));
    p
}

fn issue(typ: &'static str, loc: Vec<Loc>, input: &Value) -> Issue {
    Issue { typ, loc, input: input.clone() }
}

/// A nested model must be a JSON object (`model_attributes_type`: FastAPI validates with from_attributes); keys nobody declared are `extra_forbidden`.
fn object<'a>(v: &'a Value, path: &[Loc], known: &[&str], issues: &mut Vec<Issue>) -> Option<&'a Obj> {
    let Value::Object(o) = v else {
        issues.push(issue("model_attributes_type", path.to_vec(), v));
        return None;
    };
    // extras are reported after the fields: collect them now, push them at the end (see `finish`)
    let _ = known;
    Some(o)
}

fn extras(o: &Obj, path: &[Loc], known: &[&str], issues: &mut Vec<Issue>) {
    for (k, v) in o {
        if !known.contains(&name(k).as_str()) {
            issues.push(issue("extra_forbidden", at(path, &name(k)), v));
        }
    }
}

fn required<'a>(o: &'a Obj, key: &str, path: &[Loc], whole: &Value, issues: &mut Vec<Issue>) -> Option<&'a Value> {
    let v = get(o, key);
    if v.is_none() {
        issues.push(issue("missing", at(path, key), whole));
    }
    v
}

/// A `Count`: an int from 0 to 1,000,000.
fn count(v: &Value) -> Result<i64, &'static str> {
    let n = validate::int_lax(v)?;
    validate::int_bounded(n, 0, 1_000_000)?;
    Ok(n as i64)
}

/// A `Percent`: a float from 0 to 100.
fn percent(v: &Value) -> Result<f64, &'static str> {
    validate::float_lax(v).and_then(|f| validate::bounded(f, 0.0, 100.0))
}

fn printable_str(s: &[u32]) -> Result<(), &'static str> {
    printable_text(s).map_err(|_| "value_error")
}

// ---- the request ----------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Turn {
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Zone {
    pub zone: String,
    pub attempts: i64,
    pub made: i64,
    pub pct: Option<f64>,
    pub nba_pct: f64,
}

#[derive(Debug, Clone)]
pub struct Stats {
    pub player: String,
    pub attempts: i64,
    pub made: i64,
    pub fg_pct: Option<f64>,
    pub three_attempts: i64,
    pub three_made: i64,
    pub three_pct: Option<f64>,
    pub zones: Vec<Zone>,
    pub nba_fg: f64,
    pub nba_three: f64,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub messages: Vec<Turn>,
    pub stats: Option<Stats>,
    pub today: Option<Date>,
}

fn turn(v: &Value, path: &[Loc], issues: &mut Vec<Issue>) -> Option<Turn> {
    let o = object(v, path, &["role", "text"], issues)?;
    let before = issues.len();
    let mut role = None;
    if let Some(r) = required(o, "role", path, v, issues) {
        match r {
            Value::Str(s) if matches!(name(s).as_str(), "user" | "deni") => role = Some(name(s)),
            _ => issues.push(issue("literal_error", at(path, "role"), r)),
        }
    }
    let mut text = None;
    if let Some(t) = required(o, "text", path, v, issues) {
        let checked = validate::str_stripped(t).and_then(|s| {
            validate::min_len(&s, 1)?;
            validate::max_len(&s, MAX_TEXT)?;
            printable_str(&s)?;
            Ok(s)
        });
        match checked {
            Ok(s) => text = Some(name(&s)),
            Err(typ) => issues.push(issue(typ, at(path, "text"), t)),
        }
    }
    extras(o, path, &["role", "text"], issues);
    if issues.len() > before {
        return None;
    }
    Some(Turn { role: role?, text: text? })
}

fn zone_stat(v: &Value, path: &[Loc], issues: &mut Vec<Issue>) -> Option<Zone> {
    const KNOWN: [&str; 5] = ["zone", "attempts", "made", "pct", "nba_pct"];
    let o = object(v, path, &KNOWN, issues)?;
    let before = issues.len();
    let mut zone = None;
    if let Some(z) = required(o, "zone", path, v, issues) {
        let checked = validate::str_raw(z).and_then(|s| {
            validate::min_len(&s, 1)?;
            validate::max_len(&s, 40)?;
            if !s.iter().all(|&c| matches!(char::from_u32(c), Some('a'..='z' | '0'..='9' | '_'))) {
                return Err("string_pattern_mismatch");
            }
            Ok(s)
        });
        match checked {
            Ok(s) => zone = Some(name(&s)),
            Err(typ) => issues.push(issue(typ, at(path, "zone"), z)),
        }
    }
    let num = |key: &str, issues: &mut Vec<Issue>| -> Option<i64> {
        let v = required(o, key, path, v, issues)?;
        count(v).map_err(|t| issues.push(issue(t, at(path, key), v))).ok()
    };
    let attempts = num("attempts", issues);
    let made = num("made", issues);
    let mut pct = None;
    if let Some(p) = get(o, "pct") {
        if !matches!(p, Value::Null) {
            match percent(p) {
                Ok(f) => pct = Some(f),
                Err(t) => issues.push(issue(t, at(path, "pct"), p)),
            }
        }
    }
    let mut nba_pct = None;
    if let Some(p) = required(o, "nba_pct", path, v, issues) {
        match percent(p) {
            Ok(f) => nba_pct = Some(f),
            Err(t) => issues.push(issue(t, at(path, "nba_pct"), p)),
        }
    }
    extras(o, path, &KNOWN, issues);
    if issues.len() > before {
        return None;
    }
    let (attempts, made) = (attempts?, made?);
    if made > attempts {
        issues.push(issue("value_error", path.to_vec(), v));
        return None;
    }
    Some(Zone { zone: zone?, attempts, made, pct, nba_pct: nba_pct? })
}

fn stats(v: &Value, path: &[Loc], issues: &mut Vec<Issue>) -> Option<Stats> {
    const KNOWN: [&str; 10] = ["player", "attempts", "made", "fg_pct", "three_attempts", "three_made", "three_pct", "zones", "nba_fg", "nba_three"];
    let o = object(v, path, &KNOWN, issues)?;
    let before = issues.len();
    let mut player = String::new();
    if let Some(p) = get(o, "player") {
        let checked = validate::str_raw(p).and_then(|s| {
            validate::max_len(&s, 50)?;
            printable_str(&s)?;
            Ok(s)
        });
        match checked {
            Ok(s) => player = name(&s),
            Err(t) => issues.push(issue(t, at(path, "player"), p)),
        }
    }
    let num = |key: &str, issues: &mut Vec<Issue>| -> Option<i64> {
        let v = required(o, key, path, v, issues)?;
        count(v).map_err(|t| issues.push(issue(t, at(path, key), v))).ok()
    };
    let attempts = num("attempts", issues);
    let made = num("made", issues);
    let opt_pct = |key: &str, issues: &mut Vec<Issue>| -> Option<f64> {
        let p = get(o, key).filter(|p| !matches!(p, Value::Null))?;
        percent(p).map_err(|t| issues.push(issue(t, at(path, key), p))).ok()
    };
    let fg_pct = opt_pct("fg_pct", issues);
    let three_attempts = num("three_attempts", issues);
    let three_made = num("three_made", issues);
    let three_pct = opt_pct("three_pct", issues);
    let mut zones = Vec::new();
    if let Some(z) = get(o, "zones") {
        match z {
            Value::Array(items) if items.len() > MAX_ZONES => issues.push(issue("too_long", at(path, "zones"), z)),
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    let mut p = at(path, "zones");
                    p.push(Loc::Idx(i));
                    if let Some(zs) = zone_stat(item, &p, issues) {
                        zones.push(zs);
                    }
                }
            }
            _ => issues.push(issue("list_type", at(path, "zones"), z)),
        }
    }
    let pct_required = |key: &str, issues: &mut Vec<Issue>| -> Option<f64> {
        let p = required(o, key, path, v, issues)?;
        percent(p).map_err(|t| issues.push(issue(t, at(path, key), p))).ok()
    };
    let nba_fg = pct_required("nba_fg", issues);
    let nba_three = pct_required("nba_three", issues);
    extras(o, path, &KNOWN, issues);
    if issues.len() > before {
        return None;
    }
    let (attempts, made, three_attempts, three_made) = (attempts?, made?, three_attempts?, three_made?);
    if made > attempts || three_made > three_attempts || three_attempts > attempts {
        issues.push(issue("value_error", path.to_vec(), v));
        return None;
    }
    Some(Stats { player, attempts, made, fg_pct, three_attempts, three_made, three_pct, zones, nba_fg: nba_fg?, nba_three: nba_three? })
}

/// Check a `POST /chat` body. `whole` is the body (for the `missing` errors' echo); every error has the
/// path inside the body, the server puts `body` in front.
pub fn request(o: &Obj, whole: &Value) -> Result<Request, Vec<Issue>> {
    const KNOWN: [&str; 3] = ["messages", "stats", "today"];
    let mut issues = Vec::new();
    let path: Vec<Loc> = Vec::new();
    let mut messages = Vec::new();
    match required(o, "messages", &path, whole, &mut issues) {
        None => {}
        Some(Value::Array(items)) => {
            // the length is checked first: a list that is too long or too short is reported alone
            if items.is_empty() {
                issues.push(issue("too_short", at(&path, "messages"), get(o, "messages").unwrap()));
            } else if items.len() > MAX_TURNS {
                issues.push(issue("too_long", at(&path, "messages"), get(o, "messages").unwrap()));
            } else {
                for (i, item) in items.iter().enumerate() {
                    let p = vec![Loc::Key("messages".into()), Loc::Idx(i)];
                    if let Some(t) = turn(item, &p, &mut issues) {
                        messages.push(t);
                    }
                }
            }
        }
        Some(other) => issues.push(issue("list_type", at(&path, "messages"), other)),
    }
    let mut stats_out = None;
    if let Some(s) = get(o, "stats").filter(|s| !matches!(s, Value::Null)) {
        stats_out = stats(s, &at(&path, "stats"), &mut issues);
    }
    let mut today = None;
    if let Some(t) = get(o, "today").filter(|t| !matches!(t, Value::Null)) {
        match validate::date_lax(t) {
            Ok(d) => today = Some(d),
            Err(typ) => issues.push(issue(typ, at(&path, "today"), t)),
        }
    }
    extras(o, &path, &KNOWN, &mut issues);
    if !issues.is_empty() {
        return Err(issues);
    }
    if messages.last().is_some_and(|m| m.role != "user") {
        return Err(vec![issue("value_error", vec![], whole)]);
    }
    Ok(Request { messages, stats: stats_out, today })
}

// ---- the reply ------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Proposal {
    pub x: f64,
    pub y: f64,
    pub made: bool,
    pub game_date: Date,
    pub note: String,
    pub quote: String,
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub reply: String,
    pub proposals: Vec<Proposal>,
    pub model: String,
}

fn note_like(v: &Value) -> Result<String, &'static str> {
    // `Note`: a str of at most 200 characters, printable; the proposal models do not strip
    let s = validate::str_raw(v)?;
    validate::max_len(&s, 200)?;
    printable_str(&s)?;
    Ok(name(&s))
}

fn proposal(v: &Value, path: &[Loc], today: Date, issues: &mut Vec<Issue>) -> Option<Proposal> {
    let Value::Object(o) = v else {
        issues.push(issue("model_type", path.to_vec(), v));
        return None;
    };
    let before = issues.len();
    let num = |key: &str, hi: f64, issues: &mut Vec<Issue>| -> Option<f64> {
        let x = required(o, key, path, v, issues)?;
        validate::float_lax(x).and_then(|f| validate::bounded(f, 0.0, hi)).map_err(|t| issues.push(issue(t, at(path, key), x))).ok()
    };
    let x = num("x", 50.0, issues);
    let y = num("y", 47.0, issues);
    let mut made = None;
    if let Some(m) = required(o, "made", path, v, issues) {
        made = validate::bool_lax(m).map_err(|t| issues.push(issue(t, at(path, "made"), m))).ok();
    }
    let mut game_date = None;
    if let Some(d) = required(o, "game_date", path, v, issues) {
        let checked = validate::date_lax(d).and_then(|date| {
            let limit = validate::civil_from_days(validate::days_from_civil(today.year, today.month, today.day) + 1);
            if date > limit { Err("value_error") } else { Ok(date) }
        });
        game_date = checked.map_err(|t| issues.push(issue(t, at(path, "game_date"), d))).ok();
    }
    let text_field = |key: &str, issues: &mut Vec<Issue>| -> Option<String> {
        match get(o, key) {
            None => Some(String::new()),
            Some(n) => note_like(n).map_err(|t| issues.push(issue(t, at(path, key), n))).ok(),
        }
    };
    let note = text_field("note", issues);
    let quote = text_field("quote", issues);
    if issues.len() > before {
        return None;
    }
    Some(Proposal { x: x?, y: y?, made: made?, game_date: game_date?, note: note?, quote: quote? })
}

/// Check the AI service's answer (`today` is the server's date, for the future check on a proposal's date).
/// Anything wrong is an error: the caller answers 502.
pub fn reply(v: &Value, today: Date) -> Result<Reply, Vec<Issue>> {
    let mut issues = Vec::new();
    let Value::Object(o) = v else {
        return Err(vec![issue("model_type", vec![], v)]);
    };
    let mut reply = None;
    if let Some(r) = required(o, "reply", &[], v, &mut issues) {
        let checked = validate::str_raw(r).and_then(|s| {
            validate::min_len(&s, 1)?;
            validate::max_len(&s, MAX_REPLY)?;
            printable_str(&s)?;
            Ok(s)
        });
        reply = checked.map(|s| name(&s)).map_err(|t| issues.push(issue(t, at(&[], "reply"), r))).ok();
    }
    let mut proposals = Vec::new();
    match required(o, "proposals", &[], v, &mut issues) {
        None => {}
        Some(Value::Array(items)) if items.len() > MAX_PROPOSALS => issues.push(issue("too_long", at(&[], "proposals"), get(o, "proposals").unwrap())),
        Some(Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                let p = vec![Loc::Key("proposals".into()), Loc::Idx(i)];
                if let Some(pr) = proposal(item, &p, today, &mut issues) {
                    proposals.push(pr);
                }
            }
        }
        Some(other) => issues.push(issue("list_type", at(&[], "proposals"), other)),
    }
    let mut model = None;
    if let Some(m) = required(o, "model", &[], v, &mut issues) {
        let checked = validate::str_raw(m).and_then(|s| validate::max_len(&s, MAX_MODEL_NAME).map(|_| s));
        model = checked.map(|s| name(&s)).map_err(|t| issues.push(issue(t, at(&[], "model"), m))).ok();
    }
    if !issues.is_empty() {
        return Err(issues);
    }
    Ok(Reply { reply: reply.unwrap(), proposals, model: model.unwrap() })
}

// ---- writing JSON ---------------------------------------------------------------------------------------

use crate::pyfloat;

/// A string as `json.dumps(..., ensure_ascii=False)` writes it.
pub fn json_str(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_float(out: &mut String, f: f64) {
    out.push_str(&pyfloat::repr(f));
}

impl Request {
    /// What the backend sends on to the AI service: `model_dump(mode="json", exclude_none=True)`,
    /// compact (no spaces), fields in the order the models declare them.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"messages\":[");
        for (i, m) in self.messages.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"role\":");
            json_str(&mut out, &m.role);
            out.push_str(",\"text\":");
            json_str(&mut out, &m.text);
            out.push('}');
        }
        out.push(']');
        if let Some(s) = &self.stats {
            out.push_str(",\"stats\":{\"player\":");
            json_str(&mut out, &s.player);
            out.push_str(&format!(",\"attempts\":{},\"made\":{}", s.attempts, s.made));
            if let Some(f) = s.fg_pct {
                out.push_str(",\"fg_pct\":");
                push_float(&mut out, f);
            }
            out.push_str(&format!(",\"three_attempts\":{},\"three_made\":{}", s.three_attempts, s.three_made));
            if let Some(f) = s.three_pct {
                out.push_str(",\"three_pct\":");
                push_float(&mut out, f);
            }
            out.push_str(",\"zones\":[");
            for (i, z) in s.zones.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"zone\":");
                json_str(&mut out, &z.zone);
                out.push_str(&format!(",\"attempts\":{},\"made\":{}", z.attempts, z.made));
                if let Some(f) = z.pct {
                    out.push_str(",\"pct\":");
                    push_float(&mut out, f);
                }
                out.push_str(",\"nba_pct\":");
                push_float(&mut out, z.nba_pct);
                out.push('}');
            }
            out.push_str("],\"nba_fg\":");
            push_float(&mut out, s.nba_fg);
            out.push_str(",\"nba_three\":");
            push_float(&mut out, s.nba_three);
            out.push('}');
        }
        if let Some(d) = self.today {
            out.push_str(&format!(",\"today\":\"{}\"", d.iso()));
        }
        out.push('}');
        out
    }
}

impl Reply {
    /// What the browser gets: the reply, each proposal with its zone and shot type, and the model's name.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"reply\":");
        json_str(&mut out, &self.reply);
        out.push_str(",\"proposals\":[");
        for (i, p) in self.proposals.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"x\":");
            push_float(&mut out, p.x);
            out.push_str(",\"y\":");
            push_float(&mut out, p.y);
            out.push_str(&format!(",\"made\":{},\"game_date\":\"{}\",\"note\":", p.made, p.game_date.iso()));
            json_str(&mut out, &p.note);
            out.push_str(",\"quote\":");
            json_str(&mut out, &p.quote);
            out.push_str(&format!(",\"zone\":\"{}\",\"shot_type\":\"{}\"}}", crate::court::zone_of(p.x, p.y).as_str(), crate::court::shot_type_of(p.x, p.y).as_str()));
        }
        out.push_str("],\"model\":");
        json_str(&mut out, &self.model);
        out.push('}');
        out
    }
}

fn last_key(loc: &[Loc]) -> &str {
    match loc.last() {
        Some(Loc::Key(k)) => k,
        _ => "",
    }
}

impl Issue {
    /// The message pydantic gives for this error (what the browser shows the player).
    pub fn message(&self) -> String {
        let key = last_key(&self.loc);
        let none = messages::NONE;
        let model_of = || match self.loc.as_slice() {
            [.., Loc::Key(k), Loc::Idx(_)] if k == "messages" => "ChatTurn",
            [.., Loc::Key(k), Loc::Idx(_)] if k == "zones" => "ZoneStat",
            [.., Loc::Key(k), Loc::Idx(_)] if k == "proposals" => "ProposedShot",
            [Loc::Key(k)] if k == "stats" => "StatsSummary",
            _ => "ChatRequest",
        };
        let in_str = |v: &Value| match v {
            Value::Str(s) => s.clone(),
            _ => vec![],
        };
        match self.typ {
            "too_long" | "too_short" => {
                let bound = match (self.typ, key) {
                    ("too_short", _) => 1,
                    (_, "messages") => MAX_TURNS,
                    (_, "zones") => MAX_ZONES,
                    _ => MAX_PROPOSALS,
                };
                let actual = match &self.input {
                    Value::Array(a) => a.len(),
                    _ => 0,
                };
                messages::list_length(self.typ, bound, actual)
            }
            "string_too_long" => {
                let max = match key {
                    "text" => MAX_TEXT,
                    "zone" => 40,
                    "player" => 50,
                    "note" | "quote" => 200,
                    "reply" => MAX_REPLY,
                    _ => MAX_MODEL_NAME,
                };
                messages::message(self.typ, &messages::length(0, max))
            }
            "string_too_short" => messages::message(self.typ, &messages::length(1, 0)),
            "greater_than_equal" | "less_than_equal" => {
                let ctx = match key {
                    "attempts" | "made" | "three_attempts" | "three_made" => messages::bounds("0", "1000000"),
                    "x" => messages::bounds("0", "50"),
                    "y" => messages::bounds("0", "47"),
                    _ => messages::bounds("0", "100"),
                };
                messages::message(self.typ, &ctx)
            }
            "string_pattern_mismatch" => messages::message(self.typ, &messages::detail("^[a-z0-9_]+$")),
            "literal_error" => messages::message(self.typ, &messages::detail("'user' or 'deni'")),
            "model_type" => messages::message(self.typ, &messages::detail(model_of())),
            "model_attributes_type" => messages::message(self.typ, &messages::detail("")),
            "value_error" => {
                let reason: String = match key {
                    "text" | "player" | "reply" | "note" | "quote" => {
                        let s = if key == "text" { crate::validate::pydantic_strip(&in_str(&self.input)).to_vec() } else { in_str(&self.input) };
                        messages::text_rule(&s).unwrap_or("").to_string()
                    }
                    "game_date" => "game_date cannot be in the future".to_string(),
                    _ => match model_of() {
                        "ChatRequest" => "the last message must be the player's".to_string(),
                        // made more than attempts (a zone, or the totals), or more threes than shots
                        "ZoneStat" => "made cannot be more than attempts".to_string(),
                        _ => {
                            let n = |k: &str| match &self.input {
                                Value::Object(o) => o.iter().find(|(kk, _)| name(kk) == k).and_then(|(_, v)| validate::int_lax(v).ok()).unwrap_or(0),
                                _ => 0,
                            };
                            if n("made") > n("attempts") || n("three_made") > n("three_attempts") {
                                "made cannot be more than attempts".to_string()
                            } else {
                                "three_attempts cannot be more than attempts".to_string()
                            }
                        }
                    },
                };
                messages::message(self.typ, &messages::detail(&reason))
            }
            "date_type" | "date_parsing" | "date_from_datetime_parsing" | "date_from_datetime_inexact" => messages::date_message(&self.input, self.typ),
            other => messages::message(other, &none),
        }
    }
}

#[allow(dead_code)]
fn _ctx_is_used(_: Ctx) {}
