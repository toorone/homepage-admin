//! Board mutations: every route checks the posted hashes, applies one model
//! operation, saves through the `Store`, and returns the re-rendered board.

use super::board::{self, Loaded};
use super::{q, saved, AppError, AppState};
use crate::model::layout::Layout;
use crate::model::ops;
use crate::model::services::{Item, ItemPath, ServicesDoc};
use crate::store::{ConfigFile, Hash};
use crate::yaml::Value;
use axum::extract::State;
use axum::response::Response;
use axum_extra::extract::Form;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Hashes {
    pub(crate) hash_services: Option<String>,
    pub(crate) hash_settings: Option<String>,
}

/// Compare the posted hashes with the ones just loaded. A missing field counts as a mismatch.
pub(crate) fn check(h: &Hashes, l: &Loaded) -> Result<(), AppError> {
    let ok = h.hash_services.as_deref() == Some(l.hash_services.as_str())
        && h.hash_settings.as_deref() == Some(l.hash_settings.as_str());
    if ok {
        Ok(())
    } else {
        Err(AppError::Conflict(
            "The config changed since this page was loaded. Reload to continue.".into(),
        ))
    }
}

pub(crate) fn path(s: &str) -> Result<ItemPath, AppError> {
    ItemPath::parse(s).ok_or_else(|| AppError::Invalid(format!("bad path \"{s}\"")))
}

/// Save the services doc alone, journalled as `summary`. Returns the change id.
pub(crate) async fn save_services(
    st: &AppState,
    l: &Loaded,
    summary: &str,
) -> Result<Option<String>, AppError> {
    Ok(st
        .store
        .save_yaml(
            ConfigFile::Services,
            &l.hash_services,
            &l.doc.to_value(),
            summary,
        )
        .await?)
}

/// `settings` with its layout section replaced by `layout`.
pub(crate) fn with_layout(settings: &Value, layout: &Layout) -> Value {
    let mut out = settings.clone();
    layout.write_into(&mut out);
    out
}

/// Write the layout into `settings` and save `settings.yaml` alone.
pub(crate) async fn save_layout(
    st: &AppState,
    settings: &Value,
    layout: &Layout,
    hash_settings: &Hash,
    summary: &str,
) -> Result<Option<String>, AppError> {
    Ok(st
        .store
        .save_yaml(
            ConfigFile::Settings,
            hash_settings,
            &with_layout(settings, layout),
            summary,
        )
        .await?)
}

/// Save services and the layout section of settings together, as one change.
pub(crate) async fn save_both(
    st: &AppState,
    l: &Loaded,
    summary: &str,
) -> Result<Option<String>, AppError> {
    Ok(st
        .store
        .save_yaml_pair(
            (ConfigFile::Services, &l.hash_services, &l.doc.to_value()),
            (
                ConfigFile::Settings,
                &l.hash_settings,
                &with_layout(&l.settings, &l.layout),
            ),
            summary,
        )
        .await?)
}

/// What the item at `p` is called in a summary, and its name: a top-level
/// group, a subgroup or a service.
pub(crate) fn describe(doc: &ServicesDoc, p: &ItemPath) -> Option<(&'static str, String)> {
    match p.0.as_slice() {
        [] => None,
        [i] => doc.groups.get(*i).map(|g| ("group", g.name.clone())),
        _ => doc.item(p).map(|it| match it {
            Item::Service(s) => ("service", s.name.clone()),
            Item::Group(g) => ("subgroup", g.name.clone()),
        }),
    }
}

/// The name of the group at `p` (top-level or nested), if there is one.
pub(crate) fn group_name(doc: &ServicesDoc, p: &ItemPath) -> Option<String> {
    match describe(doc, p)? {
        ("group" | "subgroup", n) => Some(n),
        _ => None,
    }
}

fn parent(p: &ItemPath) -> ItemPath {
    ItemPath(p.0[..p.0.len().saturating_sub(1)].to_vec())
}

pub(crate) fn respond(st: &AppState) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    l.discovered = st.discovered.peek(&l.doc);
    Ok(saved(board::render_board(&l, &st.store)?, "Saved"))
}

/// Like [`respond`], and tell the page to close the edit panel.
pub(crate) fn respond_close(st: &AppState) -> Result<Response, AppError> {
    respond_with(st, true, None)
}

/// The re-rendered board, optionally closing the panel and naming the tab to show.
pub(crate) fn respond_with(
    st: &AppState,
    close: bool,
    active_tab: Option<&str>,
) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    l.discovered = st.discovered.peek(&l.doc);
    Ok(super::saved_with(
        board::render_board(&l, &st.store)?,
        "Saved",
        close,
        active_tab,
    ))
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
    let mut l = board::load(&st.store)?;
    check(&f.h, &l)?;
    let from = path(&f.from)?;
    let to_parent = path(&f.to_parent)?;
    let idx: usize = f
        .to_index
        .parse()
        .map_err(|_| AppError::Invalid("bad index".into()))?;
    let (what, name) = describe(&l.doc, &from).ok_or(AppError::NotFound)?;
    let summary = if parent(&from) == to_parent {
        format!("Moved {what} {}", q(&name))
    } else {
        match group_name(&l.doc, &to_parent) {
            Some(dest) => format!("Moved {what} {} to {}", q(&name), q(&dest)),
            None => format!("Moved {what} {} to the top level", q(&name)),
        }
    };
    ops::move_item(&mut l.doc, &from, &to_parent, idx)?;
    save_services(&st, &l, &summary).await?;
    respond(&st)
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
    let mut l = board::load(&st.store)?;
    check(&f.h, &l)?;
    ops::reorder_groups(&mut l.doc, &mut l.layout, &f.order)?;
    save_both(&st, &l, "Reordered groups").await?;
    respond(&st)
}

