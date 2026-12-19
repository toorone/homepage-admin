//! Tab endpoints shared by the Services and Bookmarks boards. They write
//! `settings.yaml` only (the layout section), check only `hash_settings`,
//! and answer with the board that asked.

use super::form::render;
use super::mutations::{
    respond as respond_services, respond_close as close_services, respond_with, save_layout,
};
use super::{board, bookmarks, q, AppError, AppState};
use crate::model::bookmarks::bm_effective_order;
use crate::model::bookmarks::BookmarksDoc;
use crate::model::layout::Layout;
use crate::model::ops::effective_group_order;
use crate::model::services::ServicesDoc;
use crate::store::{ConfigFile, Hash, Store};
use crate::yaml::Value;
use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, Response};
use axum_extra::extract::Form;
use serde::Deserialize;

/// One tab button on a board's tab bar, with what its actions need.
pub struct TabView {
    pub name: String,
    /// This board's top-level groups on the tab.
    pub count: usize,
    /// Tooltip for a tab with no groups on this board, else "".
    pub title: String,
    /// Accessible name: the tab and how many of this board's groups are on it.
    pub aria: String,
    pub rename_url: String,
    /// `hx-vals` JSON for the delete button.
    pub vals: String,
    pub confirm: String,
    /// The styled dialog's body: what goes, what follows, and that it can be undone.
    pub body: String,
}

