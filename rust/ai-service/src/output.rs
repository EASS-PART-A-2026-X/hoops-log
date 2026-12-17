//! What the model must answer with: `AgentChatResult` in `ai-service/app/schemas.py`, checked the way
//! pydantic checks the arguments of the output tool (JSON mode). The errors go back to the model, so their
//! `type`, `loc` and `msg` are copied; `input` is the value that was refused.

use hoops_core::messages;
use hoops_core::pyjson::{self, Value};
use hoops_core::validate::{self, Date};
use serde_json::{Map, Number, Value as Json, json};

pub const MAX_REPLY: usize = 1500;
pub const MAX_SHOTS: usize = 20;
pub const MAX_LINE: usize = 200;

/// `app/spots.py`, in the order of its `Spot` literal.
pub const SPOTS: [(&str, f64, f64); 11] = [
    ("at_the_rim", 25.0, 7.0),
    ("left_block", 18.0, 6.0),
    ("right_block", 32.0, 6.0),
    ("left_elbow", 17.0, 19.0),
    ("right_elbow", 33.0, 19.0),
    ("free_throw_line", 25.0, 19.0),
    ("left_corner_three", 2.5, 3.0),
    ("right_corner_three", 47.5, 3.0),
    ("left_wing_three", 7.0, 22.0),
    ("right_wing_three", 43.0, 22.0),
    ("top_of_key_three", 25.0, 31.0),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub x: f64,
    pub y: f64,
    pub made: bool,
    pub game_date: Date,
    pub note: String,
    pub quote: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub reply: String,
    pub proposals: Vec<Shot>,
}

pub fn text(cps: &[u32]) -> String {
    cps.iter().map(|&c| char::from_u32(c).unwrap_or('\u{fffd}')).collect()
}

/// A parsed value as `serde_json` holds it (what goes back to the model). NaN and infinity become null.
pub fn to_json(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        // a number stays a number however long it is (serde_json's `arbitrary_precision`)
        Value::Int(n) => n.to_string().parse().map(Json::Number).unwrap_or(Json::Null),
        Value::BigInt(d) => d.parse().map(Json::Number).unwrap_or(Json::Null),
        Value::Float(f) => Number::from_f64(*f).map(Json::Number).unwrap_or(Json::Null),
        Value::Str(s) => Json::String(text(s)),
        Value::Array(a) => Json::Array(a.iter().map(to_json).collect()),
        Value::Object(o) => Json::Object(o.iter().map(|(k, v)| (text(k), to_json(v))).collect::<Map<_, _>>()),
    }
}

fn has_surrogate(v: &Value) -> bool {
    let bad = |s: &[u32]| s.iter().any(|&c| char::from_u32(c).is_none());
    match v {
        Value::Str(s) => bad(s),
        Value::Array(a) => a.iter().any(has_surrogate),
        Value::Object(o) => o.iter().any(|(k, v)| bad(k) || has_surrogate(v)),
        _ => false,
    }
}

/// The JSON in a model's answer, or None when it is not JSON. A lone surrogate is refused, as pydantic's
/// parser refuses it (Python's `json` would accept it).
pub fn parse(raw: &str) -> Option<Value> {
    let cps: Vec<u32> = raw.chars().map(|c| c as u32).collect();
    pyjson::parse(&cps).ok().filter(|v| !has_surrogate(v))
}

pub fn json_invalid(raw: &str) -> Json {
    // the wording after "Invalid JSON: " is the parser's own and is not copied
    json!([{"type": "json_invalid", "loc": [], "msg": "Invalid JSON: the text could not be read", "input": raw}])
}

/// The errors found, and how the arguments were given: pydantic words two of them differently for JSON
/// text and for values that were already read.
struct Errors(Vec<Json>, bool);

impl Errors {
    fn add(&mut self, typ: &str, loc: &[Json], msg: String, input: &Value) {
        self.0.push(json!({"type": typ, "loc": loc, "msg": msg, "input": to_json(input)}));
    }
    fn plain(&mut self, typ: &str, loc: &[Json], input: &Value) {
        let msg = match typ {
            "date_type" | "date_parsing" | "date_from_datetime_parsing" | "date_from_datetime_inexact" => messages::date_message(input, typ),
            // pydantic names JSON's own kinds when it reads JSON
            "list_type" if !self.1 => "Input should be a valid array".into(),
            "model_type" if !self.1 => "Input should be an object".into(),
            "model_type" => "Input should be a valid dictionary or instance of AgentShot".into(),
            other => messages::message(other, &messages::NONE),
        };
        self.add(typ, loc, msg, input);
    }
    fn detail(&mut self, typ: &str, loc: &[Json], detail: &str, input: &Value) {
        self.add(typ, loc, messages::message(typ, &messages::detail(detail)), input);
    }
}

