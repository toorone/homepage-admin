//! The info Widgets screen: a sortable list of `widgets.yaml` entries and
//! the editor drawer for one entry.

use super::board::initial_of;
use super::bookmarks::load_one;
use super::form::{
    apply_rows, kv_rows_of, render, render_kv, rows, secret_field, ComboOpt, Row, SecretField,
};
use super::{q, saved, saved_close, with_trigger, AppError, AppState};
use crate::kv;
use crate::model::info_schema::{
    apply_field, apply_more, apply_secret, field_value, kind_info, more_fields, schema_parents,
    FieldKind, FieldSpec, FieldView, KindInfo, INFO_KINDS,
};
use crate::model::widgets::{WidgetsDoc, KNOWN_KINDS};
use crate::secrets::is_secret_key;
use crate::store::{ConfigFile, Hash, Store};
use crate::yaml::{Mapping, Value};
use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, Response};
use axum_extra::extract::Form;
use serde::Deserialize;

pub struct WLoaded {
    pub doc: WidgetsDoc,
    pub hash_widgets: Hash,
}

pub fn load(store: &Store) -> Result<WLoaded, AppError> {
    let (v, hash_widgets) = load_one(store, ConfigFile::Widgets)?;
    let doc = WidgetsDoc::from_value(&v)
        .map_err(|e| AppError::Shape(ConfigFile::Widgets, e.to_string()))?;
    Ok(WLoaded { doc, hash_widgets })
}

// ---- list ---------------------------------------------------------------------

struct WidgetRow {
    index: usize,
    kind: String,
    initial: String,
    summary: String,
}

#[derive(Template)]
#[template(path = "_widgets_list.html")]
struct ListView {
    hash_widgets: String,
    rows: Vec<WidgetRow>,
}

/// Does the text hold a URL with credentials (`scheme://user@host`)?
fn has_userinfo(s: &str) -> bool {
    s.split_whitespace().any(|w| {
        w.split_once("://").is_some_and(|(_, rest)| {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            authority.contains('@')
        })
    })
}

/// Up to three plain option values as `key: value`, never a secret.
fn summary_of(options: &crate::yaml::Mapping) -> String {
    options
        .iter()
        .filter_map(|(k, v)| {
            let k = k.as_str()?;
            if is_secret_key(k) || super::form::is_structured(v) {
                return None;
            }
            let shown = kv::display(v);
            if shown.is_empty() || has_userinfo(&shown) {
                None
            } else {
                Some(format!("{k}: {shown}"))
            }
        })
        .take(3)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn render_list(l: &WLoaded) -> Result<String, AppError> {
    let rows = l
        .doc
        .items
        .iter()
        .enumerate()
        .map(|(index, w)| WidgetRow {
            index,
            kind: w.kind.clone(),
            initial: initial_of(&w.kind),
            summary: summary_of(&w.options),
        })
        .collect();
    render(&ListView {
        hash_widgets: l.hash_widgets.to_string(),
        rows,
    })
}

#[derive(Template)]
#[template(path = "widgets.html")]
struct WidgetsPage {
    board: String,
}

pub async fn page(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let page = WidgetsPage {
        board: render_list(&load(&st.store)?)?,
    };
    Ok(Html(render(&page)?))
}

pub async fn list_fragment(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    Ok(Html(render_list(&load(&st.store)?)?))
}

// ---- mutations ------------------------------------------------------------------

fn check(sent: &Option<String>, l: &WLoaded) -> Result<(), AppError> {
    if sent.as_deref() == Some(l.hash_widgets.as_str()) {
        Ok(())
    } else {
        Err(AppError::Conflict(
            "The config changed since this page was loaded. Reload to continue.".into(),
        ))
    }
}

fn index(s: &str) -> Result<usize, AppError> {
    s.trim()
        .parse()
        .map_err(|_| AppError::Invalid(format!("bad index \"{s}\"")))
}

/// Save widgets.yaml, journalled as `summary`. Returns the change id.
async fn save_doc(st: &AppState, l: &WLoaded, summary: &str) -> Result<Option<String>, AppError> {
    Ok(st
        .store
        .save_yaml(
            ConfigFile::Widgets,
            &l.hash_widgets,
            &l.doc.to_value(),
            summary,
        )
        .await?)
}

/// The type of widget `i`, as its summaries name it.
fn kind_at(l: &WLoaded, i: usize) -> Result<String, AppError> {
    Ok(l.doc.items.get(i).ok_or(AppError::NotFound)?.kind.clone())
}

fn respond(st: &AppState, close: bool) -> Result<Response, AppError> {
    let html = render_list(&load(&st.store)?)?;
    Ok(if close {
        saved_close(html, "Saved")
    } else {
        saved(html, "Saved")
    })
}

#[derive(Deserialize)]
pub struct MoveForm {
    from: String,
    to_index: String,
    hash_widgets: Option<String>,
}

pub async fn move_item(
    State(st): State<AppState>,
    Form(f): Form<MoveForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_widgets, &l)?;
    let from = index(&f.from)?;
    let summary = format!("Moved widget {}", q(&kind_at(&l, from)?));
    l.doc.move_to(from, index(&f.to_index)?)?;
    save_doc(&st, &l, &summary).await?;
    respond(&st, false)
}

