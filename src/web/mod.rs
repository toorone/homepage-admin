//! The axum application: shell, write guard, pages.

pub mod assets;
pub mod board;
pub mod bookmarks;
pub mod discovered;
pub mod docker;
pub mod docs;
pub mod error;
pub mod escape;
pub mod files;
pub mod form;
pub mod guard;
pub mod history;
pub mod icons;
pub mod mutations;
pub mod panels;
pub mod settings;
pub mod tabs;
pub mod undo;
pub mod widgets;

use crate::store::Store;
use askama::Template;
use axum::extract::State;
use axum::http::{header, HeaderValue};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use std::sync::Arc;

pub use error::AppError;
pub use undo::UNDO_NOTE;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub discovered: Arc<discovered::Cache>,
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/", get(|| async { Redirect::to("/services") }))
        .route("/healthz", get(healthz))
        .route("/services", get(services_page))
        .route("/services/board", get(board_fragment))
        .route("/services/move", post(mutations::move_item))
        .route("/groups/reorder", post(mutations::reorder))
        .route("/groups/tab", post(mutations::set_tab))
        .route("/services/new", post(mutations::new_service))
        .route("/groups/new", post(mutations::new_group))
        .route("/items/delete", post(mutations::delete))
        .route("/services/duplicate", post(mutations::duplicate))
        .route("/services/edit", get(panels::service_panel))
        .route("/services/save", post(panels::save_service))
        .route(
            "/groups/settings",
            get(panels::group_panel).post(panels::save_group),
        )
        .route("/bookmarks", get(bookmarks::page))
        .route("/bookmarks/board", get(bookmarks::board_fragment))
        .route("/bookmarks/move", post(bookmarks::move_item))
        .route("/bookmarks/groups/reorder", post(bookmarks::reorder))
        .route("/bookmarks/new", post(bookmarks::new_bookmark))
        .route("/bookmarks/groups/new", post(bookmarks::new_group))
        .route("/bookmarks/delete", post(bookmarks::delete))
        .route("/bookmarks/duplicate", post(bookmarks::duplicate))
        .route(
            "/bookmarks/edit",
            get(bookmarks::bookmark_panel).post(bookmarks::save_bookmark),
        )
        .route(
            "/bookmarks/groups/edit",
            get(bookmarks::group_panel).post(bookmarks::save_group),
        )
        .route("/bookmarks/groups/tab", post(bookmarks::set_tab))
        .route("/tabs/new", get(tabs::new_panel).post(tabs::new_tab))
        .route(
            "/tabs/rename",
            get(tabs::rename_panel).post(tabs::rename_tab),
        )
        .route("/tabs/delete", post(tabs::delete_tab))
        .route("/tabs/reorder", post(tabs::reorder_tabs))
        .route("/widgets", get(widgets::page))
        .route("/widgets/list", get(widgets::list_fragment))
        .route("/widgets/move", post(widgets::move_item))
        .route("/widgets/new", post(widgets::new_widget))
        .route("/widgets/add", get(widgets::add_panel))
        .route("/widgets/duplicate", post(widgets::duplicate))
        .route("/widgets/delete", post(widgets::delete))
        .route(
            "/widgets/edit",
            get(widgets::edit_panel).post(widgets::save_widget),
        )
        .route("/settings", get(settings::page).post(settings::save))
        .route("/docker", get(docker::page))
        .route("/docker/list", get(docker::list_fragment))
        .route("/docker/new", post(docker::new_connection))
        .route("/docker/add", get(docker::add_panel))
        .route("/docker/delete", post(docker::delete))
        .route(
            "/docker/edit",
            get(docker::edit_panel).post(docker::save_connection),
        )
        .route("/files", get(files::index))
        .route("/files/{name}", get(files::page).post(files::save))
        .route("/files/{name}/raw", get(files::raw))
        .route("/history", get(history::index))
        .route("/history/{file}", get(history::file))
        .route("/history/{file}/{id}", get(history::backup))
        .route("/history/{file}/{id}/diff", get(history::diff))
        .route("/history/{file}/{id}/restore", post(history::restore))
        .route("/undo", post(undo::undo))
        .route("/assets/{name}", get(assets::serve))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            with_page_context,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            guard::guard,
        ))
        // Outermost, so it covers every route, assets and the fallback.
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            guard::host_guard,
        ))
        .layer(axum::middleware::from_fn(guard::no_framing))
        .with_state(state)
}

tokio::task_local! {
    /// The dashboard's address (`HOMEPAGE_URL`) for the request being handled.
    static DASHBOARD_URL: Option<String>;
    /// The scheme and palette from `settings.yaml` for the request being handled.
    static THEME: Theme;
}

/// Homepage's palettes (`settings.color`), as in its `src/styles/theme.css`.
/// (`orange` is in that file though not in Homepage's colour toggle.)
pub const PALETTES: [&str; 23] = [
    "slate", "gray", "zinc", "neutral", "stone", "orange", "amber", "yellow", "lime", "green",
    "emerald", "teal", "cyan", "sky", "blue", "indigo", "violet", "purple", "fuchsia", "pink",
    "rose", "red", "white",
];

/// How every full page is drawn: Homepage's own `theme` and `color`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    /// `dark` or `light`.
    pub scheme: &'static str,
    /// One of [`PALETTES`].
    pub palette: &'static str,
    /// True when `settings.theme` decides the scheme (no toggle in the top bar).
    pub locked: bool,
}