fn get<'a>(o: &'a [(Vec<u32>, Value)], key: &str) -> Option<&'a Value> {
    o.iter().find(|(k, _)| text(k) == key).map(|(_, v)| v)
}

fn line(v: &Value, loc: &[Json], min: usize, max: usize, errors: &mut Errors) -> Option<String> {
    let s = match validate::str_raw(v) {
        Ok(s) => s,
        Err(t) => {
            errors.plain(t, loc, v);
            return None;
        }
    };
    if let Err(t) = validate::min_len(&s, min).and_then(|_| validate::max_len(&s, max)) {
        errors.add(t, loc, messages::message(t, &messages::length(min, max)), v);
        return None;
    }
    if let Some(why) = messages::text_rule(&s) {
        errors.detail("value_error", loc, why, v);
        return None;
    }
    Some(text(&s))
}

/// An optional coordinate: absent and null are None.
fn coordinate(v: Option<&Value>, hi: f64, hi_text: &str, loc: &[Json], errors: &mut Errors) -> Option<f64> {
    let v = v.filter(|v| !matches!(v, Value::Null))?;
    match validate::float_lax(v).and_then(|f| validate::bounded(f, 0.0, hi)) {
        Ok(f) => Some(f),
        Err(t) => {
            errors.add(t, loc, messages::message(t, &messages::bounds("0", hi_text)), v);
            None
        }
    }
}

fn shot(v: &Value, index: usize, today: Date, errors: &mut Errors) -> Option<Shot> {
    let base = [json!("proposals"), json!(index)];
    let at = |key: &str| [json!("proposals"), json!(index), json!(key)];
    let Value::Object(o) = v else {
        errors.plain("model_type", &base, v);
        return None;
    };
    let before = errors.0.len();
    let mut spot = None;
    if let Some(s) = get(o, "spot").filter(|s| !matches!(s, Value::Null)) {
        spot = match s {
            Value::Str(t) => SPOTS.iter().find(|(name, ..)| *name == text(t)),
            _ => None,
        };
        if spot.is_none() {
            let names: Vec<String> = SPOTS.iter().map(|(n, ..)| format!("'{n}'")).collect();
            let (last, first) = names.split_last().expect("spots");
            errors.detail("literal_error", &at("spot"), &format!("{} or {last}", first.join(", ")), s);
        }
    }
    let x = coordinate(get(o, "x"), 50.0, "50", &at("x"), errors);
    let y = coordinate(get(o, "y"), 47.0, "47", &at("y"), errors);
    let mut made = None;
    match get(o, "made") {
        None => errors.plain("missing", &at("made"), v),
        Some(m) => match validate::bool_lax(m) {
            Ok(b) => made = Some(b),
            Err(t) => errors.plain(t, &at("made"), m),
        },
    }
    let mut game_date = None;
    match get(o, "game_date") {
        None => errors.plain("missing", &at("game_date"), v),
        // an integer too big for 64 bits is not a number of seconds to the parser at all
        Some(d @ Value::BigInt(_)) => errors.plain("date_type", &at("game_date"), d),
        Some(d @ Value::Int(n)) if i64::try_from(*n).is_err() => errors.plain("date_type", &at("game_date"), d),
        Some(d) => match validate::date_lax(d) {
            Err(t) => errors.plain(t, &at("game_date"), d),
            Ok(date) => match validate::not_too_far_ahead(date, today) {
                Ok(date) => game_date = Some(date),
                Err(t) => errors.detail(t, &at("game_date"), "game_date cannot be in the future", d),
            },
        },
    }
    let optional_line = |key: &str, errors: &mut Errors| match get(o, key) {
        None => Some(String::new()),
        Some(n) => line(n, &at(key), 0, MAX_LINE, errors),
    };
    let note = optional_line("note", errors);
    let quote = optional_line("quote", errors);
    if errors.0.len() > before {
        return None;
    }
    // the model validator: a named place or feet, never both and never half
    if x.is_some() != y.is_some() {
        errors.detail("value_error", &base, "give x and y together", v);
        return None;
    }
    if spot.is_some() == x.is_some() {
        errors.detail("value_error", &base, "give the place as a `spot` name or as feet (x and y), not both and not neither", v);
        return None;
    }
    let (x, y) = match spot {
        Some((_, x, y)) => (*x, *y),
        None => (x?, y?),
    };
    Some(Shot { x, y, made: made?, game_date: game_date?, note: note?, quote: quote? })
}

