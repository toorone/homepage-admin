//! Undo after a delete: the toast's Undo button posts the change id here.

use super::{board, bookmarks, docker, widgets, AppError, AppState};
use crate::store::UndoError;
use axum::extract::State;
use axum::http::{header, HeaderValue};
use axum::response::{Html, IntoResponse, Response};
use axum_extra::extract::Form;
use serde::Deserialize;

/// Said in every delete dialog: each delete answers with an Undo toast
/// ([`deleted`]), which stays about ten seconds.
pub const UNDO_NOTE: &str = " You can undo it for a few seconds afterwards.";

/// The re-rendered board (or list) named by `board`, or `None` for any other page.
pub(crate) fn board_html(st: &AppState, board: &str) -> Result<Option<String>, AppError> {
    Ok(Some(match board {
        "services" => {
            let mut l = board::load(&st.store)?;
            l.discovered = st.discovered.peek(&l.doc);
            board::render_board(&l, &st.store)?
        }
        "bookmarks" => bookmarks::render_board(&bookmarks::load(&st.store)?, &st.store)?,
        "widgets" => widgets::render_list(&widgets::load(&st.store)?)?,
        "docker" => docker::render_list(&docker::load(&st.store)?)?,
        _ => return Ok(None),
    }))
}

/// A delete's response: `html` with a toast offering Undo of change `undo`
/// (no Undo when the change wasn't journalled).
pub(crate) fn deleted(html: String, msg: &str, undo: Option<String>, board: &str) -> Response {
    let mut t = serde_json::json!({"kind": "ok", "msg": msg});
    if let Some(id) = undo {
        t["undo"] = serde_json::Value::String(id);
        t["board"] = serde_json::Value::String(board.to_string());
    }
    super::with_trigger(html, serde_json::json!({ "toast": t }))
}

/// [`deleted`] for the board named `board`.
pub(crate) fn respond_deleted(
    st: &AppState,
    board: &str,
    msg: &str,
    undo: Option<String>,
) -> Result<Response, AppError> {
    let html = board_html(st, board)?.unwrap_or_default();
    Ok(deleted(html, msg, undo, board))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct UndoForm {
    change: String,
    board: String,
}

pub async fn undo(
    State(st): State<AppState>,
    Form(f): Form<UndoForm>,
) -> Result<Response, AppError> {
    let (change, _) = st.store.undo(&f.change).await.map_err(|e| match e {
        e @ UndoError::Io(_) => AppError::Internal(e.to_string()),
        e => AppError::Conflict(e.to_string()),
    })?;
    let msg = format!("Undid: {}", change.summary);
    match board_html(&st, &f.board)? {
        Some(html) => {
            // Undoing a tab delete brings the tab back: show it.
            let tab = change
                .summary
                .strip_prefix("Deleted tab \u{201c}")
                .and_then(|r| r.strip_suffix('\u{201d}'));
            Ok(super::saved_with(html, &msg, false, tab))
        }
        None => {
            // Not a board page: reload it to show the restored config.
            let mut resp = Html(String::new()).into_response();
            resp.headers_mut()
                .insert("HX-Refresh", HeaderValue::from_static("true"));
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            Ok(resp)
        }
    }
}