impl Default for Theme {
    /// Homepage's defaults: dark, slate, and a toggle.
    fn default() -> Self {
        Theme {
            scheme: "dark",
            palette: "slate",
            locked: false,
        }
    }
}

impl Theme {
    /// The theme for a parsed `settings.yaml`. A missing or unknown `color` is
    /// slate; a `theme` other than `dark`/`light` counts as unset. `white` is
    /// Homepage's light-only palette, so it is always light.
    pub fn of(settings: &crate::yaml::Value) -> Theme {
        let mut t = Theme::default();
        let Some(m) = settings.as_mapping() else {
            return t;
        };
        let s = |k: &str| match m.get(k) {
            Some(crate::yaml::Value::String(v)) => Some(v.as_str()),
            _ => None,
        };
        if let Some(c) = s("color").and_then(|c| PALETTES.iter().find(|p| **p == c)) {
            t.palette = c;
        }
        match s("theme") {
            Some("dark") => (t.scheme, t.locked) = ("dark", true),
            Some("light") => (t.scheme, t.locked) = ("light", true),
            _ => {}
        }
        if t.palette == "white" {
            (t.scheme, t.locked) = ("light", true);
        }
        t
    }

    /// The theme from the store's `settings.yaml`; defaults when it can't be read.
    pub fn load(store: &Store) -> Theme {
        store
            .load_yaml(crate::store::ConfigFile::Settings)
            .map(|(v, _)| Theme::of(&v))
            .unwrap_or_default()
    }
}

/// Makes `HOMEPAGE_URL` and the theme available to every page's shell (see
/// [`dashboard_url`] and [`theme`]), error pages included, without each page
/// carrying them.
async fn with_page_context(
    State(st): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let url = st.store.config().homepage_url.clone();
    let path = req.uri().path();
    // Assets, the healthcheck and htmx partials never render the shell: skip
    // reading settings. htmx's history-restore miss does want the full page.
    let h = req.headers();
    let partial = h.get("HX-Request").is_some_and(|v| v == "true")
        && h.get("HX-History-Restore-Request")
            .is_none_or(|v| v != "true");
    let theme = if partial || path.starts_with("/assets/") || path == "/healthz" {
        Theme::default()
    } else {
        Theme::load(&st.store)
    };
    DASHBOARD_URL
        .scope(url, THEME.scope(theme, next.run(req)))
        .await
}

/// The "Open dashboard" address for the top bar; `None` when unset or outside a request.
pub fn dashboard_url() -> Option<String> {
    DASHBOARD_URL.try_with(|u| u.clone()).ok().flatten()
}

/// The page's theme; the default outside a request.
pub fn theme() -> Theme {
    THEME.try_with(|t| t.clone()).unwrap_or_default()
}

/// Liveness for the container healthcheck: no files, no state.
async fn healthz() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], "ok")
}

/// A name in curly quotes, for change summaries and messages: `“Plex”`.
pub(crate) fn q(name: &str) -> String {
    format!("\u{201c}{name}\u{201d}")
}

/// A 200 response carrying an "ok" toast in `HX-Trigger`.
pub fn saved(html: String, msg: &str) -> Response {
    saved_with(html, msg, false, None)
}

/// Like [`saved`], with `closePanel` so the page empties the edit panel.
pub fn saved_close(html: String, msg: &str) -> Response {
    saved_with(html, msg, true, None)
}

/// Like [`saved`]; `active_tab` names the tab the page should show after the swap.
pub(crate) fn saved_with(
    html: String,
    msg: &str,
    close_panel: bool,
    active_tab: Option<&str>,
) -> Response {
    let mut t = serde_json::json!({"toast": {"kind": "ok", "msg": msg}});
    if close_panel {
        t["closePanel"] = serde_json::Value::Bool(true);
    }
    if let Some(tab) = active_tab {
        t["activeTab"] = serde_json::Value::String(tab.to_string());
    }
    with_trigger(html, t)
}

/// A 200, not cacheable, with `trigger` (the events to fire) in `HX-Trigger`.
pub(crate) fn with_trigger(html: String, trigger: serde_json::Value) -> Response {
    let trig = trigger.to_string();
    let mut resp = Html(html).into_response();
    if let Ok(v) = HeaderValue::from_str(&ascii_json(&trig)) {
        resp.headers_mut().insert("HX-Trigger", v);
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// Escape non-ASCII as `\uXXXX` so the JSON is a valid header value.
pub(crate) fn ascii_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() && !c.is_ascii_control() {
            out.push(c);
        } else {
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

#[derive(Template)]
#[template(path = "services.html")]
struct ServicesPage {
    board: String,
}

async fn services_page(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let mut loaded = board::load(&st.store)?;
    // Render from what is cached; a stale or empty cache refreshes in the background.
    loaded.discovered = st.discovered.peek(&loaded.doc);
    st.discovered.refresh_if_stale();
    let board = board::render_board(&loaded, &st.store)?;
    let page = ServicesPage { board };
    Ok(Html(
        page.render()
            .map_err(|e| AppError::Internal(e.to_string()))?,
    ))
}

async fn board_fragment(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let mut loaded = board::load(&st.store)?;
    loaded.discovered = st.discovered.peek(&loaded.doc);
    Ok(Html(board::render_board(&loaded, &st.store)?))
}
