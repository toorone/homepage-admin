//! Shared form engine: field views, key/value rows and the apply rules
//! that turn a posted form back into YAML without disturbing what the
//! user did not edit. Used by every editor panel and screen.
//!
//! Secret values are never rendered: a secret input is always empty, and a
//! blank submission keeps what is stored. See `crate::secrets`.

use super::AppError;
use crate::kv::{self, KvType};
use crate::secrets::{is_plain_placeholder, is_secret_key};
use crate::yaml::{Mapping, Value};
use askama::Template;
use std::collections::HashSet;

pub(crate) fn render<T: Template>(t: &T) -> Result<String, AppError> {
    t.render().map_err(|e| AppError::Internal(e.to_string()))
}

pub(crate) struct Opt {
    pub(crate) v: &'static str,
    pub(crate) sel: bool,
}

/// One row of the "other fields" editor. `mode` is `plain`, `env`, `secret`
/// or `keep` (a list or map that holds secrets: shown as a stub, kept as is).
pub(crate) struct KvRow {
    pub(crate) key: String,
    pub(crate) value: String,
    pub(crate) mode: &'static str,
    pub(crate) opts: Vec<Opt>,
}

fn opts(selected: KvType) -> Vec<Opt> {
    kv::ALL_TYPES
        .iter()
        .map(|t| Opt {
            v: t.as_str(),
            sel: *t == selected,
        })
        .collect()
}

/// Does a list or map hold something that looks like a secret anywhere inside?
fn holds_secret(v: &Value) -> bool {
    match v {
        Value::Mapping(m) => m.iter().any(|(k, v)| {
            (k.as_str().is_some_and(is_secret_key) && !v.as_str().is_some_and(is_plain_placeholder))
                || holds_secret(v)
        }),
        Value::Sequence(s) => s.iter().any(holds_secret),
        Value::Tagged(t) => holds_secret(&t.value),
        _ => false,
    }
}

fn kv_row(key: &str, v: &Value) -> KvRow {
    let key_s = key.to_string();
    let nested = is_structured(v);
    if nested && holds_secret(v) {
        return KvRow {
            key: key_s,
            value: String::new(),
            mode: "keep",
            opts: Vec::new(),
        };
    }
    if let Some(s) = v.as_str() {
        if is_plain_placeholder(s) {
            return KvRow {
                key: key_s,
                value: s.to_string(),
                mode: "env",
                opts: opts(KvType::String),
            };
        }
    }
    if is_secret_key(key) {
        return KvRow {
            key: key_s,
            value: String::new(),
            mode: "secret",
            opts: opts(kv::type_of(v)),
        };
    }
    KvRow {
        key: key_s,
        value: kv::display(v),
        mode: "plain",
        opts: opts(kv::type_of(v)),
    }
}

pub(crate) fn kv_rows_of(m: &Mapping, known: &[&str]) -> Vec<KvRow> {
    m.iter()
        .filter_map(|(k, v)| {
            let k = k.as_str()?;
            if known.contains(&k) {
                None
            } else {
                Some(kv_row(k, v))
            }
        })
        .collect()
}

/// Rows for a map whose every value is a secret (Settings `providers`):
/// each one is rendered in `secret` mode, so no value is ever shown.
pub(crate) fn kv_rows_masked(m: &Mapping, known: &[&str]) -> Vec<KvRow> {
    m.iter()
        .filter_map(|(k, v)| {
            let k = k.as_str()?;
            if known.contains(&k) {
                return None;
            }
            Some(KvRow {
                key: k.to_string(),
                value: String::new(),
                mode: "secret",
                opts: opts(kv::type_of(v)),
            })
        })
        .collect()
}

#[derive(Template)]
#[template(path = "_kv_rows.html")]
struct KvRows {
    prefix: &'static str,
    rows: Vec<KvRow>,
    blank: KvRow,
}

