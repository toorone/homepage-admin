//! Links into Homepage's own documentation (gethomepage.dev).

use crate::model::service_widgets::SERVICE_WIDGETS;

pub const BASE: &str = "https://gethomepage.dev";

/// Where Homepage explains keeping a value out of the file with `{{HOMEPAGE_VAR_NAME}}`.
pub const ENV_SECRETS: &str = "/installation/docker/#using-environment-secrets";

/// A page of the docs: `BASE` plus the path (which starts with `/`).
pub fn url(path: &str) -> String {
    format!("{BASE}{path}")
}

/// The docs page of a service widget type; the widget index when the type is
/// empty or not one Homepage v2.10.0 documents.
pub fn service_widget(ty: &str) -> String {
    match SERVICE_WIDGETS.iter().find(|w| w.ty == ty) {
        Some(w) => url(&format!("/widgets/services/{}/", w.doc)),
        None => url("/widgets/services/"),
    }
}

/// The docs page of an info widget kind; the info widgets page when the kind
/// has no page of its own (`weatherapi`, anything custom).
pub fn info_widget(kind: &str) -> String {
    let page = match kind {
        "customapi" | "datetime" | "glances" | "greeting" | "kubernetes" | "logo" | "longhorn"
        | "openmeteo" | "openweathermap" | "resources" | "search" | "stocks" => kind,
        "unifi_console" => "unifi_controller",
        _ => return url("/configs/info-widgets/"),
    };
    url(&format!("/widgets/info/{page}/"))
}

/// The docs page for a file in the Files area, if it has one.
pub fn file(name: &str) -> &'static str {
    match name {
        "kubernetes.yaml" => "/configs/kubernetes/",
        "proxmox.yaml" => "/configs/proxmox/",
        "custom.css" | "custom.js" => "/configs/custom-css-js/",
        "services.yaml" => "/configs/services/",
        "bookmarks.yaml" => "/configs/bookmarks/",
        "settings.yaml" => "/configs/settings/",
        "widgets.yaml" => "/configs/info-widgets/",
        "docker.yaml" => "/configs/docker/",
        _ => "",
    }
}
