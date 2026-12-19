//! Icon preview URLs, following Homepage v2.10.0 `resolvedicon.jsx`.
//! `assets/app.js` carries the same rules for the live preview.

use regex::Regex;
use std::sync::LazyLock;

static HEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)#[a-f0-9]{6}$").unwrap());

const DASHBOARD: &str = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons";

fn rm(s: &str, what: &str) -> String {
    s.replacen(what, "", 1)
}

/// The image URL Homepage would load for `icon`, or `None` when it is empty.
pub fn preview_url(icon: &str) -> Option<String> {
    let icon = icon.trim();
    if icon.is_empty() {
        return None;
    }
    if icon.starts_with("http") || icon.starts_with('/') {
        return Some(icon.to_string());
    }
    let prefix = icon.split('-').next().unwrap_or("");
    if prefix == "sh" {
        let name = rm(&rm(&rm(&rm(icon, "sh-"), ".svg"), ".png"), ".webp");
        let ext = if icon.ends_with(".svg") {
            "svg"
        } else if icon.ends_with(".webp") {
            "webp"
        } else {
            "png"
        };
        return Some(format!(
            "https://cdn.jsdelivr.net/gh/selfhst/icons@main/{ext}/{name}.{ext}"
        ));
    }
    let set = match prefix {
        "mdi" => Some("https://cdn.jsdelivr.net/npm/@mdi/svg@latest/svg/"),
        "si" => Some("https://cdn.jsdelivr.net/npm/simple-icons@latest/icons/"),
        _ => None,
    };
    if let Some(base) = set {
        let mut name = rm(&rm(icon, &format!("{prefix}-")), ".svg");
        if let Some(m) = HEX.find(icon) {
            name = rm(&name, &format!("-{}", m.as_str()));
        }
        return Some(format!("{base}{name}.svg"));
    }
    if icon.ends_with(".svg") {
        return Some(format!("{DASHBOARD}/svg/{}.svg", rm(icon, ".svg")));
    }
    if icon.ends_with(".webp") {
        return Some(format!("{DASHBOARD}/webp/{}.webp", rm(icon, ".webp")));
    }
    Some(format!("{DASHBOARD}/png/{}.png", rm(icon, ".png")))
}
