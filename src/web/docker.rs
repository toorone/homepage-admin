//! The Docker screen: a list of `docker.yaml` connections and the editor
//! drawer for one connection.
//!
//! Homepage reads `name -> {socket | host [+ port, protocol], swarm, tls,
//! headers}` (v2.10.0, `src/utils/config/docker.js`): `socket` wins over
//! `host`, `tls` holds `caFile`, `certFile` and `keyFile` paths, `headers` is
//! passed through. Order does not matter to Homepage, but is kept.

use super::bookmarks::load_one;
use super::form::{
    apply_rows, is_structured, key, kv_rows_of, render, render_kv, rows, set_choice, set_number,
    set_text, set_tri, text, text_field, tri, TextField,
};
use super::{q, saved, saved_close, AppError, AppState};
use crate::kv;
use crate::store::{ConfigFile, Hash, Store};
use crate::yaml::{Mapping, Value};
use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, Response};
use axum_extra::extract::Form;
use serde::Deserialize;

/// Keys with their own input; extra rows may not name them.
const KNOWN: [&str; 5] = ["host", "port", "socket", "protocol", "swarm"];
const PROTOCOLS: [&str; 2] = ["http", "https"];
const DEFAULT_SOCKET: &str = "/var/run/docker.sock";

pub struct DLoaded {
    root: Mapping,
    pub hash_docker: Hash,
}

pub fn load(store: &Store) -> Result<DLoaded, AppError> {
    let (v, hash_docker) = load_one(store, ConfigFile::Docker)?;
    let root = match v {
        Value::Null => Mapping::new(),
        Value::Mapping(m) => m,
        _ => {
            return Err(AppError::Shape(
                ConfigFile::Docker,
                "docker.yaml must be a map of connection names".into(),
            ))
        }
    };
    Ok(DLoaded { root, hash_docker })
}

// ---- list ---------------------------------------------------------------------

struct ConnRow {
    name: String,
    initial: String,
    summary: String,
}

#[derive(Template)]
#[template(path = "_docker_list.html")]
struct ListView {
    hash_docker: String,
    rows: Vec<ConnRow>,
}

fn summary_of(v: &Value) -> String {
    let Value::Mapping(m) = v else {
        return if v.is_null() {
            "no connection details".into()
        } else {
            "not a map, kept as is".into()
        };
    };
    match mode_of(m) {
        "socket" if m.contains_key("socket") => format!("socket {}", text(m, "socket")),
        "host" => {
            let mut s = format!("host {}", text(m, "host"));
            if m.contains_key("port") {
                s.push(':');
                s.push_str(&text(m, "port"));
            }
            s
        }
        _ => "no connection details".into(),
    }
}

/// Homepage prefers `socket` over `host`; a connection with neither shows as socket.
fn mode_of(m: &Mapping) -> &'static str {
    if m.contains_key("socket") || !m.contains_key("host") {
        "socket"
    } else {
        "host"
    }
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

pub fn render_list(l: &DLoaded) -> Result<String, AppError> {
    let rows = l
        .root
        .iter()
        .filter_map(|(k, v)| {
            let name = k.as_str()?;
            Some(ConnRow {
                name: name.to_string(),
                initial: initial(name),
                summary: summary_of(v),
            })
        })
        .collect();
    render(&ListView {
        hash_docker: l.hash_docker.to_string(),
        rows,
    })
}

#[derive(Template)]
#[template(path = "docker.html")]
struct DockerPage {
    board: String,
}

pub async fn page(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let page = DockerPage {
        board: render_list(&load(&st.store)?)?,
    };
    Ok(Html(render(&page)?))
}

pub async fn list_fragment(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    Ok(Html(render_list(&load(&st.store)?)?))
}

// ---- helpers --------------------------------------------------------------------

fn check(sent: &Option<String>, l: &DLoaded) -> Result<(), AppError> {
    if sent.as_deref() == Some(l.hash_docker.as_str()) {
        Ok(())
    } else {
        Err(AppError::Conflict(
            "The config changed since this page was loaded. Reload to continue.".into(),
        ))
    }
}