/// `encodeURIComponent`.
fn encode_component(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Top-level group names of the other board, read only to draw a tab bar.
/// `None` when that file can't be read or isn't the shape we expect.
pub fn other_groups(store: &Store, board: &str) -> Option<Vec<String>> {
    if board == "services" {
        let (v, _) = store.load_yaml(ConfigFile::Bookmarks).ok()?;
        let d = BookmarksDoc::from_value(&v).ok()?;
        Some(d.groups.into_iter().map(|g| g.name).collect())
    } else {
        let (v, _) = store.load_yaml(ConfigFile::Services).ok()?;
        let d = ServicesDoc::from_value(&v).ok()?;
        Some(d.groups.into_iter().map(|g| g.name).collect())
    }
}

/// The other board's top-level group names, for a change that must not break
/// a layout entry the two boards share. Fails closed with a message saying
/// which file couldn't be read and how to fix it.
pub(crate) fn shared_names(store: &Store, board: &str) -> Result<Vec<String>, AppError> {
    other_groups(store, board).ok_or_else(|| {
        let (file, what) = if board == "services" {
            ("bookmarks.yaml", "bookmark group")
        } else {
            ("services.yaml", "service group")
        };
        AppError::Invalid(format!(
            "Couldn't read {file} to check for a {what} with the same name. Fix {file} in Files, then try again."
        ))
    })
}

/// The tab bar of `board` ("services" or "bookmarks"): every tab Homepage
/// lists, in its order. `groups` are this board's top-level group names;
/// the other board's are read from its file (`store`) for tooltips and the
/// delete confirmation, and are ignored when that file can't be read.
pub fn tab_bar(layout: &Layout, board: &str, groups: &[String], store: &Store) -> Vec<TabView> {
    let other = other_groups(store, board);
    let other_label = if board == "services" {
        "Bookmarks"
    } else {
        "Services"
    };
    layout
        .tabs()
        .into_iter()
        .map(|t| {
            let users = layout.tab_users(&t);
            let count = groups.iter().filter(|g| users.contains(g)).count();
            // Users that only the other board has (a shared name is counted above).
            let elsewhere = other.as_ref().map_or(0, |o| {
                users
                    .iter()
                    .filter(|u| o.contains(u) && !groups.contains(u))
                    .count()
            });
            let title = if count > 0 {
                String::new()
            } else if other.is_none() {
                "No group on this board uses it".to_string()
            } else if elsewhere > 0 {
                format!("Used on the {other_label} board")
            } else {
                "Not used by any group on this board".to_string()
            };
            let plural = |n: usize| if n == 1 { "" } else { "s" };
            let mut confirm = format!(
                "Delete the tab \u{201c}{t}\u{201d}? Its {count} group{} will show on every tab.",
                plural(count)
            );
            let mut body = format!(
                "The \u{201c}{t}\u{201d} tab will be removed. Its {count} group{} will show on every tab.",
                plural(count)
            );
            if elsewhere > 0 {
                let more = format!(" {elsewhere} more on the {other_label} board.");
                confirm.push_str(&more);
                body.push_str(&more);
            }
            // A tab delete answers with an Undo toast, like every delete.
            body.push_str(super::undo::UNDO_NOTE);
            TabView {
                aria: format!("{t}, {count} group{}", plural(count)),
                rename_url: format!("/tabs/rename?board={board}&name={}", encode_component(&t)),
                vals: serde_json::json!({ "board": board, "name": t }).to_string(),
                confirm,
                body,
                count,
                title,
                name: t,
            }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Board {
    Services,
    Bookmarks,
}

impl Board {
    fn parse(s: &str) -> Result<Board, AppError> {
        match s {
            "services" => Ok(Board::Services),
            "bookmarks" => Ok(Board::Bookmarks),
            _ => Err(AppError::Invalid(format!(
                "There is no board called \u{201c}{s}\u{201d}. Reload and try again."
            ))),
        }
    }
}

/// What every tab endpoint needs from the board it was asked about.
struct Ctx {
    settings: Value,
    layout: Layout,
    hash: Hash,
    /// Top-level group names of the board, in board order.
    groups: Vec<String>,
}

fn load_ctx(st: &AppState, b: Board) -> Result<Ctx, AppError> {
    Ok(match b {
        Board::Services => {
            let l = board::load(&st.store)?;
            Ctx {
                groups: effective_group_order(&l.doc, &l.layout)
                    .into_iter()
                    .map(|i| l.doc.groups[i].name.clone())
                    .collect(),
                settings: l.settings,
                layout: l.layout,
                hash: l.hash_settings,
            }
        }
        Board::Bookmarks => {
            let l = bookmarks::load(&st.store)?;
            Ctx {
                groups: bm_effective_order(&l.doc, &l.layout)
                    .into_iter()
                    .map(|i| l.doc.groups[i].name.clone())
                    .collect(),
                settings: l.settings,
                layout: l.layout,
                hash: l.hash_settings,
            }
        }
    })
}

fn check(ctx: &Ctx, posted: &Option<String>) -> Result<(), AppError> {
    if posted.as_deref() == Some(ctx.hash.as_str()) {
        Ok(())
    } else {
        Err(AppError::Conflict(
            "The config changed since this page was loaded. Reload to continue.".into(),
        ))
    }
}

fn respond(st: &AppState, b: Board, close: bool) -> Result<Response, AppError> {
    match (b, close) {
        (Board::Services, false) => respond_services(st),
        (Board::Services, true) => close_services(st),
        (Board::Bookmarks, c) => bookmarks::respond(st, c),
    }
}

/// Close the panel and keep the page on `tab` (a tab just made or renamed).
fn respond_on_tab(st: &AppState, b: Board, tab: &str) -> Result<Response, AppError> {
    match b {
        Board::Services => respond_with(st, true, Some(tab)),
        Board::Bookmarks => bookmarks::respond_tab(st, true, tab),
    }
}

async fn save(st: &AppState, ctx: &Ctx, summary: &str) -> Result<Option<String>, AppError> {
    save_layout(st, &ctx.settings, &ctx.layout, &ctx.hash, summary).await
}

#[derive(Deserialize)]
pub struct PanelQuery {
    board: String,
    #[serde(default)]
    name: String,
}

#[derive(Template)]
#[template(path = "_tab_new_panel.html")]
struct NewPanel {
    board: String,
    hash_settings: String,
    /// This board's top-level groups, the tab each is on now ("" for none),
    /// and whether a group of the other board shares its layout entry (the
    /// note is shown on the Bookmarks board only).
    groups: Vec<(String, String, bool)>,
}

pub async fn new_panel(
    State(st): State<AppState>,
    Query(q): Query<PanelQuery>,
) -> Result<Html<String>, AppError> {
    let b = Board::parse(&q.board)?;
    let ctx = load_ctx(&st, b)?;
    // Best effort, as in the bookmark group panel: no note if services.yaml can't be read.
    let services = match b {
        Board::Bookmarks => other_groups(&st.store, "bookmarks").unwrap_or_default(),
        Board::Services => Vec::new(),
    };
    Ok(Html(render(&NewPanel {
        board: q.board,
        hash_settings: ctx.hash.to_string(),
        groups: ctx
            .groups
            .iter()
            .map(|g| {
                (
                    g.clone(),
                    ctx.layout.tab(g).unwrap_or_default(),
                    services.contains(g),
                )
            })
            .collect(),
    })?))
}

#[derive(Template)]
#[template(path = "_tab_rename_panel.html")]
struct RenamePanel {
    board: String,
    hash_settings: String,
    name: String,
}

pub async fn rename_panel(
    State(st): State<AppState>,
    Query(q): Query<PanelQuery>,
) -> Result<Html<String>, AppError> {
    let b = Board::parse(&q.board)?;
    let ctx = load_ctx(&st, b)?;
    if !ctx.layout.tabs().contains(&q.name) {
        return Err(AppError::NotFound);
    }
    Ok(Html(render(&RenamePanel {
        board: q.board,
        hash_settings: ctx.hash.to_string(),
        name: q.name,
    })?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NewForm {
    board: String,
    name: String,
    groups: Vec<String>,
    hash_settings: Option<String>,
}

pub async fn new_tab(
    State(st): State<AppState>,
    Form(f): Form<NewForm>,
) -> Result<Response, AppError> {
    let b = Board::parse(&f.board)?;
    let mut ctx = load_ctx(&st, b)?;
    check(&ctx, &f.hash_settings)?;
    let name = ctx
        .layout
        .check_tab_name(&f.name, None)
        .map_err(AppError::Invalid)?;
    if f.groups.is_empty() {
        return Err(AppError::Invalid(
            "Pick at least one group. Homepage only shows a tab that has a group on it.".into(),
        ));
    }
    if let Some(g) = f.groups.iter().find(|g| !ctx.groups.contains(g)) {
        return Err(AppError::Invalid(format!(
            "There is no group called \u{201c}{g}\u{201d} on this board. Reload and try again."
        )));
    }
    for g in &f.groups {
        ctx.layout.set_tab(g, Some(name.clone()));
    }
    save(&st, &ctx, &format!("Created tab {}", q(&name))).await?;
    respond_on_tab(&st, b, &name)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct RenameForm {
    board: String,
    from: String,
    to: String,
    hash_settings: Option<String>,
}

pub async fn rename_tab(
    State(st): State<AppState>,
    Form(f): Form<RenameForm>,
) -> Result<Response, AppError> {
    let b = Board::parse(&f.board)?;
    let mut ctx = load_ctx(&st, b)?;
    check(&ctx, &f.hash_settings)?;
    if !ctx.layout.tabs().contains(&f.from) {
        return Err(AppError::Invalid(format!(
            "There is no tab called \u{201c}{}\u{201d}. Reload and try again.",
            f.from
        )));
    }
    let to = ctx
        .layout
        .check_tab_name(&f.to, Some(&f.from))
        .map_err(AppError::Invalid)?;
    if to != f.from {
        ctx.layout.rename_tab(&f.from, &to);
        save(
            &st,
            &ctx,
            &format!("Renamed tab {} to {}", q(&f.from), q(&to)),
        )
        .await?;
    }
    respond_on_tab(&st, b, &to)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct DeleteForm {
    board: String,
    name: String,
    hash_settings: Option<String>,
}

pub async fn delete_tab(
    State(st): State<AppState>,
    Form(f): Form<DeleteForm>,
) -> Result<Response, AppError> {
    let b = Board::parse(&f.board)?;
    let mut ctx = load_ctx(&st, b)?;
    check(&ctx, &f.hash_settings)?;
    if !ctx.layout.tabs().contains(&f.name) {
        return Err(AppError::Invalid(format!(
            "There is no tab called \u{201c}{}\u{201d}. Reload and try again.",
            f.name
        )));
    }
    let users = ctx.layout.tab_users(&f.name);
    ctx.layout.clear_tab(&f.name);
    // Bookmark groups that were only on the layout for this tab go back to the bookmarks.
    let services = other_groups(&st.store, "bookmarks");
    for u in &users {
        super::bookmarks::give_back(&mut ctx.layout, u, services.as_deref());
    }
    let summary = format!("Deleted tab {}", q(&f.name));
    let id = save(&st, &ctx, &summary).await?;
    let board = match b {
        Board::Services => "services",
        Board::Bookmarks => "bookmarks",
    };
    super::undo::respond_deleted(&st, board, &summary, id)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ReorderForm {
    board: String,
    order: Vec<String>,
    hash_settings: Option<String>,
}

pub async fn reorder_tabs(
    State(st): State<AppState>,
    Form(f): Form<ReorderForm>,
) -> Result<Response, AppError> {
    let b = Board::parse(&f.board)?;
    let mut ctx = load_ctx(&st, b)?;
    check(&ctx, &f.hash_settings)?;
    ctx.layout
        .reorder_tabs(&f.order)
        .map_err(|e| AppError::Invalid(e.to_string()))?;
    save(&st, &ctx, "Reordered tabs").await?;
    respond(&st, b, false)
}
