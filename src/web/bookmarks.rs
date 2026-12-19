//! The Bookmarks screen: board, board mutations, and the bookmark and group
//! editors. Mirrors the Services screen; bookmarks have no subgroups, and
//! only a group reorder touches settings (through the layout order).

use super::board::{host_of, initial_of};
use super::form::{
    apply_rows, kv_rows_of, render, render_kv, rows, set_text, text_field, TextField,
};
use super::mutations::{save_layout, with_layout};
use super::{icons, q, saved, saved_close, AppError, AppState};
use crate::model::bookmarks::{
    bm_add, bm_add_group, bm_delete, bm_delete_group, bm_duplicate, bm_effective_order, bm_move,
    bm_rename, bm_rename_group, bm_reorder_groups, BookmarksDoc,
};
use crate::model::layout::Layout;
use crate::store::{ConfigFile, Hash, Store};
use crate::yaml::Value;
use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, Response};
use axum_extra::extract::Form;
use serde::Deserialize;

pub struct BLoaded {
    pub doc: BookmarksDoc,
    pub settings: Value,
    pub layout: Layout,
    pub hash_bookmarks: Hash,
    pub hash_settings: Hash,
}

pub(super) fn load_one(store: &Store, f: ConfigFile) -> Result<(Value, Hash), AppError> {
    store.load_yaml(f).map_err(|e| AppError::from_load(f, e))
}

pub fn load(store: &Store) -> Result<BLoaded, AppError> {
    let (bv, hash_bookmarks) = load_one(store, ConfigFile::Bookmarks)?;
    let (settings, hash_settings) = load_one(store, ConfigFile::Settings)?;
    let doc = BookmarksDoc::from_value(&bv)
        .map_err(|e| AppError::Shape(ConfigFile::Bookmarks, e.to_string()))?;
    let layout = Layout::from_settings(&settings)
        .map_err(|e| AppError::Shape(ConfigFile::Settings, e.to_string()))?;
    Ok(BLoaded {
        doc,
        settings,
        layout,
        hash_bookmarks,
        hash_settings,
    })
}

// ---- board -------------------------------------------------------------------

struct BookmarkRow {
    path: String,
    name: String,
    icon_url: String,
    /// Tile text when there is no icon: `abbr` (up to 2 characters), else the first letter.
    initial: String,
    host: String,
}

struct BGroupView {
    path: String,
    name: String,
    tab: String,
    hue: usize,
    rows: Vec<BookmarkRow>,
}

#[derive(Template)]
#[template(path = "_bookmarks_board.html")]
struct BoardView {
    hash_bookmarks: String,
    hash_settings: String,
    board: &'static str,
    tabs: Vec<super::tabs::TabView>,
    total: usize,
    groups: Vec<BGroupView>,
}

pub fn render_board(l: &BLoaded, store: &Store) -> Result<String, AppError> {
    let mut groups = Vec::new();
    for (pos, gi) in bm_effective_order(&l.doc, &l.layout)
        .into_iter()
        .enumerate()
    {
        let g = &l.doc.groups[gi];
        let rows = g
            .items
            .iter()
            .enumerate()
            .map(|(ii, b)| {
                let text = |k: &str| b.fields.get(k).and_then(|v| v.as_str()).unwrap_or("");
                let abbr: String = text("abbr").trim().chars().take(2).collect();
                BookmarkRow {
                    path: format!("{gi}.{ii}"),
                    name: b.name.clone(),
                    icon_url: icons::preview_url(text("icon")).unwrap_or_default(),
                    initial: if abbr.is_empty() {
                        initial_of(&b.name)
                    } else {
                        abbr
                    },
                    host: host_of(text("href")),
                }
            })
            .collect();
        groups.push(BGroupView {
            path: gi.to_string(),
            tab: l.layout.tab(&g.name).unwrap_or_default(),
            name: g.name.clone(),
            hue: pos % 6,
            rows,
        });
    }
    let names: Vec<String> = l.doc.groups.iter().map(|g| g.name.clone()).collect();
    BoardView {
        hash_bookmarks: l.hash_bookmarks.to_string(),
        hash_settings: l.hash_settings.to_string(),
        board: "bookmarks",
        tabs: super::tabs::tab_bar(&l.layout, "bookmarks", &names, store),
        total: groups.iter().map(|g| g.rows.len()).sum(),
        groups,
    }
    .render()
    .map_err(|e| AppError::Internal(e.to_string()))
}

#[derive(Template)]
#[template(path = "bookmarks.html")]
struct BookmarksPage {
    board: String,
}

