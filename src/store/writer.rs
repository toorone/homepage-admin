use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub trait FileWriter: Send + Sync {
    fn write(&self, path: &Path, bytes: &[u8], owner: Option<(u32, u32)>) -> io::Result<()>;
}

/// Writes to a temp file in the same directory, fsyncs, then renames over the target.
pub struct AtomicWriter;

impl FileWriter for AtomicWriter {
    fn write(&self, path: &Path, bytes: &[u8], owner: Option<(u32, u32)>) -> io::Result<()> {
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?
            .to_string_lossy();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = dir.join(format!(".{}.{}-{}.tmp", name, std::process::id(), nanos));

        // Keep the target's permission bits; a new file gets 0644.
        let mode = match fs::metadata(path) {
            Ok(m) => m.permissions().mode() & 0o777,
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0o644,
            Err(e) => return Err(e),
        };

        let result = (|| {
            let mut f = File::create(&tmp)?;
            f.write_all(bytes)?;
            f.sync_all()?;
            drop(f);
            fs::set_permissions(&tmp, Permissions::from_mode(mode))?;
            if let Some((uid, gid)) = owner {
                // SAFETY: geteuid has no preconditions and cannot fail.
                if unsafe { libc::geteuid() } == 0 {
                    std::os::unix::fs::chown(&tmp, Some(uid), Some(gid))?;
                }
            }
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
            return result;
        }
        // The rename succeeded, so the new content is live: the write is done. A failed
        // directory fsync only weakens durability and must not be reported as a failed write.
        if let Err(e) = File::open(dir).and_then(|d| d.sync_all()) {
            tracing::warn!(path = %path.display(), error = %e, "directory fsync failed after rename");
        }
        Ok(())
    }
}
