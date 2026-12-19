//! Edit panels for services and groups, and their save handlers.
//!
//! Secret values are never rendered: a secret input is always empty, and a
//! blank submission keeps what is stored. See `crate::secrets`.

use super::board::{self, Loaded};
use super::form::{
    apply_rows, key, kv_rows_of, render, render_kv, rows, secret_field, set_secret, set_text,
    set_tri, text, text_field, tri, ComboOpt, SecretField, TextField,
};
use super::mutations::{check, path, respond_close, save_both, save_layout, save_services, Hashes};
use super::{icons, q, tabs, AppError, AppState};
use crate::kv;
use crate::model::ops;
use crate::model::service_widgets::SERVICE_WIDGETS;
use crate::model::services::{Item, ItemPath};
use crate::yaml::{Mapping, Value};
use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, Response};
use axum_extra::extract::Form;
use serde::Deserialize;

const SERVICE_KNOWN: [&str; 10] = [
    "href",
    "icon",
    "description",
    "siteMonitor",
    "ping",
    "server",
    "container",
    "target",
    "showStats",
    "widget",
];
const WIDGET_KNOWN: [&str; 5] = ["type", "url", "key", "username", "password"];
const LAYOUT_KNOWN: [&str; 6] = [
    "style",
    "columns",
    "header",
    "icon",
    "initiallyCollapsed",
    "tab",
];

#[derive(Template)]
#[template(path = "_service_panel.html")]
struct ServicePanel {
    hash_services: String,
    hash_settings: String,
    path: String,
    name: String,
    href: TextField,
    icon: TextField,
    icon_preview: String,
    description: TextField,
    site_monitor: TextField,
    ping: TextField,
    server: TextField,
    container: TextField,
    target: TextField,
    show_stats: String,
    widget_type: TextField,
    /// The service widget types offered by the type picker.
    widget_types: Vec<ComboOpt>,
    widget_url: TextField,
    widget_username: TextField,
    widget_key: SecretField,
    widget_password: SecretField,
    extras: String,
    wextras: String,
    /// The docs page of the stored widget type (the link follows the field live).
    widget_doc: String,
}

#[derive(Deserialize)]
pub struct PathQuery {
    path: String,
}

pub async fn service_panel(
    State(st): State<AppState>,
    Query(q): Query<PathQuery>,
) -> Result<Html<String>, AppError> {
    let l = board::load(&st.store)?;
    let p = path(&q.path)?;
    let Some(Item::Service(s)) = l.doc.item(&p) else {
        return Err(AppError::NotFound);
    };
    let f = &s.fields;
    let widget = f.get("widget").and_then(|w| w.as_mapping());
    let empty = Mapping::new();
    let w = widget.unwrap_or(&empty);
    let icon = text_field(
        f,
        "icon",
        "icon",
        "Icon",
        r#"data-icon-input autocomplete="off""#,
    );
    let icon_preview = if icon.mode == "keep" {
        String::new()
    } else {
        icons::preview_url(&icon.value).unwrap_or_default()
    };
    let panel = ServicePanel {
        hash_services: l.hash_services.to_string(),
        hash_settings: l.hash_settings.to_string(),
        path: p.to_string(),
        name: s.name.clone(),
        href: text_field(f, "href", "href", "URL", ""),
        icon_preview,
        icon,
        description: text_field(f, "description", "description", "Description", ""),
        site_monitor: text_field(f, "siteMonitor", "siteMonitor", "Site monitor", ""),
        ping: text_field(f, "ping", "ping", "Ping", ""),
        server: text_field(f, "server", "server", "Docker server", ""),
        container: text_field(f, "container", "container", "Docker container", ""),
        target: text_field(
            f,
            "target",
            "target",
            "Link target",
            r#"placeholder="_blank""#,
        ),
        show_stats: tri(f, "showStats"),
        widget_type: text_field(w, "type", "widget_type", "Type", ""),
        widget_types: SERVICE_WIDGETS
            .iter()
            .map(|w| ComboOpt {
                value: w.ty,
                title: w.title,
                doc: super::docs::service_widget(w.ty),
            })
            .collect(),
        widget_url: text_field(w, "url", "widget_url", "URL", ""),
        widget_username: text_field(w, "username", "widget_username", "Username", ""),
        widget_key: secret_field(widget, "key", "widget_key", "API key"),
        widget_password: secret_field(widget, "password", "widget_password", "Password"),
        extras: render_kv("extra", kv_rows_of(f, &SERVICE_KNOWN))?,
        wextras: render_kv("wextra", kv_rows_of(w, &WIDGET_KNOWN))?,
        widget_doc: super::docs::service_widget(&text_field(w, "type", "", "", "").value),
    };
    Ok(Html(render(&panel)?))
}