pub async fn page(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    let page = BookmarksPage {
        board: render_board(&l, &st.store)?,
    };
    Ok(Html(render(&page)?))
}

pub async fn board_fragment(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    Ok(Html(render_board(&load(&st.store)?, &st.store)?))
}

// ---- mutations ------------------------------------------------------------------

#[derive(Deserialize)]
pub struct Hashes {
    hash_bookmarks: Option<String>,
    hash_settings: Option<String>,
}

fn check(h: &Hashes, l: &BLoaded) -> Result<(), AppError> {
    let ok = h.hash_bookmarks.as_deref() == Some(l.hash_bookmarks.as_str())
        && h.hash_settings.as_deref() == Some(l.hash_settings.as_str());
    if ok {
        Ok(())
    } else {
        Err(AppError::Conflict(
            "The config changed since this page was loaded. Reload to continue.".into(),
        ))
    }
}

/// `"g"` → group index.
fn group_idx(s: &str) -> Result<usize, AppError> {
    s.parse()
        .map_err(|_| AppError::Invalid(format!("bad path \"{s}\"")))
}

/// `"g.i"` → (group, bookmark).
fn item_idx(s: &str) -> Result<(usize, usize), AppError> {
    let bad = || AppError::Invalid(format!("bad path \"{s}\""));
    let (g, i) = s.split_once('.').ok_or_else(bad)?;
    Ok((g.parse().map_err(|_| bad())?, i.parse().map_err(|_| bad())?))
}

/// Save bookmarks.yaml alone, journalled as `summary`. Returns the change id.
async fn save_bookmarks(
    st: &AppState,
    l: &BLoaded,
    summary: &str,
) -> Result<Option<String>, AppError> {
    Ok(st
        .store
        .save_yaml(
            ConfigFile::Bookmarks,
            &l.hash_bookmarks,
            &l.doc.to_value(),
            summary,
        )
        .await?)
}

/// Save bookmarks and the layout section of settings together, as one change.
async fn save_pair(st: &AppState, l: &BLoaded, summary: &str) -> Result<Option<String>, AppError> {
    Ok(st
        .store
        .save_yaml_pair(
            (ConfigFile::Bookmarks, &l.hash_bookmarks, &l.doc.to_value()),
            (
                ConfigFile::Settings,
                &l.hash_settings,
                &with_layout(&l.settings, &l.layout),
            ),
            summary,
        )
        .await?)
}

/// Name of bookmark group `g`.
fn group_name(l: &BLoaded, g: usize) -> Result<String, AppError> {
    Ok(l.doc.groups.get(g).ok_or(AppError::NotFound)?.name.clone())
}

/// Name of bookmark `(g, i)` and of its group.
fn bookmark_name(l: &BLoaded, (g, i): (usize, usize)) -> Result<(String, String), AppError> {
    let grp = l.doc.groups.get(g).ok_or(AppError::NotFound)?;
    let b = grp.items.get(i).ok_or(AppError::NotFound)?;
    Ok((b.name.clone(), grp.name.clone()))
}

pub(crate) fn respond(st: &AppState, close: bool) -> Result<Response, AppError> {
    respond_msg(st, close, "Saved")
}

/// Like [`respond`], naming the tab the page should show after the swap.
pub(crate) fn respond_tab(st: &AppState, close: bool, tab: &str) -> Result<Response, AppError> {
    let html = render_board(&load(&st.store)?, &st.store)?;
    Ok(super::saved_with(html, "Saved", close, Some(tab)))
}

fn respond_msg(st: &AppState, close: bool, msg: &str) -> Result<Response, AppError> {
    let html = render_board(&load(&st.store)?, &st.store)?;
    Ok(if close {
        saved_close(html, msg)
    } else {
        saved(html, msg)
    })
}

#[derive(Deserialize)]
pub struct MoveForm {
    from: String,
    to_parent: String,
    to_index: String,
    #[serde(flatten)]
    h: Hashes,
}

pub async fn move_item(
    State(st): State<AppState>,
    Form(f): Form<MoveForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.h, &l)?;
    let idx: usize = f
        .to_index
        .parse()
        .map_err(|_| AppError::Invalid("bad index".into()))?;
    let from = item_idx(&f.from)?;
    let to = group_idx(&f.to_parent)?;
    let (name, from_group) = bookmark_name(&l, from)?;
    let summary = if to == from.0 {
        format!("Moved bookmark {}", q(&name))
    } else {
        format!(
            "Moved bookmark {} to {}",
            q(&name),
            q(&group_name(&l, to).unwrap_or(from_group))
        )
    };
    bm_move(&mut l.doc, from, to, idx)?;
    save_bookmarks(&st, &l, &summary).await?;
    respond(&st, false)
}