pub(crate) fn render_kv(prefix: &'static str, rows: Vec<KvRow>) -> Result<String, AppError> {
    let blank = KvRow {
        key: String::new(),
        value: String::new(),
        mode: "plain",
        opts: opts(KvType::Auto),
    };
    render(&KvRows {
        prefix,
        rows,
        blank,
    })
}

pub(crate) struct SecretField {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) has_value: bool,
    /// The env placeholder, when the stored value is one (safe to show).
    pub(crate) env: String,
}

pub(crate) fn secret_field(
    m: Option<&Mapping>,
    key: &str,
    name: &'static str,
    label: &'static str,
) -> SecretField {
    let v = m.and_then(|m| m.get(key));
    let env = v
        .and_then(|v| v.as_str())
        .filter(|s| is_plain_placeholder(s))
        .unwrap_or("")
        .to_string();
    SecretField {
        name,
        label,
        has_value: v.is_some_and(|v| !v.is_null()),
        env,
    }
}

pub(crate) fn text(m: &Mapping, key: &str) -> String {
    m.get(key).map(kv::display).unwrap_or_default()
}

/// Is this a value a single text field cannot hold (a list, map or tagged value)?
pub(crate) fn is_structured(v: &Value) -> bool {
    matches!(v, Value::Sequence(_) | Value::Mapping(_) | Value::Tagged(_))
}

/// A known text field. `mode` is `text`, `textarea` (the value has a line
/// break) or `keep` (a list or map: shown read-only, posts nothing, and the
/// save leaves it alone; see [`set_text`]).
pub(crate) struct TextField {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) value: String,
    pub(crate) mode: &'static str,
    /// Extra attributes, written as is (static strings only).
    pub(crate) attrs: &'static str,
}

pub(crate) fn text_field(
    m: &Mapping,
    key: &str,
    name: &'static str,
    label: &'static str,
    attrs: &'static str,
) -> TextField {
    let (value, mode) = match m.get(key) {
        // Never show a nested value that holds a secret.
        Some(v) if is_structured(v) && holds_secret(v) => (String::new(), "keep"),
        Some(v) if is_structured(v) => (kv::display(v), "keep"),
        v => {
            let s = v.map(kv::display).unwrap_or_default();
            let mode = if s.contains('\n') { "textarea" } else { "text" };
            (s, mode)
        }
    };
    TextField {
        name,
        label,
        value,
        mode,
        attrs,
    }
}