#[derive(Template)]
#[template(path = "_group_panel.html")]
struct GroupPanel {
    hash_services: String,
    hash_settings: String,
    path: String,
    name: String,
    style: String,
    columns: String,
    header: String,
    initially_collapsed: String,
    icon: String,
    tab: String,
    tab_options: Vec<String>,
    extras: String,
}

/// The layout entry of a group as a map; a missing or null entry is empty.
fn layout_entry(l: &Loaded, name: &str) -> Result<Mapping, AppError> {
    match l.layout.get(name) {
        None | Some(Value::Null) => Ok(Mapping::new()),
        Some(Value::Mapping(m)) => Ok(m.clone()),
        Some(_) => Err(AppError::Invalid(
            "The layout entry for this group is not a map.".into(),
        )),
    }
}

fn top_group(l: &Loaded, p: &ItemPath) -> Result<usize, AppError> {
    if p.0.len() != 1 {
        return Err(AppError::Invalid(
            "only top-level groups have layout settings".into(),
        ));
    }
    if p.0[0] >= l.doc.groups.len() {
        return Err(AppError::NotFound);
    }
    Ok(p.0[0])
}

pub async fn group_panel(
    State(st): State<AppState>,
    Query(q): Query<PathQuery>,
) -> Result<Html<String>, AppError> {
    let l = board::load(&st.store)?;
    let p = path(&q.path)?;
    let idx = top_group(&l, &p)?;
    let name = l.doc.groups[idx].name.clone();
    let e = layout_entry(&l, &name)?;
    let panel = GroupPanel {
        hash_services: l.hash_services.to_string(),
        hash_settings: l.hash_settings.to_string(),
        path: p.to_string(),
        style: text(&e, "style"),
        columns: text(&e, "columns"),
        header: tri(&e, "header"),
        initially_collapsed: tri(&e, "initiallyCollapsed"),
        icon: text(&e, "icon"),
        tab_options: tab_choices(l.layout.tabs(), &text(&e, "tab")),
        tab: text(&e, "tab"),
        extras: render_kv("extra", kv_rows_of(&e, &LAYOUT_KNOWN))?,
        name,
    };
    Ok(Html(render(&panel)?))
}

// ---- applying forms -----------------------------------------------------------

// ---- save service ----------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ServiceForm {
    path: String,
    name: String,
    href: String,
    icon: String,
    description: String,
    #[serde(rename = "siteMonitor")]
    site_monitor: String,
    ping: String,
    server: String,
    container: String,
    target: String,
    #[serde(rename = "showStats")]
    show_stats: String,
    widget_type: String,
    widget_url: String,
    widget_key: String,
    widget_username: String,
    widget_password: String,
    clear_widget_key: String,
    clear_widget_password: String,
    extra_orig: Vec<String>,
    extra_key: Vec<String>,
    extra_type: Vec<String>,
    extra_value: Vec<String>,
    wextra_orig: Vec<String>,
    wextra_key: Vec<String>,
    wextra_type: Vec<String>,
    wextra_value: Vec<String>,
    hash_services: Option<String>,
    hash_settings: Option<String>,
}

fn apply_service(f: &mut Mapping, form: &ServiceForm) -> Result<(), AppError> {
    for (k, v) in [
        ("href", &form.href),
        ("icon", &form.icon),
        ("description", &form.description),
        ("siteMonitor", &form.site_monitor),
        ("ping", &form.ping),
        ("server", &form.server),
        ("container", &form.container),
        ("target", &form.target),
    ] {
        set_text(f, k, v);
    }
    set_tri(f, "showStats", &form.show_stats)?;
    apply_rows(
        f,
        &SERVICE_KNOWN,
        &rows(
            &form.extra_orig,
            &form.extra_key,
            &form.extra_type,
            &form.extra_value,
        )?,
    )?;

    // A stored widget that is not a map is not ours to edit.
    let mut w = match f.get("widget") {
        None | Some(Value::Null) => Mapping::new(),
        Some(Value::Mapping(m)) => m.clone(),
        Some(_) => return Ok(()),
    };
    set_text(&mut w, "type", &form.widget_type);
    set_text(&mut w, "url", &form.widget_url);
    set_text(&mut w, "username", &form.widget_username);
    set_secret(&mut w, "key", &form.widget_key, &form.clear_widget_key);
    set_secret(
        &mut w,
        "password",
        &form.widget_password,
        &form.clear_widget_password,
    );
    apply_rows(
        &mut w,
        &WIDGET_KNOWN,
        &rows(
            &form.wextra_orig,
            &form.wextra_key,
            &form.wextra_type,
            &form.wextra_value,
        )?,
    )?;
    if w.is_empty() {
        f.shift_remove("widget");
    } else {
        f.insert(key("widget"), Value::Mapping(w));
    }
    Ok(())
}

