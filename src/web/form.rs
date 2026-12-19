//! Shared form engine: field views, key/value rows and the apply rules
//! that turn a posted form back into YAML without disturbing what the
//! user did not edit. Used by every editor panel and screen.
//!
//! Secret values are never rendered: a secret input is always empty, and a
//! blank submission keeps what is stored. See `crate::secrets`.

use super::AppError;
use crate::apply;
use crate::kv::{self, KvType};
use crate::secrets::{is_plain_placeholder, is_secret_key};
use crate::yaml::{Mapping, Value};
use askama::Template;
use std::borrow::Cow;
use std::collections::HashSet;

pub(crate) fn render<T: Template>(t: &T) -> Result<String, AppError> {
    t.render().map_err(|e| AppError::Internal(e.to_string()))
}

pub(crate) struct Opt {
    pub(crate) v: &'static str,
    pub(crate) sel: bool,
}

/// One suggestion of a type picker (`templates/_combo.html`): the value it
/// fills in, its display title and the docs page the widget link follows.
pub(crate) struct ComboOpt {
    pub(crate) value: &'static str,
    pub(crate) title: &'static str,
    pub(crate) doc: String,
}

/// One row of the "other fields" editor. `mode` is `plain`, `env`, `secret`
/// or `keep` (a list or map that holds secrets: shown as a stub, kept as is).
/// `shape` picks the value control of a `plain` row: `scalar` (text box),
/// `bool` (switch), `list` / `map` (sub-rows, one per item, in `sub`) or
/// `yaml` (anything deeper: a YAML code box). Whatever the control, the
/// posted value is the row's textarea, which keeps `value` until edited.
pub(crate) struct KvRow {
    pub(crate) key: String,
    pub(crate) value: String,
    pub(crate) mode: &'static str,
    pub(crate) opts: Vec<Opt>,
    pub(crate) shape: &'static str,
    pub(crate) sub: Vec<KvSub>,
}

/// One item of a flat list or map shown as sub-rows. `ty` is `string`,
/// `number` or `boolean`; `key` is empty for a list item. `null` marks a
/// stored null (shown as empty text): left empty, it is written back as null.
pub(crate) struct KvSub {
    pub(crate) key: String,
    pub(crate) ty: &'static str,
    pub(crate) value: String,
    pub(crate) null: bool,
}

impl KvRow {
    /// The selected type (what `<prefix>_type` posts).
    pub(crate) fn ty(&self) -> &'static str {
        self.opts
            .iter()
            .find(|o| o.sel)
            .map(|o| o.v)
            .unwrap_or("auto")
    }
}

impl Opt {
    /// Title and screen-reader label of a type button.
    pub(crate) fn title(&self) -> &'static str {
        match self.v {
            "auto" => "Auto",
            "string" => "Text",
            "number" => "Number",
            "boolean" => "Yes/No",
            "list" => "List",
            _ => "Group",
        }
    }
}

/// A sub-row for a scalar, or `None` for anything else.
fn sub_of(key: String, v: &Value) -> Option<KvSub> {
    let ty = match v {
        // A line break would not survive a one-line box.
        Value::String(s) if s.contains('\n') => return None,
        Value::Null | Value::String(_) => "string",
        // Only numbers the sub-row writes back exactly: plain integers within
        // what a browser holds exactly, and plain decimals. Others (1e-7, .inf,
        // huge integers) keep the YAML box.
        Value::Number(n) => {
            let d = kv::display(v);
            let exact_int = n.as_i64().is_some_and(|i| i.unsigned_abs() <= 1 << 53);
            if !kv::is_plain_number(&d) || (n.is_i64() || n.is_u64()) && !exact_int {
                return None;
            }
            "number"
        }
        Value::Bool(_) => "boolean",
        _ => return None,
    };
    Some(KvSub {
        key,
        ty,
        value: kv::display(v),
        null: v.is_null(),
    })
}

