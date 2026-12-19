//! How a posted form value changes a YAML mapping: the one implementation of
//! the field save rules, shared by the web forms (`web::form` wraps these and
//! maps errors to `AppError::Invalid`) and the info widget schemas
//! (`model::info_schema`).
//!
//! Every rule leaves a value alone when the posted text is what the form
//! showed for it, so an unedited save keeps types, quoting and order.

use crate::kv;
use crate::yaml::{Mapping, Value};

pub fn key(k: &str) -> Value {
    Value::String(k.to_string())
}

/// Is this a value a single text field cannot hold (a list, map or tagged value)?
pub fn is_structured(v: &Value) -> bool {
    matches!(v, Value::Sequence(_) | Value::Mapping(_) | Value::Tagged(_))
}

/// The posted text with browser line breaks (CRLF, a trailing CR) normalised.
fn normalise(raw: &str) -> String {
    let norm = raw.replace("\r\n", "\n");
    norm.strip_suffix('\r').unwrap_or(&norm).to_string()
}

/// Does the stored value display as the (normalised) posted text, either as
/// posted or trimmed?
fn shows_as(v: &Value, norm: &str) -> bool {
    let shown = kv::display(v);
    shown == norm || shown == norm.trim()
}

/// Text field: non-empty sets (in place), empty removes.
///
/// Left alone: a stored list, map or tagged value (the panel shows it
/// read-only), and a value that already displays as the posted text once
/// browser line breaks (CRLF, a trailing CR) are normalised, so an unedited
/// save keeps its type, line breaks and surrounding whitespace.
pub fn set_text(m: &mut Mapping, k: &str, raw: &str) {
    let norm = normalise(raw);
    if let Some(v) = m.get(k) {
        if is_structured(v) || shows_as(v, &norm) {
            return;
        }
    }
    let t = norm.trim();
    if t.is_empty() {
        m.shift_remove(k);
    } else {
        m.insert(key(k), Value::String(t.to_string()));
    }
}

/// `""` removes the key (a stored non-boolean is left alone), else sets a boolean.
pub fn set_tri(m: &mut Mapping, k: &str, raw: &str) -> Result<(), String> {
    match raw.trim() {
        "" => {
            if matches!(m.get(k), Some(Value::Bool(_))) {
                m.shift_remove(k);
            }
        }
        "true" => {
            m.insert(key(k), Value::Bool(true));
        }
        "false" => {
            m.insert(key(k), Value::Bool(false));
        }
        _ => return Err(format!("field {k}: must be true or false")),
    }
    Ok(())
}

/// Choice field: `""` removes; a value in `allowed` (or what is stored as it
/// displays, so an unknown or non-string stored value survives an unedited
/// save) sets; anything else is rejected.
pub fn set_choice(m: &mut Mapping, k: &str, raw: &str, allowed: &[&str]) -> Result<(), String> {
    choice(m, k, raw, allowed, |r| Value::String(r.to_string()))
}

/// Like [`set_choice`], but a newly picked option is stored as a number
/// (glances `version: 4`). The options must all be integers.
pub fn set_choice_num(m: &mut Mapping, k: &str, raw: &str, allowed: &[&str]) -> Result<(), String> {
    choice(m, k, raw, allowed, |r| match r.parse::<i64>() {
        Ok(n) => Value::Number(n.into()),
        Err(_) => Value::String(r.to_string()),
    })
}

fn choice(
    m: &mut Mapping,
    k: &str,
    raw: &str,
    allowed: &[&str],
    store: impl Fn(&str) -> Value,
) -> Result<(), String> {
    let r = raw.trim();
    if r.is_empty() {
        m.shift_remove(k);
    } else if m.get(k).map(kv::display).as_deref() == Some(r) {
        // Unchanged: keep the stored value as it is.
    } else if allowed.contains(&r) {
        m.insert(key(k), store(r));
    } else {
        return Err(format!("field {k}: must be one of {}", allowed.join(", ")));
    }
    Ok(())
}

