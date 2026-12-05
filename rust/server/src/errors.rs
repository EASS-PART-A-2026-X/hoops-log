//! Error answers in FastAPI's shapes: `{"detail": "..."}` for refusals and the list of
//! `{type, loc, msg, input}` for validation. The wording of `msg` is close to pydantic's but is not
//! promised to be identical; `type` and `loc` are (that is what the equivalence checks compare).

use crate::out::{J, obj, s};

#[derive(Debug)]
pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub content_type: Option<&'static str>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn json(status: u16, j: &J) -> Resp {
        Resp { status, headers: vec![], content_type: Some("application/json"), body: j.text().into_bytes() }
    }
    pub fn empty(status: u16) -> Resp {
        Resp { status, headers: vec![], content_type: None, body: vec![] }
    }
    /// FastAPI's 204: no body, but the content type of a JSON answer (matches the Python backend).
    pub fn no_content() -> Resp {
        Resp { status: 204, headers: vec![], content_type: Some("application/json"), body: vec![] }
    }
    pub fn with_header(mut self, k: &str, v: impl Into<String>) -> Resp {
        self.headers.push((k.to_string(), v.into()));
        self
    }
}

pub type R<T> = Result<T, Resp>;

pub fn detail(status: u16, msg: &str) -> Resp {
    Resp::json(status, &obj([("detail", s(msg))]))
}

pub fn unauthorized() -> Resp {
    detail(401, "Not logged in, or the login has expired").with_header("WWW-Authenticate", "Bearer")
}

pub fn not_found(msg: &str) -> Resp {
    detail(404, msg)
}

pub fn too_many(wait: u64) -> Resp {
    detail(429, &format!("Too many attempts. Try again in {wait} seconds.")).with_header("Retry-After", wait.to_string())
}

pub fn conflict(field: &str) -> Resp {
    Resp::json(409, &obj([("detail", obj([("field", s(field)), ("message", s(format!("That {field} is already used")))]))]))
}

/// One validation problem.
#[derive(Debug, Clone)]
pub struct VErr {
    pub typ: &'static str,
    pub loc: Vec<J>,
    pub input: J,
    pub msg: Option<String>,
}

impl VErr {
    pub fn new(typ: &'static str, loc: Vec<J>, input: J) -> VErr {
        VErr { typ, loc, input, msg: None }
    }
    pub fn with_msg(mut self, msg: impl Into<String>) -> VErr {
        self.msg = Some(msg.into());
        self
    }
}

pub fn loc(parts: &[&str]) -> Vec<J> {
    parts.iter().map(|p| s(*p)).collect()
}

fn default_msg(typ: &str) -> &'static str {
    match typ {
        "missing" => "Field required",
        "extra_forbidden" => "Extra inputs are not permitted",
        "float_parsing" => "Input should be a valid number, unable to parse string as a number",
        "float_type" => "Input should be a valid number",
        "int_parsing" => "Input should be a valid integer, unable to parse string as an integer",
        "greater_than_equal" => "Input should be greater than or equal to the minimum",
        "less_than_equal" => "Input should be less than or equal to the maximum",
        "bool_parsing" => "Input should be a valid boolean, unable to interpret input",
        "bool_type" => "Input should be a valid boolean",
        "date_type" => "Input should be a valid date",
        "date_parsing" => "Input should be a valid date in the format YYYY-MM-DD",
        "date_from_datetime_parsing" => "Input should be a valid date or datetime, invalid character in year",
        "date_from_datetime_inexact" => "Datetimes provided to dates should have zero time - e.g. be exact dates",
        "string_type" => "Input should be a valid string",
        "string_unicode" => "Input should be a valid string, unable to parse raw data as a unicode string",
        "string_too_long" => "String is too long",
        "string_too_short" => "String is too short",
        "model_attributes_type" => "Input should be a valid dictionary or object to extract fields from",
        "json_invalid" => "JSON decode error",
        "value_error" => "Value error",
        _ => "Invalid input",
    }
}

pub fn unprocessable(errors: &[VErr]) -> Resp {
    let list: Vec<J> = errors
        .iter()
        .map(|e| {
            let msg = e.msg.clone().unwrap_or_else(|| default_msg(e.typ).to_string());
            obj([("type", s(e.typ)), ("loc", J::Arr(e.loc.clone())), ("msg", s(msg)), ("input", e.input.clone())])
        })
        .collect();
    Resp::json(422, &obj([("detail", J::Arr(list))]))
}
