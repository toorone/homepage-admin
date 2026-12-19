use super::AppError;
use axum::extract::Path;
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};

const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const WOFF2: &str = "font/woff2";

pub async fn serve(Path(name): Path<String>) -> Result<Response, AppError> {
    let (ct, body): (&'static str, &'static [u8]) = match name.as_str() {
        "app.js" => (JS, include_bytes!("../../assets/app.js")),
        "app.css" => (CSS, include_bytes!("../../assets/app.css")),
        "htmx.min.js" => (JS, include_bytes!("../../assets/htmx.min.js")),
        "Sortable.min.js" => (JS, include_bytes!("../../assets/Sortable.min.js")),
        // Instrument Sans (SIL OFL 1.1, see assets/instrument-sans-OFL.txt).
        "instrument-sans.woff2" => (WOFF2, include_bytes!("../../assets/instrument-sans.woff2")),
        _ => return Err(AppError::NotFound),
    };
    let mut r = body.into_response();
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(r)
}
