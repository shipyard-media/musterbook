//! File watching: FSEvents on macOS, inotify on Linux (via `notify`), so edits made in Hashmark
//! reach the index within ~1s. Falls back to 1s polling if a native watcher cannot start.
use crate::store::{Store, OWNED};
use notify::{EventKind, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

pub struct WatchHandle {
    stop: Arc<AtomicBool>,
    _watcher: Option<notify::RecommendedWatcher>,
    pub backend: &'static str,
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

const DEBOUNCE: Duration = Duration::from_millis(100);

pub fn start(store: Store, force_poll: bool) -> WatchHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel::<notify::Result<notify::Event>>();
    let mut watcher = if force_poll {
        None
    } else {
        notify::recommended_watcher(move |ev| {
            let _ = tx.send(ev);
        })
        .ok()
    };
    // (filesystem dir, index prefix)
    // Paths used for matching are symlink-resolved: on macOS FSEvents reports real paths, so a
    // root reached through a symlink (e.g. /var -> /private/var) would never match otherwise.
    let root_real = real_path(&store.root);
    let mut mounts: Vec<(PathBuf, String)> = OWNED
        .iter()
        .map(|c| (real_path(&store.root.join(c)), c.to_string()))
        .collect();
    mounts.extend(
        store
            .extra_mounts()
            .into_iter()
            .map(|(p, d)| (real_path(&d), p)),
    );
    let mut watching = false;
    if let Some(w) = watcher.as_mut() {
        // also watch the root itself (not recursively) so .musterbook.toml edits trigger a resync
        if w.watch(&store.root, RecursiveMode::NonRecursive).is_ok() {
            watching = true;
        }
        for (p, _) in &mounts {
            if p.is_dir() && w.watch(p, RecursiveMode::Recursive).is_ok() {
                watching = true;
            }
        }
    }
    if !watching {
        let st = stop.clone();
        std::thread::spawn(move || {
            while !st.load(Ordering::Relaxed) {
                let _ = store.sync_index();
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        return WatchHandle {
            stop,
            _watcher: None,
            backend: "poll",
        };
    }
    let st = stop.clone();
    std::thread::spawn(move || {
        let mut paths: std::collections::BTreeSet<String> = Default::default();
        let mut full = false;
        loop {
            if st.load(Ordering::Relaxed) {
                break;
            }
            match rx.recv_timeout(DEBOUNCE) {
                Ok(Ok(ev)) => {
                    let structural = !matches!(
                        ev.kind,
                        EventKind::Create(_)
                            | EventKind::Modify(notify::event::ModifyKind::Data(_))
                            | EventKind::Modify(notify::event::ModifyKind::Any)
                    );
                    for p in ev.paths {
                        let p = real_path(&p);
                        if p.parent() == Some(root_real.as_path())
                            && p.file_name()
                                .map(|n| n.to_string_lossy().starts_with('.'))
                                .unwrap_or(false)
                        {
                            full = true; // e.g. .musterbook.toml changed
                            continue;
                        }
                        let hit = mounts.iter().find_map(|(dir, prefix)| {
                            p.strip_prefix(dir).ok().and_then(|r| r.to_str()).map(|r| {
                                if r.is_empty() {
                                    prefix.clone()
                                } else {
                                    format!("{prefix}/{}", r.replace('\\', "/"))
                                }
                            })
                        });
                        match hit {
                            Some(rel) if store.is_indexable(&rel) && !structural => {
                                paths.insert(rel);
                            }
                            Some(rel) if !rel.split('/').any(|s| s.starts_with('.')) => full = true,
                            _ => {}
                        }
                    }
                }
                Ok(Err(_)) => full = true,
                Err(RecvTimeoutError::Timeout) => {
                    if full {
                        let _ = store.sync_index();
                    } else {
                        for rel in &paths {
                            let _ = store.index_path(rel);
                        }
                    }
                    paths.clear();
                    full = false;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    WatchHandle {
        stop,
        _watcher: watcher,
        backend: if cfg!(target_os = "macos") {
            "fsevents"
        } else {
            "native"
        },
    }
}

/// Canonical path when it exists; for a path that no longer exists (a deleted file), the
/// canonical parent plus the remaining components. Falls back to `p` itself.
fn real_path(p: &std::path::Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() {
        return c;
    }
    let mut rest = Vec::new();
    let mut cur = p;
    while let (Some(parent), Some(name)) = (cur.parent(), cur.file_name()) {
        rest.push(name.to_os_string());
        if let Ok(mut c) = parent.canonicalize() {
            for n in rest.iter().rev() {
                c.push(n);
            }
            return c;
        }
        cur = parent;
    }
    p.to_path_buf()
}