/// Save docker.yaml, journalled as `summary`. Returns the change id.
async fn save_root(st: &AppState, l: DLoaded, summary: &str) -> Result<Option<String>, AppError> {
    Ok(st
        .store
        .save_yaml(
            ConfigFile::Docker,
            &l.hash_docker,
            &Value::Mapping(l.root),
            summary,
        )
        .await?)
}

fn respond(st: &AppState, close: bool) -> Result<Response, AppError> {
    let html = render_list(&load(&st.store)?)?;
    Ok(if close {
        saved_close(html, "Saved")
    } else {
        saved(html, "Saved")
    })
}

fn clean_name(raw: &str) -> Result<&str, AppError> {
    let n = raw.trim();
    if n.is_empty() {
        Err(AppError::Invalid(
            "connection name must not be empty".into(),
        ))
    } else {
        Ok(n)
    }
}

// ---- mutations -------------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NameForm {
    name: String,
    hash_docker: Option<String>,
}

pub async fn new_connection(
    State(st): State<AppState>,
    Form(f): Form<NameForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_docker, &l)?;
    let name = clean_name(&f.name)?;
    if l.root.contains_key(name) {
        return Err(AppError::Invalid(format!(
            "a connection named {name} already exists"
        )));
    }
    let mut c = Mapping::new();
    c.insert(key("socket"), Value::String(DEFAULT_SOCKET.into()));
    l.root.insert(key(name), Value::Mapping(c));
    let summary = format!("Added docker connection {}", q(name));
    save_root(&st, l, &summary).await?;
    respond(&st, true)
}

pub async fn delete(
    State(st): State<AppState>,
    Form(f): Form<NameForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_docker, &l)?;
    if l.root.shift_remove(f.name.as_str()).is_none() {
        return Err(AppError::NotFound);
    }
    let summary = format!("Deleted docker connection {}", q(&f.name));
    let id = save_root(&st, l, &summary).await?;
    super::undo::respond_deleted(&st, "docker", &summary, id)
}

// ---- panels ------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "_docker_add_panel.html")]
struct AddPanel {
    hash_docker: String,
}

pub async fn add_panel(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    Ok(Html(render(&AddPanel {
        hash_docker: l.hash_docker.to_string(),
    })?))
}

#[derive(Deserialize)]
pub struct NameQuery {
    name: String,
}