#[derive(Deserialize)]
pub struct ReorderForm {
    #[serde(default)]
    order: Vec<String>,
    #[serde(flatten)]
    h: Hashes,
}

pub async fn reorder(
    State(st): State<AppState>,
    Form(f): Form<ReorderForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.h, &l)?;
    bm_reorder_groups(&mut l.doc, &mut l.layout, &f.order)?;
    // The board shows `bm_effective_order`; a layout entry can pin a group in place.
    let shown: Vec<&str> = bm_effective_order(&l.doc, &l.layout)
        .into_iter()
        .map(|i| l.doc.groups[i].name.as_str())
        .collect();
    if let Some((want, _)) = shown.iter().zip(&f.order).find(|(a, b)| a != b) {
        return Err(AppError::Invalid(format!(
            "\u{201c}{want}\u{201d} keeps its place because the layout in settings.yaml lists it (shared with a service group of the same name). Move it from the Services board, or rename one of the groups."
        )));
    }
    save_pair(&st, &l, "Reordered bookmark groups").await?;
    respond(&st, false)
}

#[derive(Deserialize)]
pub struct NewForm {
    parent: String,
    name: String,
    #[serde(flatten)]
    h: Hashes,
}

pub async fn new_bookmark(
    State(st): State<AppState>,
    Form(f): Form<NewForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.h, &l)?;
    let g = group_idx(&f.parent)?;
    let name = f.name.trim();
    let summary = format!("Added bookmark {} to {}", q(name), q(&group_name(&l, g)?));
    bm_add(&mut l.doc, g, name)?;
    save_bookmarks(&st, &l, &summary).await?;
    respond(&st, false)
}

pub async fn new_group(
    State(st): State<AppState>,
    Form(f): Form<NewForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.h, &l)?;
    let name = f.name.trim();
    bm_add_group(&mut l.doc, name)?;
    save_bookmarks(&st, &l, &format!("Added bookmark group {}", q(name))).await?;
    respond(&st, false)
}

#[derive(Deserialize)]
pub struct PathForm {
    path: String,
    #[serde(flatten)]
    h: Hashes,
}

pub async fn delete(
    State(st): State<AppState>,
    Form(f): Form<PathForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.h, &l)?;
    let (summary, msg) = if f.path.contains('.') {
        let at = item_idx(&f.path)?;
        let (name, group) = bookmark_name(&l, at)?;
        bm_delete(&mut l.doc, at)?;
        (
            format!("Deleted bookmark {} from {}", q(&name), q(&group)),
            format!("Deleted bookmark {}", q(&name)),
        )
    } else {
        let g = group_idx(&f.path)?;
        let name = group_name(&l, g)?;
        bm_delete_group(&mut l.doc, g)?;
        let s = format!("Deleted bookmark group {}", q(&name));
        (s.clone(), s)
    };
    let id = save_bookmarks(&st, &l, &summary).await?;
    super::undo::respond_deleted(&st, "bookmarks", &msg, id)
}

pub async fn duplicate(
    State(st): State<AppState>,
    Form(f): Form<PathForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.h, &l)?;
    let at = item_idx(&f.path)?;
    let (name, _) = bookmark_name(&l, at)?;
    bm_duplicate(&mut l.doc, at)?;
    save_bookmarks(&st, &l, &format!("Duplicated bookmark {}", q(&name))).await?;
    respond(&st, false)
}

// ---- editors --------------------------------------------------------------------

const KNOWN: [&str; 4] = ["abbr", "href", "icon", "description"];

#[derive(Deserialize)]
pub struct PathQuery {
    path: String,
}

#[derive(Template)]
#[template(path = "_bookmark_panel.html")]
struct BookmarkPanel {
    hash_bookmarks: String,
    hash_settings: String,
    path: String,
    name: String,
    abbr: TextField,
    href: TextField,
    icon: TextField,
    icon_preview: String,
    description: TextField,
    extras: String,
}