pub async fn save_service(
    State(st): State<AppState>,
    Form(form): Form<ServiceForm>,
) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    check(
        &Hashes {
            hash_services: form.hash_services.clone(),
            hash_settings: form.hash_settings.clone(),
        },
        &l,
    )?;
    let p = path(&form.path)?;
    let Some(Item::Service(s)) = l.doc.item_mut(&p) else {
        return Err(AppError::NotFound);
    };
    apply_service(&mut s.fields, &form)?;
    // A saved service is always written as a map, never as `Name:` (null).
    s.was_null = false;
    let old = s.name.clone();
    let renamed = form.name.trim() != s.name;
    if renamed {
        ops::rename_item(&mut l.doc, &mut l.layout, &p, &form.name)?;
    }
    let summary = if renamed {
        let new = l
            .doc
            .item(&p)
            .map(|i| i.name().to_string())
            .unwrap_or_default();
        format!("Edited service {} (renamed from {})", q(&new), q(&old))
    } else {
        format!("Edited service {}", q(&old))
    };
    save_services(&st, &l, &summary).await?;
    respond_close(&st)
}

// ---- save group ---------------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct GroupForm {
    path: String,
    name: String,
    style: String,
    columns: String,
    header: String,
    #[serde(rename = "initiallyCollapsed")]
    initially_collapsed: String,
    icon: String,
    tab: String,
    tab_new: String,
    extra_orig: Vec<String>,
    extra_key: Vec<String>,
    extra_type: Vec<String>,
    extra_value: Vec<String>,
    hash_services: Option<String>,
    hash_settings: Option<String>,
}

fn apply_group(e: &mut Mapping, form: &GroupForm) -> Result<(), AppError> {
    match form.style.trim() {
        "" => {
            e.shift_remove("style");
        }
        s @ ("row" | "column") => set_text(e, "style", s),
        // An unknown stored style posted back unchanged is kept.
        s if e.get("style").and_then(Value::as_str) == Some(s) => {}
        _ => {
            return Err(AppError::Invalid(
                "field style: must be row or column".into(),
            ))
        }
    }
    let cols = form.columns.trim();
    if cols.is_empty() {
        e.shift_remove("columns");
    } else if e.get("columns").map(kv::display).as_deref() != Some(cols) {
        let n: i64 = cols
            .parse()
            .map_err(|_| AppError::Invalid("field columns: must be a whole number".into()))?;
        e.insert(key("columns"), Value::Number(n.into()));
    }
    set_tri(e, "header", &form.header)?;
    set_text(e, "icon", &form.icon);
    set_tri(e, "initiallyCollapsed", &form.initially_collapsed)?;
    apply_rows(
        e,
        &LAYOUT_KNOWN,
        &rows(
            &form.extra_orig,
            &form.extra_key,
            &form.extra_type,
            &form.extra_value,
        )?,
    )
}

/// The radio value of the group editor's "New tab" choice.
pub(crate) const NEW_TAB: &str = "__new__";

/// The tab a group editor posted: an existing tab, "" for every tab, or the
/// typed name when "New tab" was picked.
pub(crate) fn posted_tab(tab: &str, tab_new: &str) -> Result<String, AppError> {
    if tab != NEW_TAB {
        return Ok(tab.to_string());
    }
    let name = tab_new.trim();
    if name.is_empty() {
        return Err(AppError::Invalid(
            "Type a name for the new tab, or pick one of the tabs.".into(),
        ));
    }
    Ok(name.to_string())
}

/// The tabs a group editor offers. The group's own tab is always among them,
/// so one choice is always picked and a save never drops the tab by accident.
pub(crate) fn tab_choices(mut tabs: Vec<String>, current: &str) -> Vec<String> {
    if !current.is_empty() && !tabs.iter().any(|t| t == current) {
        tabs.push(current.to_string());
    }
    tabs
}