#[derive(Template)]
#[template(path = "_docker_panel.html")]
struct ConnPanel {
    hash_docker: String,
    orig: String,
    name: String,
    initial: String,
    /// False for a connection that is not a map: a read-only stub.
    editable: bool,
    mode: &'static str,
    socket: TextField,
    host: TextField,
    port: String,
    protocol: String,
    protocol_extra: String,
    protocols: [&'static str; 2],
    swarm: String,
    extras: String,
}

pub async fn edit_panel(
    State(st): State<AppState>,
    Query(q): Query<NameQuery>,
) -> Result<Html<String>, AppError> {
    let l = load(&st.store)?;
    let v = l.root.get(q.name.as_str()).ok_or(AppError::NotFound)?;
    let editable = v.is_null() || v.as_mapping().is_some();
    let m = v.as_mapping().cloned().unwrap_or_default();
    let protocol = text(&m, "protocol");
    let protocol_extra = if !protocol.is_empty() && !PROTOCOLS.contains(&protocol.as_str()) {
        protocol.clone()
    } else {
        String::new()
    };
    Ok(Html(render(&ConnPanel {
        hash_docker: l.hash_docker.to_string(),
        orig: q.name.clone(),
        name: q.name.clone(),
        initial: initial(&q.name),
        editable,
        mode: mode_of(&m),
        socket: text_field(&m, "socket", "socket", "Socket path", ""),
        host: text_field(&m, "host", "host", "Host", ""),
        port: text(&m, "port"),
        protocol,
        protocol_extra,
        protocols: PROTOCOLS,
        swarm: tri(&m, "swarm"),
        extras: if editable {
            render_kv("extra", kv_rows_of(&m, &KNOWN))?
        } else {
            String::new()
        },
    })?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ConnForm {
    orig: String,
    name: String,
    mode: String,
    socket: String,
    host: String,
    port: String,
    protocol: String,
    swarm: String,
    extra_orig: Vec<String>,
    extra_key: Vec<String>,
    extra_type: Vec<String>,
    extra_value: Vec<String>,
    hash_docker: Option<String>,
}

/// Like `set_choice`, but a stored list or map, or a value that already
/// displays as the posted text, is left as it is.
fn choice(m: &mut Mapping, k: &str, raw: &str) -> Result<(), AppError> {
    if let Some(v) = m.get(k) {
        if is_structured(v) || kv::display(v) == raw.trim() {
            return Ok(());
        }
    }
    set_choice(m, k, raw, &PROTOCOLS)
}

/// Does `k` hold a plain, non-empty value a text field shows (and so could clear)?
fn has_value(m: &Mapping, k: &str) -> bool {
    m.get(k)
        .is_some_and(|v| !is_structured(v) && !kv::display(v).is_empty())
}

fn apply_conn(m: &mut Mapping, f: &ConnForm) -> Result<(), AppError> {
    if f.extra_orig.iter().any(|o| KNOWN.contains(&o.trim())) {
        return Err(AppError::Invalid(
            "that field has its own input and cannot be renamed here".into(),
        ));
    }
    let rs = rows(&f.extra_orig, &f.extra_key, &f.extra_type, &f.extra_value)?;
    let stored = mode_of(m);
    match f.mode.as_str() {
        "socket" => {
            if f.socket.trim().is_empty() && (stored != "socket" || has_value(m, "socket")) {
                return Err(AppError::Invalid(
                    "A socket connection needs a socket path".into(),
                ));
            }
            if stored != "socket" {
                m.shift_remove("host");
                m.shift_remove("port");
                m.shift_remove("protocol");
            }
            set_text(m, "socket", &f.socket);
        }
        "host" => {
            if f.host.trim().is_empty() && (stored != "host" || has_value(m, "host")) {
                return Err(AppError::Invalid("A host connection needs a host".into()));
            }
            if stored != "host" {
                m.shift_remove("socket");
            }
            set_text(m, "host", &f.host);
            set_number(m, "port", &f.port)?;
            choice(m, "protocol", &f.protocol)?;
        }
        _ => {
            return Err(AppError::Invalid(
                "connection must be a socket or a host".into(),
            ))
        }
    }
    set_tri(m, "swarm", &f.swarm)?;
    apply_rows(m, &KNOWN, &rs)
}

pub async fn save_connection(
    State(st): State<AppState>,
    Form(f): Form<ConnForm>,
) -> Result<Response, AppError> {
    let mut l = load(&st.store)?;
    check(&f.hash_docker, &l)?;
    // An unchanged name keeps the stored key exactly (it may have padding);
    // only a changed name is trimmed.
    let new_name = if f.name == f.orig && !f.orig.trim().is_empty() {
        f.orig.clone()
    } else {
        clean_name(&f.name)?.to_string()
    };
    let (mut m, was_null) = match l.root.get(f.orig.as_str()) {
        None => return Err(AppError::NotFound),
        Some(Value::Mapping(m)) => (m.clone(), false),
        Some(Value::Null) => (Mapping::new(), true),
        Some(_) => {
            return Err(AppError::Invalid(format!(
                "{} is not a map; edit it in Files",
                f.orig
            )))
        }
    };
    if new_name != f.orig && l.root.contains_key(new_name.as_str()) {
        return Err(AppError::Invalid(format!(
            "a connection named {new_name} already exists"
        )));
    }
    apply_conn(&mut m, &f)?;
    let value = if was_null && m.is_empty() {
        Value::Null
    } else {
        Value::Mapping(m)
    };
    // Rebuild the root so a rename keeps the connection's position.
    let mut out = Mapping::new();
    for (k, v) in l.root.iter() {
        if k.as_str() == Some(f.orig.as_str()) {
            out.insert(key(&new_name), value.clone());
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    l.root = out;
    let summary = if new_name != f.orig {
        format!(
            "Edited docker connection {} (renamed from {})",
            q(&new_name),
            q(&f.orig)
        )
    } else {
        format!("Edited docker connection {}", q(&f.orig))
    };
    save_root(&st, l, &summary).await?;
    respond(&st, true)
}