#[derive(Deserialize)]
pub struct NewForm {
    kind: String,
    hash_widgets: Option<String>,
}

pub async fn new_widget(
    State(st): State<AppState>,
    Form(f): Form<NewForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_widgets, &l)?;
    let kind = f.kind.trim();
    if kind.is_empty() {
        return Err(AppError::Invalid("widget type must not be empty".into()));
    }
    let i = l.doc.add(kind);
    save_doc(&st, &l, &format!("Added widget {}", q(kind))).await?;
    // Keep the drawer: the page swaps in the new widget's form.
    let html = render_list(&load(&st.store)?)?;
    Ok(with_trigger(
        html,
        serde_json::json!({
            "toast": {"kind": "ok", "msg": format!("Added widget “{kind}”")},
            "openPanel": format!("/widgets/edit?index={i}"),
        }),
    ))
}

#[derive(Deserialize)]
pub struct IndexForm {
    index: String,
    hash_widgets: Option<String>,
}

pub async fn duplicate(
    State(st): State<AppState>,
    Form(f): Form<IndexForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_widgets, &l)?;
    let i = index(&f.index)?;
    let summary = format!("Duplicated widget {}", q(&kind_at(&l, i)?));
    l.doc.duplicate(i)?;
    save_doc(&st, &l, &summary).await?;
    respond(&st, false)
}

pub async fn delete(
    State(st): State<AppState>,
    Form(f): Form<IndexForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_widgets, &l)?;
    let i = index(&f.index)?;
    let summary = format!("Deleted widget {}", q(&kind_at(&l, i)?));
    l.doc.delete(i)?;
    let id = save_doc(&st, &l, &summary).await?;
    super::undo::respond_deleted(&st, "widgets", &summary, id)
}

// ---- panels -----------------------------------------------------------------------

#[derive(Template)]
#[template(path = "_widget_add_panel.html")]
struct AddPanel {
    hash_widgets: String,
    kinds: Vec<ComboOpt>,
    cards: &'static [KindInfo; 14],
}

/// The info widget types, for the type picker.
fn kind_opts() -> Vec<ComboOpt> {
    KNOWN_KINDS
        .iter()
        .map(|k| ComboOpt {
            value: k,
            title: k,
            doc: super::docs::info_widget(k),
        })
        .collect()
}

pub async fn add_panel(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    Ok(Html(render(&AddPanel {
        hash_widgets: l.hash_widgets.to_string(),
        kinds: kind_opts(),
        cards: &INFO_KINDS,
    })?))
}

#[derive(Deserialize)]
pub struct IndexQuery {
    index: String,
}

/// One field of a known widget's form (`templates/_info_fields.html`).
/// `ctl` picks the control: `text`, `textarea`, `icon`, `number`, `seg`,
/// `select`, `list`, `secret` or `locked` (read-only, posts nothing).
struct InfoField {
    /// `f_<path>` with `.` as `__` (`f_format__dateStyle`).
    name: String,
    label: &'static str,
    hint: &'static str,
    ctl: &'static str,
    /// What the control posts untouched: the value as shown, or for a list
    /// the JSON array of its items.
    value: String,
    items: Vec<String>,
    /// (value, label) of a `seg` or `select`.
    options: Vec<(String, String)>,
    secret: Option<SecretField>,
}