pub(crate) fn tri(m: &Mapping, key: &str) -> String {
    match m.get(key) {
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

// ---- applying forms -----------------------------------------------------------

pub(crate) fn key(k: &str) -> Value {
    Value::String(k.to_string())
}

/// Text field: non-empty sets (in place), empty removes.
///
/// Left alone: a stored list, map or tagged value (the panel shows it
/// read-only), and a value that already displays as the posted text once
/// browser line breaks (CRLF, a trailing CR) are normalised, so an unedited
/// save keeps its type, line breaks and surrounding whitespace.
pub(crate) fn set_text(m: &mut Mapping, k: &str, raw: &str) {
    let norm = raw.replace("\r\n", "\n");
    let norm = norm.strip_suffix('\r').unwrap_or(&norm);
    let t = norm.trim();
    if let Some(v) = m.get(k) {
        if is_structured(v) {
            return;
        }
        let shown = kv::display(v);
        if shown == norm || shown == t {
            return;
        }
    }
    if t.is_empty() {
        m.shift_remove(k);
    } else {
        m.insert(key(k), Value::String(t.to_string()));
    }
}

/// `""` removes the key (a stored non-boolean is left alone), else sets a boolean.
pub(crate) fn set_tri(m: &mut Mapping, k: &str, raw: &str) -> Result<(), AppError> {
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
        _ => {
            return Err(AppError::Invalid(format!(
                "field {k}: must be true or false"
            )))
        }
    }
    Ok(())
}

/// Choice field: `""` removes; a value in `allowed` (or what is stored as it
/// displays, so an unknown or non-string stored value survives an unedited save) sets; anything else is
/// rejected.
pub(crate) fn set_choice(
    m: &mut Mapping,
    k: &str,
    raw: &str,
    allowed: &[&str],
) -> Result<(), AppError> {
    let r = raw.trim();
    if r.is_empty() {
        m.shift_remove(k);
    } else if m.get(k).map(kv::display).as_deref() == Some(r) {
        // Unchanged: keep the stored value as it is.
    } else if allowed.contains(&r) {
        m.insert(key(k), Value::String(r.to_string()));
    } else {
        return Err(AppError::Invalid(format!(
            "field {k}: must be one of {}",
            allowed.join(", ")
        )));
    }
    Ok(())
}

/// Number field: a value that already displays as the posted text is left
/// untouched, `""` removes, an integer or a decimal sets, else rejected.
pub(crate) fn set_number(m: &mut Mapping, k: &str, raw: &str) -> Result<(), AppError> {
    let r = raw.trim();
    if r.is_empty() {
        m.shift_remove(k);
    } else if m.get(k).map(kv::display).as_deref() != Some(r) {
        let v = if let Ok(n) = r.parse::<i64>() {
            Value::Number(n.into())
        } else if let Some(f) = r.parse::<f64>().ok().filter(|f| f.is_finite()) {
            Value::Number(f.into())
        } else {
            return Err(AppError::Invalid(format!("field {k}: must be a number")));
        };
        m.insert(key(k), v);
    }
    Ok(())
}

/// Whole-number field (column counts, percentages): a value that already
/// displays as the posted text is left untouched, `""` removes, digits only
/// set, else rejected with a message that names the field by its `label`.
pub(crate) fn set_uint(m: &mut Mapping, k: &str, label: &str, raw: &str) -> Result<(), AppError> {
    let r = raw.trim();
    if r.is_empty() {
        m.shift_remove(k);
    } else if m.get(k).map(kv::display).as_deref() != Some(r) {
        let n = Some(r)
            .filter(|r| r.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|r| r.parse::<u64>().ok())
            .ok_or_else(|| {
                AppError::Invalid(format!("{label} must be a whole number, 0 or more."))
            })?;
        m.insert(key(k), Value::Number(n.into()));
    }
    Ok(())
}

/// Secret field: `clear` removes, blank keeps, anything else sets.
pub(crate) fn set_secret(m: &mut Mapping, k: &str, raw: &str, clear: &str) {
    if !clear.is_empty() {
        m.shift_remove(k);
    } else if !raw.trim().is_empty() {
        m.insert(key(k), Value::String(raw.trim().to_string()));
    }
}

pub(crate) struct Row {
    /// The key this row was rendered with; empty for a row added in the browser.
    orig: String,
    key: String,
    ty: String,
    value: String,
}

impl Row {
    /// The stored key this row stands for.
    fn source(&self) -> &str {
        if self.orig.is_empty() {
            &self.key
        } else {
            &self.orig
        }
    }
}

pub(crate) fn rows(
    origs: &[String],
    keys: &[String],
    types: &[String],
    values: &[String],
) -> Result<Vec<Row>, AppError> {
    if keys.len() != types.len()
        || keys.len() != values.len()
        || (!origs.is_empty() && origs.len() != keys.len())
    {
        return Err(AppError::Invalid("the field rows are malformed".into()));
    }
    Ok(keys
        .iter()
        .enumerate()
        .filter(|(_, k)| !k.trim().is_empty())
        // Browsers send textarea line breaks as CRLF.
        .map(|(i, k)| Row {
            orig: origs
                .get(i)
                .map(|o| o.trim().to_string())
                .unwrap_or_default(),
            key: k.trim().to_string(),
            ty: types[i].clone(),
            value: values[i].replace("\r\n", "\n"),
        })
        .collect())
}

/// Make `m`'s keys outside `known` match the rows: existing keys keep their
/// place, new ones are appended, missing ones are removed. A masked secret
/// row left blank, or a `keep` row, carries its stored value to the row's
/// (possibly renamed) key.
pub(crate) fn apply_rows(m: &mut Mapping, known: &[&str], rows: &[Row]) -> Result<(), AppError> {
    apply_rows_with(m, known, rows, false)
}

/// Like [`apply_rows`] for a map whose every value is a secret (rendered
/// with [`kv_rows_masked`]): a blank row value keeps the stored value.
pub(crate) fn apply_rows_masked(
    m: &mut Mapping,
    known: &[&str],
    rows: &[Row],
) -> Result<(), AppError> {
    apply_rows_with(m, known, rows, true)
}

fn apply_rows_with(
    m: &mut Mapping,
    known: &[&str],
    rows: &[Row],
    masked: bool,
) -> Result<(), AppError> {
    let mut seen = HashSet::new();
    for r in rows {
        if known.contains(&r.key.as_str()) {
            return Err(AppError::Invalid(format!(
                "field {}: already has its own input",
                r.key
            )));
        }
        if !seen.insert(r.key.as_str()) {
            return Err(AppError::Invalid(format!("duplicate field {}", r.key)));
        }
    }
    // None: keep the stored value of the row's source key.
    let mut values: Vec<Option<Value>> = Vec::new();
    for r in rows {
        let existing = m.get(r.source());
        // A value that displays as it was posted, under the type it was shown
        // with, is unedited: keep the stored value (a float such as 1e20 does
        // not parse back from its own display).
        let unedited = existing.is_some_and(|e| {
            !is_structured(e) && r.ty == kv::type_of(e).as_str() && r.value == kv::display(e)
        });
        if r.ty == "keep"
            || unedited
            || (r.value.is_empty()
                && (masked || is_secret_key(&r.key) || is_secret_key(r.source())))
        {
            values.push(None);
            continue;
        }
        let t = KvType::from_str(&r.ty)
            .ok_or_else(|| AppError::Invalid(format!("field {}: unknown type", r.key)))?;
        let v =
            if t == KvType::String && r.value.is_empty() && matches!(existing, Some(Value::Null)) {
                Value::Null
            } else {
                kv::parse_typed(t, &r.value)
                    .map_err(|e| AppError::Invalid(format!("field {}: {e}", r.key)))?
            };
        values.push(Some(v));
    }
    // Which row owns each stored key; rows that name their original key win.
    let mut owner: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| !r.orig.is_empty()) {
        owner.entry(r.orig.as_str()).or_insert(i);
    }
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.orig.is_empty()) {
        owner.entry(r.key.as_str()).or_insert(i);
    }
    let mut out = Mapping::new();
    let mut done = vec![false; rows.len()];
    for (k, v) in m.iter() {
        let Some(ks) = k.as_str().filter(|s| !known.contains(s)) else {
            out.insert(k.clone(), v.clone()); // known or non-text key: not ours
            continue;
        };
        if let Some(&i) = owner.get(ks) {
            if !done[i] {
                done[i] = true;
                let nv = values[i].clone().unwrap_or_else(|| v.clone());
                out.insert(key(&rows[i].key), nv);
            }
        }
    }
    for (i, r) in rows.iter().enumerate() {
        if !done[i] {
            if let Some(v) = values[i].clone() {
                out.insert(key(&r.key), v);
            }
        }
    }
    *m = out;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(y: &str) -> Mapping {
        crate::yaml::parse(y).unwrap().as_mapping().unwrap().clone()
    }

    #[test]
    fn set_choice_rejects_unknown_but_keeps_stored() {
        let mut m = map("style: grid\n");
        set_choice(&mut m, "style", "grid", &["row", "column"]).unwrap();
        assert_eq!(m.get("style").unwrap().as_str(), Some("grid"));
        assert!(set_choice(&mut m, "style", "masonry", &["row", "column"]).is_err());
        assert_eq!(m.get("style").unwrap().as_str(), Some("grid"));
        set_choice(&mut m, "style", "row", &["row", "column"]).unwrap();
        assert_eq!(m.get("style").unwrap().as_str(), Some("row"));
        set_choice(&mut m, "style", "", &["row", "column"]).unwrap();
        assert!(m.get("style").is_none());
    }

    #[test]
    fn set_choice_keeps_a_stored_non_string() {
        let mut m = map("cardBlur: 5\n");
        set_choice(&mut m, "cardBlur", "5", &["sm", "md"]).unwrap();
        assert_eq!(m.get("cardBlur").unwrap(), &Value::Number(5.into()));
        assert!(set_choice(&mut m, "cardBlur", "6", &["sm", "md"]).is_err());
        set_choice(&mut m, "cardBlur", "sm", &["sm", "md"]).unwrap();
        assert_eq!(m.get("cardBlur").unwrap().as_str(), Some("sm"));
    }

    #[test]
    fn set_uint_whole_numbers_only() {
        let mut m = map("cols: 2.5\n");
        set_uint(&mut m, "cols", "Columns", "2.5").unwrap();
        assert_eq!(m.get("cols").unwrap(), &Value::Number(2.5.into()));
        for bad in ["-1", "2.6", "x", "+1", "1e2", "99999999999999999999999"] {
            let e = set_uint(&mut m, "cols", "Columns", bad).unwrap_err();
            assert!(
                matches!(&e, AppError::Invalid(m) if m == "Columns must be a whole number, 0 or more."),
                "{bad}"
            );
        }
        set_uint(&mut m, "cols", "Columns", " 4 ").unwrap();
        assert_eq!(m.get("cols").unwrap(), &Value::Number(4.into()));
        set_uint(&mut m, "cols", "Columns", "").unwrap();
        assert!(m.get("cols").is_none());
    }

    #[test]
    fn set_number_keeps_unedited() {
        let mut m = map("columns: 4\n");
        set_number(&mut m, "columns", "4").unwrap();
        assert_eq!(m.get("columns").unwrap(), &Value::Number(4.into()));
        set_number(&mut m, "columns", "2.5").unwrap();
        assert_eq!(m.get("columns").unwrap(), &Value::Number(2.5.into()));
        set_number(&mut m, "columns", "7").unwrap();
        assert_eq!(m.get("columns").unwrap(), &Value::Number(7.into()));
        assert!(set_number(&mut m, "columns", "x").is_err());
        assert!(set_number(&mut m, "columns", "NaN").is_err());
        set_number(&mut m, "columns", "").unwrap();
        assert!(m.get("columns").is_none());
    }

    #[test]
    fn masked_rows_keep_blank() {
        let mut m = map("finnhub: abc\nother: def\n");
        let shown = kv_rows_masked(&m, &[]);
        assert!(shown
            .iter()
            .all(|r| r.mode == "secret" && r.value.is_empty()));
        let rs = rows(
            &["finnhub".into(), "other".into()],
            &["finnhub".into(), "other".into()],
            &["string".into(), "string".into()],
            &["".into(), "new".into()],
        )
        .unwrap();
        apply_rows_masked(&mut m, &[], &rs).unwrap();
        assert_eq!(m.get("finnhub").unwrap().as_str(), Some("abc"));
        assert_eq!(m.get("other").unwrap().as_str(), Some("new"));
    }

    #[test]
    fn masked_rows_renamed_blank_moves_the_stored_value() {
        let mut m = map("finnhub: abc\nother: def\n");
        let rs = rows(
            &["finnhub".into(), "other".into()],
            &["finnhub2".into(), "other".into()],
            &["string".into(), "string".into()],
            &["".into(), "".into()],
        )
        .unwrap();
        apply_rows_masked(&mut m, &[], &rs).unwrap();
        assert!(m.get("finnhub").is_none());
        assert_eq!(m.get("finnhub2").unwrap().as_str(), Some("abc"));
        assert_eq!(m.get("other").unwrap().as_str(), Some("def"));
    }
}
