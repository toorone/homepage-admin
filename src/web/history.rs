//! Backup history: list, locked diff, restore.
//!
//! The backup page itself carries no file content. Content appears only in
//! the `/diff` fragment, which the page fetches on request, and every line of
//! it goes through the template escaper.

use super::{AppError, AppState};
use crate::store::{Change, ConfigFile, Hash};
use askama::Template;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue};
use axum::response::{Html, IntoResponse, Response};
use axum_extra::extract::Form;
use serde::Deserialize;
use similar::{ChangeTag, TextDiff};

fn render<T: Template>(t: &T) -> Result<Html<String>, AppError> {
    t.render()
        .map(Html)
        .map_err(|e| AppError::Internal(e.to_string()))
}

fn file_of(name: &str) -> Result<ConfigFile, AppError> {
    ConfigFile::from_file_name(name).ok_or(AppError::NotFound)
}

fn io(e: std::io::Error) -> AppError {
    AppError::Internal(e.to_string())
}

struct FileRow {
    name: &'static str,
    count: usize,
}

#[derive(Template)]
#[template(path = "history_index.html")]
struct IndexPage {
    files: Vec<FileRow>,
}

pub async fn index(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let mut files = Vec::new();
    for f in ConfigFile::ALL {
        let count = st.store.list_backups(f).map_err(io)?.len();
        files.push(FileRow {
            name: f.file_name(),
            count,
        });
    }
    render(&IndexPage { files })
}

struct BackupRow {
    id: String,
    size: u64,
    original: bool,
    /// What the change that made this backup did; `None` before the journal.
    summary: Option<String>,
    /// RFC 3339 time for `<time datetime>`; `None` for the original.
    iso: Option<String>,
    /// The same time as UTC text: the no-JS fallback.
    utc: String,
    button: &'static str,
    confirm: String,
    /// Other files the same change edited.
    also: Vec<&'static str>,
}

#[derive(Template)]
#[template(path = "history_file.html")]
struct FilePage {
    file: &'static str,
    hash: String,
    backups: Vec<BackupRow>,
}

/// The restore button's label and confirmation. `later` is how many newer
/// backups (changes) of the file there are; the original's own position counts
/// every timestamped backup, so it is passed as is. `keep` is the backup limit:
/// when that many are kept, older ones may have been pruned. `also` are the
/// other files the change edited.
fn restore_button(
    file: &str,
    original: bool,
    later: usize,
    keep: usize,
    also: &[&str],
) -> (&'static str, String) {
    if original {
        let n = match later {
            1 => "1 change".to_string(),
            n if n >= keep => format!("at least {n} changes"),
            n => format!("{n} changes"),
        };
        return (
            "Restore the original",
            format!(
                "Restore {file} to how it was before homepage-admin's first save? This undoes {n} to {file}. The current version is backed up first."
            ),
        );
    }
    let mut confirm = restore_confirm(file, later);
    if !also.is_empty() {
        confirm.push_str(&format!(
            " This change also edited {}: restore that file from its own History if you need it back too.",
            also.join(", ")
        ));
    }
    ("Restore to before this change", confirm)
}

/// The other files `c` edited besides `f`, in the order the change lists them.
fn other_files(c: Option<&Change>, f: ConfigFile) -> Vec<&'static str> {
    c.map(|c| {
        c.files
            .iter()
            .filter(|cf| cf.file != f)
            .map(|cf| cf.file.file_name())
            .collect()
    })
    .unwrap_or_default()
}

fn restore_confirm(file: &str, later: usize) -> String {
    let also = match later {
        0 => String::new(),
        1 => format!(" This also undoes 1 later change to {file}."),
        n => format!(" This also undoes {n} later changes to {file}."),
    };
    format!("Restore {file} to before this change?{also} The current version is backed up first.")
}