impl InfoField {
    /// Does a `select` hold an option for the stored value?
    fn has_option(&self) -> bool {
        self.value.is_empty() || self.options.iter().any(|(v, _)| *v == self.value)
    }
}

struct InfoSection {
    title: &'static str,
    fields: Vec<InfoField>,
}

/// The posted name of a schema field.
fn field_name(path: &str) -> String {
    format!("f_{}", path.replace('.', "__"))
}

/// Choices with this many options or fewer are a segmented control.
const SEG_MAX: usize = 4;

fn info_field(opts: &Mapping, spec: &'static FieldSpec) -> InfoField {
    let view = field_value(opts, spec);
    let shown = match &view {
        FieldView::Scalar(s) => s.clone(),
        FieldView::Bool(b) => b.to_string(),
        _ => String::new(),
    };
    let choices = |allowed: &[&str]| -> (&'static str, Vec<(String, String)>) {
        let ctl = if allowed.len() <= SEG_MAX {
            "seg"
        } else {
            "select"
        };
        let o = allowed
            .iter()
            .map(|a| (a.to_string(), a.to_string()))
            .collect();
        (ctl, o)
    };
    let mut items = Vec::new();
    let mut options = Vec::new();
    let mut secret = None;
    let mut label = spec.label;
    let name = field_name(spec.path);
    let ctl = match (spec.kind, &view) {
        (_, FieldView::Locked) => "locked",
        (FieldKind::Secret, _) => {
            let (parent, key) = match spec.path.split_once('.') {
                None => (Some(opts), spec.path),
                Some((p, c)) => (opts.get(p).and_then(Value::as_mapping), c),
            };
            secret = Some(secret_field(parent, key, name.clone(), spec.label));
            "secret"
        }
        (FieldKind::ChoiceOrList(_), FieldView::List(v)) => {
            // A list of providers: the dashboard can switch between them.
            label = "Providers (switchable)";
            items = v.clone();
            "list"
        }
        (FieldKind::List | FieldKind::TextOrList, _) => {
            items = match &view {
                FieldView::List(v) => v.clone(),
                FieldView::Missing => Vec::new(),
                _ => vec![shown.clone()],
            };
            "list"
        }
        (FieldKind::Toggle { yes, no }, _) => {
            options = vec![("true".into(), yes.into()), ("false".into(), no.into())];
            "seg"
        }
        (FieldKind::Choice(a) | FieldKind::ChoiceNum(a) | FieldKind::ChoiceOrList(a), _) => {
            let (ctl, o) = choices(a);
            options = o;
            ctl
        }
        (FieldKind::Number, _) => "number",
        (FieldKind::Icon, _) => "icon",
        // A line break would not survive a one-line box.
        _ if shown.contains('\n') => "textarea",
        _ => "text",
    };
    let value = if ctl == "list" {
        serde_json::to_string(&items).unwrap_or_default()
    } else {
        shown
    };
    InfoField {
        name,
        label,
        hint: spec.hint,
        ctl,
        value,
        items,
        options,
        secret,
    }
}

/// The form of a known widget: its fields, grouped by section in schema order.
fn info_sections(opts: &Mapping, info: &'static KindInfo) -> Vec<InfoSection> {
    let mut out: Vec<InfoSection> = Vec::new();
    for spec in info.fields {
        let f = info_field(opts, spec);
        match out.iter_mut().find(|s| s.title == spec.section) {
            Some(s) => s.fields.push(f),
            None => out.push(InfoSection {
                title: spec.section,
                fields: vec![f],
            }),
        }
    }
    out
}

#[derive(Template)]
#[template(path = "_widget_panel.html")]
struct WidgetPanel {
    hash_widgets: String,
    index: usize,
    kind: String,
    /// The display name of a known kind, else the kind itself.
    title: String,
    initial: String,
    known: bool,
    kinds: Vec<ComboOpt>,
    sections: Vec<InfoSection>,
    /// A map the form reaches into (`format`), for the More fields hint.
    parent: &'static str,
    /// The field list: every option for an unknown kind (prefix `extra`),
    /// the options the form doesn't claim for a known one (prefix `more`).
    extras: String,
    docs_url: String,
}

