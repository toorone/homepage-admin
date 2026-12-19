//! The typed key/value editor: how a text cell becomes a YAML value and back.

use crate::yaml::{self, Value};
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KvType {
    Auto,
    String,
    Number,
    Boolean,
    List,
    Map,
}

pub const ALL_TYPES: [KvType; 6] = [
    KvType::Auto,
    KvType::String,
    KvType::Number,
    KvType::Boolean,
    KvType::List,
    KvType::Map,
];

impl KvType {
    pub fn as_str(&self) -> &'static str {
        match self {
            KvType::Auto => "auto",
            KvType::String => "string",
            KvType::Number => "number",
            KvType::Boolean => "boolean",
            KvType::List => "list",
            KvType::Map => "map",
        }
    }

    // Not the std trait: unknown names are a plain `None`.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Option<KvType> {
        ALL_TYPES.into_iter().find(|t| t.as_str() == s)
    }
}

/// The editor type that preserves `v`. `Null` shows as an (empty) string.
pub fn type_of(v: &Value) -> KvType {
    match v {
        Value::Null | Value::String(_) => KvType::String,
        Value::Bool(_) => KvType::Boolean,
        Value::Number(_) => KvType::Number,
        Value::Sequence(_) => KvType::List,
        Value::Mapping(_) => KvType::Map,
        Value::Tagged(t) => type_of(&t.value),
    }
}

static INT: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^-?(0|[1-9]\d*)$").unwrap());
static FLOAT: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^-?(0|[1-9]\d*)\.\d+$").unwrap());

/// Is `s` a plain integer or decimal (the only numbers the editor writes)?
pub fn is_plain_number(s: &str) -> bool {
    INT.is_match(s) || FLOAT.is_match(s)
}

fn number(raw: &str) -> Option<Value> {
    if INT.is_match(raw) {
        if let Ok(i) = raw.parse::<i64>() {
            return Some(Value::Number(i.into()));
        }
        if let Ok(u) = raw.parse::<u64>() {
            return Some(Value::Number(u.into()));
        }
        return None;
    }
    if FLOAT.is_match(raw) {
        return raw
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|f| Value::Number(f.into()));
    }
    None
}

/// Guess a type: `true`/`false`, plain integers and decimals; everything else is text.
pub fn infer(raw: &str) -> Value {
    match raw {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => number(raw).unwrap_or_else(|| Value::String(raw.to_string())),
    }
}

fn location(msg: &str) -> String {
    match msg.find(" at line ") {
        Some(i) => msg[i..].to_string(),
        None => String::new(),
    }
}

/// Parse `raw` as exactly type `t`. Messages never repeat the value.
pub fn parse_typed(t: KvType, raw: &str) -> Result<Value, String> {
    match t {
        KvType::Auto => Ok(infer(raw)),
        KvType::String => Ok(Value::String(raw.to_string())),
        KvType::Number => number(raw.trim()).ok_or_else(|| "must be a number".to_string()),
        KvType::Boolean => match raw.trim() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => Err("must be true or false".to_string()),
        },
        KvType::List | KvType::Map => {
            let v = yaml::parse(raw).map_err(|e| format!("is not valid YAML{}", location(&e.0)))?;
            match (t, &v) {
                (KvType::List, Value::Sequence(_)) | (KvType::Map, Value::Mapping(_)) => Ok(v),
                (KvType::List, _) => Err("must be a YAML list".to_string()),
                _ => Err("must be a YAML map".to_string()),
            }
        }
    }
}

/// Text for an edit cell: scalars as text, lists and maps as YAML.
pub fn display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Sequence(_) | Value::Mapping(_) | Value::Tagged(_) => {
            yaml::emit(v).trim_end().to_string()
        }
    }
}
