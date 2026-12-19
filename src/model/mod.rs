//! Pure data models for `services.yaml` and the `layout` section of `settings.yaml`.

pub mod bookmarks;
pub mod info_schema;
pub mod layout;
pub mod ops;
pub mod service_widgets;
pub mod services;
pub mod widgets;

use std::fmt;

/// The file's YAML is valid but not shaped the way the editor understands.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeError(pub String);

impl fmt::Display for ShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ShapeError {}