pub async fn edit_panel(
    State(st): State<AppState>,
    Query(q): Query<IndexQuery>,
) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    let i = index(&q.index)?;
    let w = l.doc.items.get(i).ok_or(AppError::NotFound)?;
    let info = kind_info(&w.kind);
    let (sections, extras) = match info {
        Some(info) => (
            info_sections(&w.options, info),
            render_kv("more", kv_rows_of(&more_fields(&w.options, info), &[]))?,
        ),
        None => (Vec::new(), render_kv("extra", kv_rows_of(&w.options, &[]))?),
    };
    Ok(Html(render(&WidgetPanel {
        hash_widgets: l.hash_widgets.to_string(),
        index: i,
        kind: w.kind.clone(),
        title: info.map_or_else(|| w.kind.clone(), |k| k.name.to_string()),
        initial: initial_of(&w.kind),
        known: info.is_some(),
        kinds: kind_opts(),
        sections,
        parent: info
            .and_then(|k| schema_parents(k).first().copied())
            .unwrap_or(""),
        extras,
        docs_url: super::docs::info_widget(&w.kind),
    })?))
}

/// A posted form as its raw pairs, in order.
struct Posted(Vec<(String, String)>);

impl Posted {
    fn one(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn all(&self, name: &str) -> Vec<String> {
        self.0
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .collect()
    }

    /// The field-list rows posted under `prefix`.
    fn rows(&self, prefix: &str) -> Result<Vec<Row>, AppError> {
        let a = |s: &str| self.all(&format!("{prefix}_{s}"));
        rows(&a("orig"), &a("key"), &a("type"), &a("value"))
    }
}

/// Saves a known widget's form into `opts`: each field the form posted (a
/// field that posted nothing, such as a read-only one, is left alone), then
/// the "More fields" rows.
fn apply_info_form(opts: &mut Mapping, info: &KindInfo, f: &Posted) -> Result<(), AppError> {
    // The hash check guarantees `opts` is what the form was rendered from.
    let rendered = more_fields(opts, info);
    for spec in info.fields {
        let name = field_name(spec.path);
        let res = if spec.kind == FieldKind::Secret {
            let clear = f.one(&format!("clear_{name}")).is_some();
            apply_secret(opts, spec, f.one(&name).unwrap_or(""), clear)
        } else {
            match f.one(&name) {
                Some(posted) => apply_field(opts, spec, posted),
                None => Ok(()),
            }
        };
        res.map_err(AppError::Invalid)?;
    }
    // A More row may not stand in for a field the form has (unless the
    // stored options really hold such a key, shown in More fields).
    let known: Vec<&str> = info
        .fields
        .iter()
        .flat_map(|s| [s.path, s.path.split_once('.').map_or(s.path, |(p, _)| p)])
        .filter(|k| !rendered.contains_key(*k))
        .collect();
    let mut edited = rendered.clone();
    apply_rows(&mut edited, &known, &f.rows("more")?)?;
    apply_more(opts, info, edited, &rendered);
    Ok(())
}

pub async fn save_widget(
    State(st): State<AppState>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Result<Response, AppError> {
    let f = Posted(pairs);
    let mut l = load(&st.store)?;
    check(&f.one("hash_widgets").map(str::to_string), &l)?;
    let i = index(f.one("index").unwrap_or(""))?;
    let kind = f.one("kind").unwrap_or("").trim().to_string();
    if kind.is_empty() {
        return Err(AppError::Invalid("widget type must not be empty".into()));
    }
    let w = l.doc.items.get_mut(i).ok_or(AppError::NotFound)?;
    // The form is applied as the kind it was rendered for; the new kind
    // shows its own form on the next open.
    if f.one("rendered_kind").is_some_and(|k| k != w.kind) {
        return Err(AppError::Conflict(
            "This widget changed since the editor was opened. Reload to continue.".into(),
        ));
    }
    match kind_info(&w.kind) {
        Some(info) => apply_info_form(&mut w.options, info, &f)?,
        None => apply_rows(&mut w.options, &[], &f.rows("extra")?)?,
    }
    w.kind = kind.clone();
    save_doc(&st, &l, &format!("Edited widget {}", q(&kind))).await?;
    respond(&st, true)
}