pub async fn file(
    State(st): State<AppState>,
    Path(file): Path<String>,
) -> Result<Html<String>, AppError> {
    let f = file_of(&file)?;
    let changes = st.store.changes();
    let change_of = |id: &str| {
        changes.iter().find(|c| {
            c.files
                .iter()
                .any(|cf| cf.file == f && cf.backup.as_deref() == Some(id))
        })
    };
    let keep = st.store.config().backup_keep;
    let backups = st
        .store
        .list_backups(f)
        .map_err(io)?
        .into_iter()
        .enumerate()
        .map(|(later, b)| {
            let change = if b.original { None } else { change_of(&b.id) };
            let also = other_files(change, f);
            let (button, confirm) = restore_button(f.file_name(), b.original, later, keep, &also);
            BackupRow {
                summary: change.map(|c| c.summary.clone()),
                iso: backup_iso(&b.id),
                utc: backup_date(&b.id),
                button,
                confirm,
                also,
                id: b.id,
                size: b.size,
                original: b.original,
            }
        })
        .collect();
    let (_, hash) = st.store.load_raw(f).map_err(io)?;
    render(&FilePage {
        file: f.file_name(),
        hash: hash.to_string(),
        backups,
    })
}

#[derive(Template)]
#[template(path = "history_backup.html")]
struct BackupPage {
    file: &'static str,
    id: String,
    original: bool,
    summary: Option<String>,
    iso: Option<String>,
    utc: String,
    button: &'static str,
    confirm: String,
    also: Vec<&'static str>,
    hash: String,
}

