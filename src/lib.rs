/// The app's own version (from Cargo.toml).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod apply;
pub mod config;
pub mod healthcheck;
pub mod kv;
pub mod model;
pub mod secrets;
pub mod store;
pub mod update;
pub mod web;
pub mod yaml;
