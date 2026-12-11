//! Atomic file writes: hidden temp file next to the target (same directory, so always the same
//! filesystem) + fsync + rename, then fsync the directory. The temp is removed on failure.
//! Hashmark and other watchers only ever see the old or the new complete file.
use crate::error::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// What the target must look like at commit time.
#[derive(Debug, Clone)]
pub enum Expect {
    /// Must not exist (create-only; never overwrites).
    Absent,
    /// Must exist with exactly this content hash (compare-and-swap).
    Hash(String),
    /// Explicit overwrite: whatever is there is replaced.
    Any,
}

pub fn hash_bytes(b: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b);
    h.finalize().iter().map(|x| format!("{x:02x}")).collect()
}

pub fn hash_file(p: &Path) -> std::io::Result<Option<String>> {
    match fs::read(p) {
        Ok(b) => Ok(Some(hash_bytes(&b))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Hidden temp name in the target's own directory: `.<name>.musterbook-<pid>-<nanos>-<n>.tmp`.
/// Dot-prefixed, so the scanner, doctor and Hashmark's folder view skip it.
pub const TMP_MARK: &str = ".musterbook-";

pub fn is_tmp_name(name: &str) -> bool {
    name.starts_with('.') && name.contains(TMP_MARK) && name.ends_with(".tmp")
}

fn tmp_path(target: &Path) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = target
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let dir = target
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join(format!(
        ".{name}{TMP_MARK}{}-{}-{}.tmp",
        std::process::id(),
        t,
        n
    ))
}

fn fsync_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

/// Write `data` to `target` atomically, using a hidden temp file in `target`'s directory.
pub fn write_atomic(target: &Path, data: &[u8], expect: &Expect) -> Result<String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = tmp_path(target);
    let res = (|| -> Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        // keep the mode of a file we replace (e.g. a user chmod)
        if let Ok(m) = fs::metadata(target) {
            let _ = fs::set_permissions(
                &tmp,
                fs::Permissions::from_mode(m.permissions().mode() & 0o7777),
            );
        }
        match expect {
            Expect::Absent => match fs::hard_link(&tmp, target) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(Error::Exists(target.display().to_string()))
                }
                Err(e) => return Err(e.into()),
            },
            Expect::Hash(h) => {
                if hash_file(target)?.as_deref() != Some(h.as_str()) {
                    return Err(Error::Conflict(target.display().to_string()));
                }
                fs::rename(&tmp, target)?;
            }
            Expect::Any => fs::rename(&tmp, target)?,
        }
        Ok(())
    })();
    let _ = fs::remove_file(&tmp); // no-op after rename; cleans up after hard_link or failure
    res?;
    if let Some(parent) = target.parent() {
        fsync_dir(parent);
    }
    Ok(hash_bytes(data))
}

/// Advisory exclusive lock on a file, released on drop. Serialises Musterbook writers across
/// threads and processes. Hashmark does not take it; compare-and-swap covers external edits.
pub struct LockGuard(File);

impl LockGuard {
    pub fn acquire(path: &Path) -> Result<LockGuard> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)?;
        loop {
            // SAFETY: valid fd owned by `f`.
            let rc =
                unsafe { libc::flock(std::os::unix::io::AsRawFd::as_raw_fd(&f), libc::LOCK_EX) };
            if rc == 0 {
                return Ok(LockGuard(f));
            }
            let e = std::io::Error::last_os_error();
            if e.kind() != std::io::ErrorKind::Interrupted {
                return Err(e.into());
            }
        }
    }
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        // SAFETY: valid fd; closing also releases the lock.
        unsafe {
            libc::flock(
                std::os::unix::io::AsRawFd::as_raw_fd(&self.0),
                libc::LOCK_UN,
            )
        };
    }
}