pub async fn backup(
    State(st): State<AppState>,
    Path((file, id)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let f = file_of(&file)?;
    st.store
        .read_backup(f, &id)
        .map_err(io)?
        .ok_or(AppError::NotFound)?;
    let (_, hash) = st.store.load_raw(f).map_err(io)?;
    let later = st
        .store
        .list_backups(f)
        .map_err(io)?
        .iter()
        .position(|b| b.id == id)
        .unwrap_or(0);
    let original = id == "original";
    let change = if original {
        None
    } else {
        st.store.change_for_backup(f, &id)
    };
    let also = other_files(change.as_ref(), f);
    let keep = st.store.config().backup_keep;
    let (button, confirm) = restore_button(f.file_name(), original, later, keep, &also);
    // No bfcache: the page may be left with revealed content after a back navigation.
    let mut resp = render(&BackupPage {
        file: f.file_name(),
        summary: change.map(|c| c.summary),
        also,
        iso: backup_iso(&id),
        utc: backup_date(&id),
        button,
        confirm,
        original,
        id,
        hash: hash.to_string(),
    })?
    .into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

struct DiffLine {
    class: &'static str,
    mark: &'static str,
    text: String,
}

#[derive(Template)]
#[template(path = "_diff.html")]
struct DiffFragment {
    lines: Vec<DiffLine>,
}

/// Unified diff, backup to current, three lines of context.
fn diff_lines(backup: &str, current: &str) -> Vec<DiffLine> {
    let diff = TextDiff::from_lines(backup, current);
    let mut out = Vec::new();
    for group in diff.grouped_ops(3) {
        let (first, last) = (group.first().unwrap(), group.last().unwrap());
        let old = first.old_range().start..last.old_range().end;
        let new = first.new_range().start..last.new_range().end;
        out.push(DiffLine {
            class: "hunk",
            mark: "",
            text: format!(
                "@@ -{},{} +{},{} @@",
                old.start + 1,
                old.len(),
                new.start + 1,
                new.len()
            ),
        });
        for op in &group {
            for change in diff.iter_changes(op) {
                let (class, mark) = match change.tag() {
                    ChangeTag::Delete => ("del", "-"),
                    ChangeTag::Insert => ("add", "+"),
                    ChangeTag::Equal => ("ctx", " "),
                };
                out.push(DiffLine {
                    class,
                    mark,
                    text: change.value().trim_end_matches(['\n', '\r']).to_string(),
                });
            }
        }
    }
    out
}

pub async fn diff(
    State(st): State<AppState>,
    Path((file, id)): Path<(String, String)>,
) -> Result<Response, AppError> {
    let f = file_of(&file)?;
    let old = st
        .store
        .read_backup(f, &id)
        .map_err(io)?
        .ok_or(AppError::NotFound)?;
    let (current, _) = st.store.load_raw(f).map_err(io)?;
    let html = render(&DiffFragment {
        lines: diff_lines(&old, &current),
    })?;
    let mut resp = html.into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

/// `Restored <file> to before: <summary>`, or the backup's date when it has no
/// journal entry, or "to the original".
fn restore_summary(st: &AppState, f: ConfigFile, id: &str) -> String {
    let file = f.file_name();
    if id == "original" {
        return format!("Restored {file} to the original");
    }
    match st.store.change_for_backup(f, id) {
        Some(c) => format!("Restored {file} to before: {}", c.summary),
        None => format!("Restored {file} to {}", backup_date(id)),
    }
}

/// `20261218T143946.354Z` (maybe with a `-2` suffix) → `2026-12-18T14:39:46.354Z`;
/// `None` for anything else, such as `original`.
fn backup_iso(id: &str) -> Option<String> {
    let b = id.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let ok = b.len() >= 20
        && digits(0..8)
        && b[8] == b'T'
        && digits(9..15)
        && b[15] == b'.'
        && digits(16..19)
        && b[19] == b'Z';
    ok.then(|| {
        format!(
            "{}-{}-{}T{}:{}:{}.{}Z",
            &id[0..4],
            &id[4..6],
            &id[6..8],
            &id[9..11],
            &id[11..13],
            &id[13..15],
            &id[16..19]
        )
    })
}

/// `20261218T143946.354Z` → `2026-12-18 14:39 UTC`; anything else as it is.
fn backup_date(id: &str) -> String {
    let b = id.as_bytes();
    if b.len() >= 13 && b[8] == b'T' && b[..8].iter().chain(&b[9..13]).all(u8::is_ascii_digit) {
        format!(
            "{}-{}-{} {}:{} UTC",
            &id[0..4],
            &id[4..6],
            &id[6..8],
            &id[9..11],
            &id[11..13]
        )
    } else {
        id.to_string()
    }
}

#[derive(Deserialize)]
pub struct RestoreForm {
    hash: String,
}

pub async fn restore(
    State(st): State<AppState>,
    Path((file, id)): Path<(String, String)>,
    Form(form): Form<RestoreForm>,
) -> Result<Response, AppError> {
    let f = file_of(&file)?;
    let content = st
        .store
        .read_backup_text(f, &id)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::InvalidData {
                AppError::Invalid(
                    "That backup isn't valid UTF-8 text, so it can't be restored.".into(),
                )
            } else {
                io(e)
            }
        })?
        .ok_or(AppError::NotFound)?;
    let (current, current_hash) = st.store.load_raw(f).map_err(io)?;
    if current == content && current_hash == Hash::parse(&form.hash) {
        // Nothing to restore: say so, and leave the page as it is.
        let mut resp = super::with_trigger(
            String::new(),
            serde_json::json!({"toast": {"kind": "ok", "msg": format!("{} already matches this version.", f.file_name())}}),
        );
        resp.headers_mut()
            .insert("HX-Reswap", HeaderValue::from_static("none"));
        return Ok(resp);
    }
    let summary = restore_summary(&st, f, &id);
    st.store
        .save_raw(f, &Hash::parse(&form.hash), content, &summary)
        .await?;
    let mut resp = Html(String::new()).into_response();
    let target = format!("/history/{}", f.file_name());
    resp.headers_mut().insert(
        "HX-Redirect",
        HeaderValue::from_str(&target).map_err(|e| AppError::Internal(e.to_string()))?,
    );
    Ok(resp)
}