pub async fn save_group(
    State(st): State<AppState>,
    Form(form): Form<GroupForm>,
) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    check(
        &Hashes {
            hash_services: form.hash_services.clone(),
            hash_settings: form.hash_settings.clone(),
        },
        &l,
    )?;
    let p = path(&form.path)?;
    let idx = top_group(&l, &p)?;
    let old = l.doc.groups[idx].name.clone();
    let stored = layout_entry(&l, &old)?;
    let mut entry = stored.clone();
    apply_group(&mut entry, &form)?;
    // A tab posted back as stored keeps its stored value and type.
    let current = l.layout.tab(&old);
    let posted = posted_tab(&form.tab, &form.tab_new)?;
    let posted = posted.trim();
    if posted != current.as_deref().unwrap_or("") {
        if posted.is_empty() {
            entry.shift_remove("tab");
        } else {
            let t = l
                .layout
                .check_tab_name(posted, current.as_deref())
                .map_err(AppError::Invalid)?;
            set_text(&mut entry, "tab", &t);
        }
    }
    let renamed = form.name.trim() != old;
    if renamed {
        rename_group(&st, &mut l, &p, &form.name, &stored, entry)?;
    } else if !entry.is_empty() || matches!(l.layout.get(&old), Some(Value::Mapping(_))) {
        // Do not invent an empty entry; keep a stored null as it is.
        l.layout.set(&old, Value::Mapping(entry));
    }
    if renamed {
        let summary = format!(
            "Renamed group {} to {}",
            q(&old),
            q(&l.doc.groups[idx].name)
        );
        save_both(&st, &l, &summary).await?;
    } else {
        let summary = format!("Edited group {}", q(&old));
        save_layout(&st, &l.settings, &l.layout, &l.hash_settings, &summary).await?;
    }
    respond_close(&st)
}

/// Rename the top-level group at `p` and carry its layout entry (`stored`,
/// edited into `entry`) to the new name. A bookmark group with the same name
/// shares the entry, so when one is involved the entry it uses stays its own:
/// - the new name is a bookmark group's and has an entry: that entry is kept,
///   with only the fields edited in this save changed; the old entry goes
///   unless a bookmark group still uses it;
/// - the old name is still a bookmark group's: the service group gets a copy
///   right after it, and the old entry stays;
/// - otherwise the entry is renamed in place.
///
/// bookmarks.yaml is read only when either name has an entry; if it can't be
/// read the rename is refused rather than guessed.
fn rename_group(
    st: &AppState,
    l: &mut Loaded,
    p: &ItemPath,
    new: &str,
    stored: &Mapping,
    entry: Mapping,
) -> Result<(), AppError> {
    let old = l.doc.groups[p.0[0]].name.clone();
    let has_entry = |n: &str| l.layout.get(n).is_some();
    let bookmarks = if has_entry(&old) || has_entry(new.trim()) {
        tabs::shared_names(&st.store, "services")?
    } else {
        Vec::new()
    };
    let mut plain = l.layout.clone();
    ops::rename_item(&mut l.doc, &mut plain, p, new)?;
    let name = l.doc.groups[p.0[0]].name.clone();
    if bookmarks.contains(&name) && has_entry(&name) {
        let mut kept = layout_entry(l, &name)?;
        if merge_edits(&mut kept, stored, &entry) {
            l.layout.set(&name, Value::Mapping(kept));
        }
        if !bookmarks.contains(&old) {
            l.layout.remove(&old);
        }
    } else if bookmarks.contains(&old) && has_entry(&old) {
        let copy = match l.layout.get(&old) {
            Some(v @ Value::Null) if entry.is_empty() => v.clone(),
            _ => Value::Mapping(entry),
        };
        l.layout.insert_after(&old, &name, copy);
    } else {
        l.layout = plain;
        // Do not invent an empty entry; keep a stored null as it is.
        if !entry.is_empty() || matches!(l.layout.get(&name), Some(Value::Mapping(_))) {
            l.layout.set(&name, Value::Mapping(entry));
        }
    }
    Ok(())
}

/// Apply to `target` the keys that differ between `before` and `after`.
/// Returns whether anything differed.
fn merge_edits(target: &mut Mapping, before: &Mapping, after: &Mapping) -> bool {
    let mut changed = false;
    let keys: Vec<Value> = after
        .keys()
        .chain(before.keys().filter(|k| !after.contains_key(*k)))
        .cloned()
        .collect();
    for k in keys {
        if before.get(&k) == after.get(&k) {
            continue;
        }
        changed = true;
        match after.get(&k) {
            Some(v) => {
                target.insert(k, v.clone());
            }
            None => {
                target.shift_remove(&k);
            }
        }
    }
    changed
}