#[derive(Deserialize)]
pub struct TabForm {
    path: String,
    #[serde(default)]
    tab: String,
    #[serde(flatten)]
    h: Hashes,
}

pub async fn set_tab(
    State(st): State<AppState>,
    Form(f): Form<TabForm>,
) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    check(&f.h, &l)?;
    let p = path(&f.path)?;
    if p.0.len() != 1 {
        return Err(AppError::Invalid(
            "only top-level groups can have a tab".into(),
        ));
    }
    let name = l
        .doc
        .groups
        .get(p.0[0])
        .ok_or(AppError::NotFound)?
        .name
        .clone();
    let current = l.layout.tab(&name);
    let tab = f.tab.trim();
    if tab.is_empty() {
        if let Some(old) = current {
            l.layout.set_tab(&name, None);
            let summary = format!("Removed group {} from tab {}", q(&name), q(&old));
            save_layout(&st, &l.settings, &l.layout, &l.hash_settings, &summary).await?;
        }
    } else if current.as_deref() != Some(tab) {
        let tab = l
            .layout
            .check_tab_name(tab, current.as_deref())
            .map_err(AppError::Invalid)?;
        let summary = format!("Moved group {} to tab {}", q(&name), q(&tab));
        l.layout.set_tab(&name, Some(tab));
        save_layout(&st, &l.settings, &l.layout, &l.hash_settings, &summary).await?;
    }
    respond(&st)
}

#[derive(Deserialize)]
pub struct NewForm {
    parent: String,
    name: String,
    #[serde(flatten)]
    h: Hashes,
}

pub async fn new_service(
    State(st): State<AppState>,
    Form(f): Form<NewForm>,
) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    check(&f.h, &l)?;
    let parent = path(&f.parent)?;
    let name = f.name.trim();
    let summary = format!(
        "Added service {} to {}",
        q(name),
        q(&group_name(&l.doc, &parent).unwrap_or_default())
    );
    ops::add_service(&mut l.doc, &parent, name)?;
    save_services(&st, &l, &summary).await?;
    respond(&st)
}

pub async fn new_group(
    State(st): State<AppState>,
    Form(f): Form<NewForm>,
) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    check(&f.h, &l)?;
    let parent = path(&f.parent)?;
    let name = f.name.trim();
    let summary = match group_name(&l.doc, &parent) {
        Some(g) => format!("Added subgroup {} to {}", q(name), q(&g)),
        None => format!("Added group {}", q(name)),
    };
    ops::add_group(&mut l.doc, &parent, name)?;
    save_services(&st, &l, &summary).await?;
    respond(&st)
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
    let mut l = board::load(&st.store)?;
    check(&f.h, &l)?;
    let p = path(&f.path)?;
    let (what, name) = describe(&l.doc, &p).ok_or(AppError::NotFound)?;
    let summary = match group_name(&l.doc, &parent(&p)) {
        Some(g) => format!("Deleted {what} {} from {}", q(&name), q(&g)),
        None => format!("Deleted {what} {}", q(&name)),
    };
    // A top-level group's layout entry goes with it, unless a bookmark group of
    // the same name still uses it. bookmarks.yaml is read only when there is an
    // entry to keep or drop; if it can't be read, nothing is deleted.
    let shared = match p.0.as_slice() {
        [i] => match l.doc.groups.get(*i) {
            Some(g) if l.layout.get(&g.name).is_some() => {
                super::tabs::shared_names(&st.store, "services")?.contains(&g.name)
            }
            _ => false,
        },
        _ => false,
    };
    // Take the layout out so `delete_item` can borrow doc and layout separately.
    let mut layout = l.layout.clone();
    ops::delete_item(&mut l.doc, &mut layout, &p)?;
    let id = if p.0.len() == 1 && !shared {
        l.layout = layout;
        save_both(&st, &l, &summary).await?
    } else {
        save_services(&st, &l, &summary).await?
    };
    let msg = format!("Deleted {what} {}", q(&name));
    super::undo::respond_deleted(&st, "services", &msg, id)
}

pub async fn duplicate(
    State(st): State<AppState>,
    Form(f): Form<PathForm>,
) -> Result<Response, AppError> {
    let mut l = board::load(&st.store)?;
    check(&f.h, &l)?;
    let p = path(&f.path)?;
    let name = match l.doc.item(&p) {
        Some(Item::Service(s)) => s.name.clone(),
        _ => return Err(AppError::NotFound),
    };
    ops::duplicate_service(&mut l.doc, &p)?;
    save_services(&st, &l, &format!("Duplicated service {}", q(&name))).await?;
    respond(&st)
}