/// The value control for `v`, and its sub-rows for a flat list or map.
fn shape_of(v: &Value) -> (&'static str, Vec<KvSub>) {
    match v {
        Value::Bool(_) => ("bool", Vec::new()),
        Value::Sequence(s) => {
            let sub: Option<Vec<KvSub>> = s
                .iter()
                .map(|i| match i {
                    Value::Null => None,
                    _ => sub_of(String::new(), i),
                })
                .collect();
            sub.map_or(("yaml", Vec::new()), |sub| ("list", sub))
        }
        Value::Mapping(m) => {
            let sub: Option<Vec<KvSub>> = m
                .iter()
                .map(|(k, v)| sub_of(k.as_str()?.to_string(), v))
                .collect();
            sub.map_or(("yaml", Vec::new()), |sub| ("map", sub))
        }
        Value::Tagged(_) => ("yaml", Vec::new()),
        _ => ("scalar", Vec::new()),
    }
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
            shape: "scalar",
            sub: Vec::new(),
        };
    }
    if let Some(s) = v.as_str() {
        if is_plain_placeholder(s) {
            return KvRow {
                key: key_s,
                value: s.to_string(),
                mode: "env",
                opts: opts(KvType::String),
                shape: "scalar",
                sub: Vec::new(),
            };
        }
    }
    if is_secret_key(key) {
        return KvRow {
            key: key_s,
            value: String::new(),
            mode: "secret",
            opts: opts(kv::type_of(v)),
            shape: "scalar",
            sub: Vec::new(),
        };
    }
    let (shape, sub) = shape_of(v);
    KvRow {
        key: key_s,
        value: kv::display(v),
        mode: "plain",
        opts: opts(kv::type_of(v)),
        shape,
        sub,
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
                shape: "scalar",
                sub: Vec::new(),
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
    blank_sub: KvSub,
}

pub(crate) fn render_kv(prefix: &'static str, rows: Vec<KvRow>) -> Result<String, AppError> {
    let blank = KvRow {
        key: String::new(),
        value: String::new(),
        mode: "plain",
        opts: opts(KvType::Auto),
        shape: "scalar",
        sub: Vec::new(),
    };
    render(&KvRows {
        prefix,
        rows,
        blank,
        blank_sub: KvSub {
            key: String::new(),
            ty: "string",
            value: String::new(),
            null: false,
        },
    })
}

pub(crate) struct SecretField {
    pub(crate) name: Cow<'static, str>,
    pub(crate) label: &'static str,
    pub(crate) has_value: bool,
    /// The env placeholder, when the stored value is one (safe to show).
    pub(crate) env: String,
}

pub(crate) fn secret_field(
    m: Option<&Mapping>,
    key: &str,
    name: impl Into<Cow<'static, str>>,
    label: &'static str,
) -> SecretField {
    let v = m.and_then(|m| m.get(key));
    let env = v
        .and_then(|v| v.as_str())
        .filter(|s| is_plain_placeholder(s))
        .unwrap_or("")
        .to_string();
    SecretField {
        name: name.into(),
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
    apply::is_structured(v)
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
    apply::key(k)
}

// The save rules live in `crate::apply` (one implementation, shared with the
// info widget schemas); these wrappers turn their messages into `Invalid`.

/// See [`apply::set_text`].
pub(crate) fn set_text(m: &mut Mapping, k: &str, raw: &str) {
    apply::set_text(m, k, raw)
}

/// See [`apply::set_tri`].
pub(crate) fn set_tri(m: &mut Mapping, k: &str, raw: &str) -> Result<(), AppError> {
    apply::set_tri(m, k, raw).map_err(AppError::Invalid)
}

/// See [`apply::set_choice`].
pub(crate) fn set_choice(
    m: &mut Mapping,
    k: &str,
    raw: &str,
    allowed: &[&str],
) -> Result<(), AppError> {
    apply::set_choice(m, k, raw, allowed).map_err(AppError::Invalid)
}

/// See [`apply::set_number`].
pub(crate) fn set_number(m: &mut Mapping, k: &str, raw: &str) -> Result<(), AppError> {
    apply::set_number(m, k, raw).map_err(AppError::Invalid)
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

/// See [`apply::set_secret`].
pub(crate) fn set_secret(m: &mut Mapping, k: &str, raw: &str, clear: &str) {
    apply::set_secret(m, k, raw, clear)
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

/// The options of a segmented control: (value, label) pairs.
pub trait SegOptions {
    fn has(&self, value: &str) -> bool;
}

impl<S: AsRef<str>, L> SegOptions for [(S, L)] {
    fn has(&self, value: &str) -> bool {
        self.iter().any(|(v, _)| v.as_ref() == value)
    }
}

impl<S: AsRef<str>, L, const N: usize> SegOptions for [(S, L); N] {
    fn has(&self, value: &str) -> bool {
        self[..].has(value)
    }
}

impl<S: AsRef<str>, L> SegOptions for Vec<(S, L)> {
    fn has(&self, value: &str) -> bool {
        self[..].has(value)
    }
}

impl<T: SegOptions + ?Sized> SegOptions for &T {
    fn has(&self, value: &str) -> bool {
        (**self).has(value)
    }
}

/// Whether `value` is the value of one of the options (used by the `seg`
/// macro to add an extra option for an unknown stored value).
pub fn seg_has<P: SegOptions + ?Sized>(options: &P, value: &str) -> bool {
    options.has(value)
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
