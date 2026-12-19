use homepage_admin::config::AppConfig;
use homepage_admin::store::Store;
use homepage_admin::web::{self, AppState};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    // Handled first: no configuration, no chown, no privilege change.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--healthcheck")
    {
        std::process::exit(homepage_admin::healthcheck::run());
    }
    if std::env::args_os().nth(1).is_some_and(|a| a == "--version") {
        println!("homepage-admin {}", homepage_admin::VERSION);
        return;
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let cfg = match AppConfig::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("configuration error: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = prepare_backup_dir(&cfg.backup_dir) {
        eprintln!(
            "cannot prepare backup dir {}: {e}",
            cfg.backup_dir.display()
        );
        std::process::exit(1);
    }
    // SAFETY: geteuid has no preconditions and cannot fail.
    if let (0, Some((uid, gid))) = (unsafe { libc::geteuid() }, cfg.owner) {
        if let Err(e) = chown_tree(&cfg.backup_dir, uid, gid) {
            eprintln!(
                "cannot chown backup dir {} to {uid}:{gid}: {e}",
                cfg.backup_dir.display()
            );
            std::process::exit(1);
        }
        if let Err(e) = drop_privileges(uid, gid) {
            eprintln!("cannot drop privileges to {uid}:{gid}: {e}");
            std::process::exit(1);
        }
        tracing::info!("dropped privileges to {uid}:{gid}");
    }
    let bind = cfg.bind;
    if cfg.update_check {
        homepage_admin::update::spawn();
    }
    let discovered = Arc::new(web::discovered::Cache::new(
        cfg.homepage_api_url
            .clone()
            .or_else(|| cfg.homepage_url.clone()),
    ));
    let app = web::app(AppState {
        store: Arc::new(Store::new(cfg)),
        discovered,
    });
    let listener = match tokio::net::TcpListener::bind(bind).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot bind {bind}: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!(
        "homepage-admin {} listening on {bind}",
        homepage_admin::VERSION
    );
    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        eprintln!("server error: {e}");
        std::process::exit(1);
    }
}

/// Create the backup directory and make it private (backups may hold secrets).
fn prepare_backup_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// Chown `dir` and everything under it, without following symlinks, so
/// backups made by an earlier root run stay prunable after dropping root.
fn chown_tree(dir: &Path, uid: u32, gid: u32) -> std::io::Result<()> {
    std::os::unix::fs::lchown(dir, Some(uid), Some(gid))?;
    if std::fs::symlink_metadata(dir)?.is_dir() {
        for entry in std::fs::read_dir(dir)? {
            chown_tree(&entry?.path(), uid, gid)?;
        }
    }
    Ok(())
}

/// Give up root for good: supplementary groups, then gid, then uid.
fn drop_privileges(uid: u32, gid: u32) -> Result<(), String> {
    let err = |what: &str| format!("{what} failed: {}", std::io::Error::last_os_error());
    // SAFETY: plain syscalls with valid arguments; a null list with size 0
    // clears the supplementary groups.
    unsafe {
        if libc::setgroups(0, std::ptr::null()) != 0 {
            return Err(err("setgroups"));
        }
        if libc::setgid(gid) != 0 {
            return Err(err("setgid"));
        }
        if libc::setuid(uid) != 0 {
            return Err(err("setuid"));
        }
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        // If the handler can't be installed, never resolve: a failed install must not stop the server.
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("shutting down");
}
