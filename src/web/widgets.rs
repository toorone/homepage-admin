//! The info Widgets screen: a sortable list of `widgets.yaml` entries and
//! the editor drawer for one entry.

use super::board::initial_of;
use super::bookmarks::load_one;
use super::form::{apply_rows, kv_rows_of, render, render_kv, rows};
use super::{q, saved, saved_close, AppError, AppState};
use crate::kv;
use crate::model::widgets::{WidgetsDoc, KNOWN_KINDS};
use crate::secrets::is_secret_key;
use crate::store::{ConfigFile, Hash, Store};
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
    l.doc.add(kind);
    save_doc(&st, &l, &format!("Added widget {}", q(kind))).await?;
    respond(&st, true)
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
    kinds: &'static [&'static str],
}

pub async fn add_panel(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    Ok(Html(render(&AddPanel {
        hash_widgets: l.hash_widgets.to_string(),
        kinds: &KNOWN_KINDS,
    })?))
}

#[derive(Deserialize)]
pub struct IndexQuery {
    index: String,
}

#[derive(Template)]
#[template(path = "_widget_panel.html")]
struct WidgetPanel {
    hash_widgets: String,
    index: usize,
    kind: String,
    initial: String,
    kinds: &'static [&'static str],
    extras: String,
}

pub async fn edit_panel(
    State(st): State<AppState>,
    Query(q): Query<IndexQuery>,
) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    let i = index(&q.index)?;
    let w = l.doc.items.get(i).ok_or(AppError::NotFound)?;
    Ok(Html(render(&WidgetPanel {
        hash_widgets: l.hash_widgets.to_string(),
        index: i,
        kind: w.kind.clone(),
        initial: initial_of(&w.kind),
        kinds: &KNOWN_KINDS,
        extras: render_kv("extra", kv_rows_of(&w.options, &[]))?,
    })?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct WidgetForm {
    index: String,
    kind: String,
    extra_orig: Vec<String>,
    extra_key: Vec<String>,
    extra_type: Vec<String>,
    extra_value: Vec<String>,
    hash_widgets: Option<String>,
}

pub async fn save_widget(
    State(st): State<AppState>,
    Form(f): Form<WidgetForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_widgets, &l)?;
    let i = index(&f.index)?;
    let kind = f.kind.trim();
    if kind.is_empty() {
        return Err(AppError::Invalid("widget type must not be empty".into()));
    }
    let w = l.doc.items.get_mut(i).ok_or(AppError::NotFound)?;
    apply_rows(
        &mut w.options,
        &[],
        &rows(&f.extra_orig, &f.extra_key, &f.extra_type, &f.extra_value)?,
    )?;
    w.kind = kind.to_string();
    save_doc(&st, &l, &format!("Edited widget {}", q(kind))).await?;
    respond(&st, true)
}
