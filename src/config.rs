//! Environment-driven application configuration.

use std::collections::HashMap;
use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;

/// Where the server listens when `BIND` is unset (also what `--healthcheck` probes).
pub const DEFAULT_BIND: &str = "0.0.0.0:3001";

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub config_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub backup_keep: usize,
    pub bind: SocketAddr,
    /// Address your browser uses for Homepage (the "Open dashboard" link).
    pub homepage_url: Option<String>,
    /// Address this app uses for the `/api/services` fetch; defaults to `homepage_url`.
    pub homepage_api_url: Option<String>,
    pub owner: Option<(u32, u32)>,
    pub allowed_origins: Vec<String>,
    /// `host[:port]` values accepted in `Host` (and as the origin of writes).
    pub allowed_hosts: Vec<String>,
    /// Ask GitHub now and then whether a newer Homepage is out (`UPDATE_CHECK`).
    pub update_check: bool,
}

impl AppConfig {
    pub fn from_env() -> Result<AppConfig, String> {
        AppConfig::from_env_map(&env_map(std::env::vars_os()))
    }

    pub fn from_env_map(env: &HashMap<String, String>) -> Result<AppConfig, String> {
        let get = |k: &str| env.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());

        let config_dir = PathBuf::from(get("CONFIG_DIR").unwrap_or("/app/config"));
        let backup_dir = match get("BACKUP_DIR") {
            Some(d) => PathBuf::from(d),
            None => config_dir.join(".admin-backups"),
        };
        if config_dir.starts_with(&backup_dir) {
            return Err("BACKUP_DIR must not be the config folder or contain it.".to_string());
        }
        let backup_keep = match get("BACKUP_KEEP") {
            Some(v) => match v.parse::<usize>() {
                Ok(n) if n >= 1 => n,
                _ => {
                    return Err(format!(
                        "BACKUP_KEEP must be a whole number, at least 1 (got \"{v}\")."
                    ))
                }
            },
            None => 50,
        };
        let bind_str = get("BIND").unwrap_or(DEFAULT_BIND);
        let bind = bind_str.parse::<SocketAddr>().map_err(|_| {
            format!("BIND must be a socket address like 0.0.0.0:3001, got {bind_str:?}")
        })?;
        let homepage_url = get("HOMEPAGE_URL").map(str::to_string);
        let homepage_api_url = get("HOMEPAGE_API_URL").map(str::to_string);

        let id = |k: &str| -> Result<Option<u32>, String> {
            get(k)
                .map(|v| {
                    v.parse::<u32>()
                        .map_err(|_| format!("{k} must be a number, got {v:?}"))
                })
                .transpose()
        };
        let owner = match (id("PUID")?, id("PGID")?) {
            (Some(u), Some(g)) => Some((u, g)),
            (None, None) => None,
            _ => return Err("PUID and PGID must be set together".to_string()),
        };

        let list = |k: &str| -> Vec<String> {
            get(k)
                .map(|v| {
                    v.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };
        let allowed_origins = list("ALLOWED_ORIGINS");
        let allowed_hosts = list("ALLOWED_HOSTS");
        if allowed_hosts.is_empty() {
            return Err(
                "ALLOWED_HOSTS is required, e.g. ALLOWED_HOSTS=admin.example.lan,192.168.1.20:3001"
                    .to_string(),
            );
        }

        let update_check = !get("UPDATE_CHECK")
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "false" | "0" | "no"));

        Ok(AppConfig {
            config_dir,
            backup_dir,
            backup_keep,
            bind,
            homepage_url,
            homepage_api_url,
            owner,
            allowed_origins,
            allowed_hosts,
            update_check,
        })
    }
}

/// Environment pairs as a map. A pair whose name or value is not valid
/// Unicode is skipped (it cannot be one of ours, and `std::env::vars` would panic on it).
pub fn env_map<I>(vars: I) -> HashMap<String, String>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    vars.into_iter()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect()
}
