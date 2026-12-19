use crate::model::ops::OpError;
use crate::store::{ConfigFile, LoadError, SaveError};
use askama::Template;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};

#[derive(Debug)]
pub enum AppError {
    Conflict(String),
    Invalid(String),
    NotFound,
    Shape(ConfigFile, String),
    Internal(String),
}

#[derive(Template)]
#[template(path = "error.html")]
struct ErrorPage {
    file: &'static str,
    message: String,
}

fn toast(kind: &str, msg: &str, reload: bool) -> HeaderValue {
    let mut t = serde_json::json!({"kind": kind, "msg": msg});
    if reload {
        t["reload"] = serde_json::Value::Bool(true);
    }
    let s = super::ascii_json(&serde_json::json!({ "toast": t }).to_string());
    HeaderValue::from_str(&s).unwrap_or_else(|_| HeaderValue::from_static("{}"))
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            AppError::Conflict(m) => {
                let mut r = (StatusCode::CONFLICT, m.clone()).into_response();
                r.headers_mut()
                    .insert("HX-Trigger", toast("error", &m, true));
                r
            }
            AppError::Invalid(m) => {
                let mut r = (StatusCode::UNPROCESSABLE_ENTITY, m.clone()).into_response();
                r.headers_mut()
                    .insert("HX-Trigger", toast("error", &m, false));
                r
            }
            AppError::NotFound => (StatusCode::NOT_FOUND, "not found").into_response(),
            AppError::Shape(f, message) => match (ErrorPage {
                file: f.file_name(),
                message,
            })
            .render()
            {
                Ok(html) => (StatusCode::UNPROCESSABLE_ENTITY, Html(html)).into_response(),
                Err(e) => AppError::Internal(e.to_string()).into_response(),
            },
            AppError::Internal(detail) => {
                tracing::error!(%detail, "internal error");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response()
            }
        }
    }
}

impl From<SaveError> for AppError {
    fn from(e: SaveError) -> Self {
        match e {
            SaveError::Conflict(_) => AppError::Conflict(e.to_string()),
            SaveError::Invalid(_) | SaveError::RoundTrip(_) => AppError::Invalid(e.to_string()),
            SaveError::Io(_) => AppError::Internal(e.to_string()),
        }
    }
}

impl From<OpError> for AppError {
    fn from(e: OpError) -> Self {
        match e {
            OpError::NotFound => AppError::NotFound,
            other => AppError::Invalid(other.to_string()),
        }
    }
}

impl AppError {
    /// A file that could not be loaded. Unparseable and non-UTF-8 files get the
    /// error page (it links to the raw Files view); anything else is internal.
    pub fn from_load(f: ConfigFile, e: LoadError) -> AppError {
        match e {
            LoadError::Parse(m) => AppError::Shape(f, format!("could not parse YAML: {m}")),
            LoadError::Io(io) if io.kind() == std::io::ErrorKind::InvalidData => AppError::Shape(
                f,
                format!(
                    "{} isn't valid UTF-8 text, so it can't be edited here.",
                    f.file_name()
                ),
            ),
            e @ LoadError::Io(_) => AppError::Internal(e.to_string()),
        }
    }
}
