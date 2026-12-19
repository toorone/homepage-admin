//! Files: custom CSS/JS and a locked raw view and editor of every YAML file.
//!
//! A YAML file's contents are never part of the page. They arrive only in the
//! editor fragment, fetched on request with `Cache-Control: no-store`, and the
//! textarea goes through the template escaper.

use super::{saved, AppError, AppState};
use crate::store::{ConfigFile, Hash, SaveError};
use askama::Template;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue};
use axum::response::{Html, IntoResponse, Response};
use axum_extra::extract::Form;
use serde::Deserialize;

fn render<T: Template>(t: &T) -> Result<String, AppError> {
    t.render().map_err(|e| AppError::Internal(e.to_string()))
}

fn file_of(name: &str) -> Result<ConfigFile, AppError> {
    ConfigFile::from_file_name(name).ok_or(AppError::NotFound)
}

fn io(e: std::io::Error) -> AppError {
    AppError::Internal(e.to_string())
}

fn purpose(f: ConfigFile) -> &'static str {
    match f {
        ConfigFile::CustomCss => "Styles added to your dashboard",
        ConfigFile::CustomJs => "Scripts added to your dashboard",
        ConfigFile::Kubernetes => "How Homepage connects to your Kubernetes cluster",
        ConfigFile::Proxmox => "How Homepage connects to your Proxmox hosts",
        _ => "Raw YAML",
    }
}

struct Row {
    name: &'static str,
    purpose: &'static str,
}

#[derive(Template)]
#[template(path = "files_index.html")]
struct IndexPage {
    files: Vec<Row>,
}

pub async fn index() -> Result<Html<String>, AppError> {
    let files = [
        ConfigFile::CustomCss,
        ConfigFile::CustomJs,
        ConfigFile::Kubernetes,
        ConfigFile::Proxmox,
        ConfigFile::Services,
        ConfigFile::Settings,
        ConfigFile::Bookmarks,
        ConfigFile::Widgets,
        ConfigFile::Docker,
    ]
    .into_iter()
    .map(|f| Row {
        name: f.file_name(),
        purpose: purpose(f),
    })
    .collect();
    Ok(Html(render(&IndexPage { files })?))
}

#[derive(Template)]
#[template(path = "_file_editor.html")]
struct Editor {
    file: &'static str,
    hash: String,
    content: String,
    code: &'static str,
    readonly: bool,
}

fn editor(st: &AppState, f: ConfigFile) -> Result<String, AppError> {
    let (content, hash) = st.store.load_raw(f).map_err(io)?;
    render(&Editor {
        file: f.file_name(),
        hash: hash.to_string(),
        content,
        code: if f.is_yaml() { "yaml" } else { f.file_name() },
        readonly: !st.store.is_utf8(f).map_err(io)?,
    })
}

#[derive(Template)]
#[template(path = "file_edit.html")]
struct EditPage {
    file: &'static str,
    purpose: &'static str,
    locked: bool,
    editor: String,
    docs_path: &'static str,
}

pub async fn page(
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, AppError> {
    let f = file_of(&name)?;
    let locked = f.is_yaml();
    let editor = if locked {
        String::new()
    } else {
        editor(&st, f)?
    };
    let html = render(&EditPage {
        file: f.file_name(),
        purpose: purpose(f),
        locked,
        editor,
        docs_path: super::docs::file(f.file_name()),
    })?;
    let mut resp = Html(html).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

pub async fn raw(
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, AppError> {
    let f = file_of(&name)?;
    let mut resp = Html(editor(&st, f)?).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[derive(Deserialize)]
pub struct SaveForm {
    hash: String,
    content: String,
}

fn lf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// What to write for a submitted `sent`, given the file as it is on disk.
///
/// Compared in LF space: if the submission equals the current text (allowing
/// for a missing final newline on disk), the current bytes are kept, so an
/// unedited save is byte-identical whatever the line endings. An edit is
/// written with LF, or with CRLF when the file is CRLF throughout. A final
/// newline is added (an empty file stays empty).
fn normalise(sent: &str, current: &str) -> String {
    let mut s = lf(sent);
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    let cur = lf(current);
    if s == cur {
        return current.to_string();
    }
    if !cur.is_empty() && !cur.ends_with('\n') && s.strip_suffix('\n') == Some(cur.as_str()) {
        return current.to_string();
    }
    let all_crlf = current.contains("\r\n") && !current.replace("\r\n", "").contains(['\r', '\n']);
    if all_crlf {
        s = s.replace('\n', "\r\n");
    }
    s
}

/// "line L, column C" out of a YAML error, without any of the file's text.
fn position(msg: &str) -> Option<(u64, u64)> {
    let num_after = |key: &str| -> Option<u64> {
        let rest = &msg[msg.find(key)? + key.len()..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    Some((num_after("line ")?, num_after("column ")?))
}

fn save_error(e: SaveError) -> AppError {
    match e {
        SaveError::Invalid(m) => AppError::Invalid(match position(&m) {
            Some((l, c)) => format!("Not valid YAML: line {l}, column {c}"),
            None => "Not valid YAML".to_string(),
        }),
        other => other.into(),
    }
}

pub async fn save(
    State(st): State<AppState>,
    Path(name): Path<String>,
    Form(form): Form<SaveForm>,
) -> Result<Response, AppError> {
    let f = file_of(&name)?;
    if !st.store.is_utf8(f).map_err(io)? {
        return Err(AppError::Invalid(
            "This file isn't UTF-8 text; edit it another way".into(),
        ));
    }
    let (current, cur_hash) = st.store.load_raw(f).map_err(io)?;
    let content = normalise(&form.content, &current);
    if content == current && cur_hash == Hash::parse(&form.hash) {
        return Ok(saved(editor(&st, f)?, "Saved"));
    }
    st.store
        .save_raw(
            f,
            &Hash::parse(&form.hash),
            content,
            &format!("Edited {} in Files", f.file_name()),
        )
        .await
        .map_err(save_error)?;
    Ok(saved(editor(&st, f)?, "Saved"))
}