/// Python's `==` on the values refused: `1`, `1.0` and `True` are equal, and the order of a dict's keys does not matter.
fn python_equal(a: &Json, b: &Json) -> bool {
    let number = |v: &Json| match v {
        Json::Bool(b) => Some(if *b { "1".to_string() } else { "0".to_string() }),
        Json::Number(n) => {
            let text = n.to_string();
            match n.as_f64() {
                // a float with no fraction equals the integer
                Some(f) if text.contains(['.', 'e', 'E']) && f.fract() == 0.0 => Some(format!("{:.0}", f + 0.0)),
                _ => Some(text),
            }
        }
        _ => None,
    };
    match (a, b) {
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| python_equal(a, b)),
        (Json::Object(a), Json::Object(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| python_equal(v, w))),
        _ => match (number(a), number(b)) {
            (Some(a), Some(b)) => a == b,
            (None, None) => a == b,
            _ => false,
        },
    }
}

/// Pydantic AI does not send the same top-level value twice: among the errors at most one level deep, a later
/// one loses its `input` when it equals the first one's.
fn without_repeats(mut errors: Vec<Json>) -> Json {
    let mut first: Option<Json> = None;
    for error in &mut errors {
        if error["loc"].as_array().is_some_and(|loc| loc.len() > 1) {
            continue;
        }
        match &first {
            None => first = Some(error["input"].clone()),
            Some(seen) if python_equal(&error["input"], seen) => {
                error.as_object_mut().expect("an error is an object").shift_remove("input");
            }
            Some(_) => {}
        }
    }
    Json::Array(errors)
}

/// Check the arguments of the output tool. Extra fields are ignored. The error is pydantic's list.
pub fn answer(v: &Value, parsed: bool, today: Date) -> Result<Answer, Json> {
    let mut errors = Errors(Vec::new(), parsed);
    let Value::Object(o) = v else {
        errors.plain("model_type", &[], v);
        return Err(without_repeats(errors.0));
    };
    let mut reply = None;
    match get(o, "reply") {
        None => errors.plain("missing", &[json!("reply")], v),
        Some(r) => reply = line(r, &[json!("reply")], 1, MAX_REPLY, &mut errors),
    }
    let mut proposals = Vec::new();
    match get(o, "proposals") {
        None => {}
        Some(list @ Value::Array(items)) if items.len() > MAX_SHOTS => {
            errors.add("too_long", &[json!("proposals")], messages::list_length("too_long", MAX_SHOTS, items.len()), list);
        }
        Some(Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                proposals.extend(shot(item, i, today, &mut errors));
            }
        }
        Some(other) => errors.plain("list_type", &[json!("proposals")], other),
    }
    match reply {
        Some(reply) if errors.0.is_empty() => Ok(Answer { reply, proposals }),
        _ => Err(without_repeats(errors.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_top_level_value_is_not_repeated() {
        let error = |loc: Json, input: Json| json!({"loc": loc, "input": input});
        let out = without_repeats(vec![
            error(json!(["reply"]), json!(1)),
            error(json!(["proposals", 0]), json!(1)),
            error(json!(["proposals"]), json!(true)),
            error(json!(["other"]), json!(2)),
        ]);
        let kept: Vec<bool> = out.as_array().unwrap().iter().map(|e| e.get("input").is_some()).collect();
        assert_eq!(kept, [true, true, false, true]);
        assert!(python_equal(&json!(0), &json!(-0.0)));
        assert!(python_equal(&json!({"a": 1, "b": [2.0]}), &json!({"b": [2], "a": true})));
        assert!(!python_equal(&json!("1"), &json!(1)));
        assert!(!python_equal(&json!(null), &json!(0)));
    }
}