/// Number field: a value that already displays as the posted text is left
/// untouched, `""` removes, an integer or a decimal sets, else rejected.
pub fn set_number(m: &mut Mapping, k: &str, raw: &str) -> Result<(), String> {
    let r = raw.trim();
    if r.is_empty() {
        m.shift_remove(k);
    } else if m.get(k).map(kv::display).as_deref() != Some(r) {
        let v = if let Ok(n) = r.parse::<i64>() {
            Value::Number(n.into())
        } else if let Some(f) = r.parse::<f64>().ok().filter(|f| f.is_finite()) {
            Value::Number(f.into())
        } else {
            return Err(format!("field {k}: must be a number"));
        };
        m.insert(key(k), v);
    }
    Ok(())
}

/// Secret field: `clear` removes, blank keeps, anything else sets.
pub fn set_secret(m: &mut Mapping, k: &str, raw: &str, clear: &str) {
    if !clear.is_empty() {
        m.shift_remove(k);
    } else if !raw.trim().is_empty() {
        m.insert(key(k), Value::String(raw.trim().to_string()));
    }
}

/// The list of texts a stored value stands for: nothing for a missing or null
/// value, one item for a scalar, the items of a list of scalars as they
/// display. `None` for a map, a tagged value or a list holding either.
pub fn list_view(v: Option<&Value>) -> Option<Vec<String>> {
    match v {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Sequence(items)) => items
            .iter()
            .map(|i| (!is_structured(i)).then(|| kv::display(i)))
            .collect(),
        Some(v) if is_structured(v) => None,
        Some(v) => Some(vec![kv::display(v)]),
    }
}

/// List of texts: a posted list equal to the list view of the stored value
/// leaves it exactly as stored (a scalar stays a scalar, a stored blank item
/// stays, and so does one that differs only by blank rows); otherwise blank
/// items are dropped, and what is left is written as
/// a sequence of strings, or removes the key when nothing is. A stored value
/// with no list view (a map, or a list holding maps or lists) is left alone.
pub fn set_list(m: &mut Mapping, k: &str, posted: &[String]) {
    match list_view(m.get(k)) {
        None => {}
        Some(shown) if shown == posted => {}
        Some(shown) => {
            let kept: Vec<&String> = posted.iter().filter(|s| !s.trim().is_empty()).collect();
            if kept.len() == shown.len() && kept.iter().zip(&shown).all(|(a, b)| *a == b) {
                return; // only blank rows were added
            }
            let seq: Vec<Value> = kept.into_iter().map(|s| Value::String(s.clone())).collect();
            if seq.is_empty() {
                m.shift_remove(k);
            } else {
                m.insert(key(k), Value::Sequence(seq));
            }
        }
    }
}

/// Text that may also be a yes/no (resources `network`): an unedited value is
/// left as stored (a string "true" stays a string); otherwise `true`/`false`
/// store booleans, other text stores a string and empty removes. A stored
/// list, map or tagged value is left alone.
pub fn set_text_or_bool(m: &mut Mapping, k: &str, raw: &str) {
    let norm = normalise(raw);
    if let Some(v) = m.get(k) {
        if is_structured(v) || shows_as(v, &norm) {
            return;
        }
    }
    match norm.trim() {
        "" => {
            m.shift_remove(k);
        }
        "true" => {
            m.insert(key(k), Value::Bool(true));
        }
        "false" => {
            m.insert(key(k), Value::Bool(false));
        }
        t => {
            m.insert(key(k), Value::String(t.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_text_stores_browser_line_breaks_as_lf() {
        let mut m = Mapping::new();
        set_text(&mut m, "t", "a\r\nb\r\n");
        assert_eq!(m.get("t").unwrap().as_str(), Some("a\nb"));
        set_text(&mut m, "t", "a\r\nb\r");
        assert_eq!(m.get("t").unwrap().as_str(), Some("a\nb"));
    }
}