pub async fn bookmark_panel(
    State(st): State<AppState>,
    Query(q): Query<PathQuery>,
) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    let (g, i) = item_idx(&q.path)?;
    let b = l
        .doc
        .groups
        .get(g)
        .and_then(|g| g.items.get(i))
        .ok_or(AppError::NotFound)?;
    let f = &b.fields;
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
    let panel = BookmarkPanel {
        hash_bookmarks: l.hash_bookmarks.to_string(),
        hash_settings: l.hash_settings.to_string(),
        path: q.path.clone(),
        name: b.name.clone(),
        abbr: text_field(
            f,
            "abbr",
            "abbr",
            "Abbreviation",
            r#"maxlength="2" placeholder="Up to 2 characters""#,
        ),
        href: text_field(f, "href", "href", "URL", ""),
        icon_preview,
        icon,
        description: text_field(f, "description", "description", "Description", ""),
        extras: render_kv("extra", kv_rows_of(f, &KNOWN))?,
    };
    Ok(Html(render(&panel)?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct BookmarkForm {
    path: String,
    name: String,
    abbr: String,
    href: String,
    icon: String,
    description: String,
    extra_orig: Vec<String>,
    extra_key: Vec<String>,
    extra_type: Vec<String>,
    extra_value: Vec<String>,
    hash_bookmarks: Option<String>,
    hash_settings: Option<String>,
}

pub async fn save_bookmark(
    State(st): State<AppState>,
    Form(form): Form<BookmarkForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(
        &Hashes {
            hash_bookmarks: form.hash_bookmarks.clone(),
            hash_settings: form.hash_settings.clone(),
        },
        &l,
    )?;
    let (g, i) = item_idx(&form.path)?;
    let b = l
        .doc
        .groups
        .get_mut(g)
        .and_then(|g| g.items.get_mut(i))
        .ok_or(AppError::NotFound)?;
    for (k, v) in [
        ("abbr", &form.abbr),
        ("href", &form.href),
        ("icon", &form.icon),
        ("description", &form.description),
    ] {
        set_text(&mut b.fields, k, v);
    }
    apply_rows(
        &mut b.fields,
        &KNOWN,
        &rows(
            &form.extra_orig,
            &form.extra_key,
            &form.extra_type,
            &form.extra_value,
        )?,
    )?;
    let old = b.name.clone();
    let summary = if form.name != b.name && form.name.trim() != b.name {
        bm_rename(&mut l.doc, (g, i), &form.name)?;
        let (new, _) = bookmark_name(&l, (g, i))?;
        format!("Edited bookmark {} (renamed from {})", q(&new), q(&old))
    } else {
        format!("Edited bookmark {}", q(&old))
    };
    save_bookmarks(&st, &l, &summary).await?;
    respond(&st, true)
}

#[derive(Template)]
#[template(path = "_bgroup_panel.html")]
struct GroupPanel {
    hash_bookmarks: String,
    hash_settings: String,
    path: String,
    name: String,
    initial: String,
    tab: String,
    tab_options: Vec<String>,
    shared: bool,
}

pub async fn group_panel(
    State(st): State<AppState>,
    Query(q): Query<PathQuery>,
) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    let g = group_idx(&q.path)?;
    let name = l.doc.groups.get(g).ok_or(AppError::NotFound)?.name.clone();
    // If services.yaml can't be read the hint is simply left out: the panel
    // belongs to bookmarks.yaml and must still open.
    let shared =
        super::tabs::other_groups(&st.store, "bookmarks").is_some_and(|n| n.contains(&name));
    Ok(Html(render(&GroupPanel {
        tab_options: super::panels::tab_choices(
            l.layout.tabs(),
            &l.layout.tab(&name).unwrap_or_default(),
        ),
        tab: l.layout.tab(&name).unwrap_or_default(),
        shared,
        hash_bookmarks: l.hash_bookmarks.to_string(),
        hash_settings: l.hash_settings.to_string(),
        path: q.path.clone(),
        initial: initial_of(&name),
        name,
    })?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct GroupForm {
    path: String,
    name: String,
    tab: String,
    tab_new: String,
    hash_bookmarks: Option<String>,
    hash_settings: Option<String>,
}

/// Apply a posted tab to the layout entry of `name`. Returns whether the layout changed.
/// `services` are the service group names, `None` when services.yaml can't be read.
fn apply_tab(
    layout: &mut Layout,
    name: &str,
    posted: &str,
    services: Option<&[String]>,
) -> Result<bool, AppError> {
    let current = layout.tab(name);
    let posted = posted.trim();
    if posted == current.as_deref().unwrap_or("") {
        return Ok(false);
    }
    if posted.is_empty() {
        layout.set_tab(name, None);
        give_back(layout, name, services);
    } else {
        let t = layout
            .check_tab_name(posted, current.as_deref())
            .map_err(AppError::Invalid)?;
        layout.set_tab(name, Some(t));
    }
    Ok(true)
}

/// Homepage shows a bookmark group that has a layout entry among the service
/// groups. Once its tab is gone and nothing else is left in the entry, drop
/// the entry so the group goes back to the bookmarks. An entry a service
/// group of the same name uses stays, since it orders that service group; so
/// does any entry when the service groups can't be read.
pub(crate) fn give_back(layout: &mut Layout, name: &str, services: Option<&[String]>) {
    if services.is_some_and(|s| !s.iter().any(|g| g == name)) {
        layout.remove_if_empty(name);
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct TabForm {
    path: String,
    tab: String,
    hash_bookmarks: Option<String>,
    hash_settings: Option<String>,
}

pub async fn set_tab(
    State(st): State<AppState>,
    Form(f): Form<TabForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(
        &Hashes {
            hash_bookmarks: f.hash_bookmarks.clone(),
            hash_settings: f.hash_settings.clone(),
        },
        &l,
    )?;
    let name = l
        .doc
        .groups
        .get(group_idx(&f.path)?)
        .ok_or(AppError::NotFound)?
        .name
        .clone();
    // A bookmark group with a layout entry shows among the service groups.
    let had_entry = l.layout.get(&name).is_some();
    let old_tab = l.layout.tab(&name);
    let services = super::tabs::other_groups(&st.store, "bookmarks");
    if apply_tab(&mut l.layout, &name, &f.tab, services.as_deref())? {
        let summary = match (l.layout.tab(&name), old_tab) {
            (Some(t), _) => format!("Moved bookmark group {} to tab {}", q(&name), q(&t)),
            (None, Some(o)) => format!("Removed bookmark group {} from tab {}", q(&name), q(&o)),
            (None, None) => format!("Edited bookmark group {}", q(&name)),
        };
        save_layout(&st, &l.settings, &l.layout, &l.hash_settings, &summary).await?;
        if !had_entry && l.layout.get(&name).is_some() {
            return respond_msg(
                &st,
                false,
                "Moved beside your service groups on the dashboard, as Homepage does for bookmark groups with a tab.",
            );
        }
    }
    respond(&st, false)
}

pub async fn save_group(
    State(st): State<AppState>,
    Form(form): Form<GroupForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(
        &Hashes {
            hash_bookmarks: form.hash_bookmarks.clone(),
            hash_settings: form.hash_settings.clone(),
        },
        &l,
    )?;
    let g = group_idx(&form.path)?;
    let old = l.doc.groups.get(g).ok_or(AppError::NotFound)?.name.clone();
    let renamed = form.name != old && form.name.trim() != old;
    let mut layout_changed = false;
    let posted = super::panels::posted_tab(&form.tab, &form.tab_new)?;
    // The form was filled from the old name, so compare against it before any rename.
    let tab_edited = posted.trim() != l.layout.tab(&old).unwrap_or_default();
    if renamed {
        bm_rename_group(&mut l.doc, g, &form.name)?;
    }
    let name = l.doc.groups[g].name.clone();
    if renamed && l.layout.get(&old).is_some() {
        // Service groups share layout entries with bookmark groups of the same name.
        let services = super::tabs::shared_names(&st.store, "bookmarks")?;
        if services.contains(&name) {
            // The new name already shares an entry with a service group: that entry stays as it
            // is. The old entry goes unless a service group still uses it.
            if !services.contains(&old) {
                l.layout.remove(&old);
                layout_changed = true;
            }
        } else if services.contains(&old) {
            // The old entry still belongs to the service group; the bookmark group gets a copy.
            if let Some(v) = l.layout.get(&old).cloned() {
                l.layout.set(&name, v);
                layout_changed = true;
            }
        } else {
            l.layout.rename(&old, &name);
            layout_changed = true;
        }
    }
    // The tab is read under the name the group has now.
    if tab_edited {
        let services = super::tabs::other_groups(&st.store, "bookmarks");
        layout_changed |= apply_tab(&mut l.layout, &name, &posted, services.as_deref())?;
    }
    let summary = if renamed {
        format!("Renamed bookmark group {} to {}", q(&old), q(&name))
    } else {
        format!("Edited bookmark group {}", q(&old))
    };
    match (renamed, layout_changed) {
        (true, true) => save_pair(&st, &l, &summary).await?,
        (true, false) => save_bookmarks(&st, &l, &summary).await?,
        (false, true) => {
            save_layout(&st, &l.settings, &l.layout, &l.hash_settings, &summary).await?
        }
        (false, false) => None,
    };
    respond(&st, true)
}
