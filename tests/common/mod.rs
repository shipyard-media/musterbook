#![allow(dead_code)]
use musterbook::store::{Store, WriteReq};
use tempfile::TempDir;

pub fn store() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    // cache inside the temp dir, so tests never touch the real user cache
    let s = Store::open(d.path().join("Musterbook")).with_cache_base(d.path().join("cache"));
    s.init().unwrap();
    (d, s)
}

pub fn mem(s: &Store, title: &str, body: &str) -> musterbook::store::WriteResult {
    s.write_memory(&WriteReq {
        title: title.into(),
        body: body.into(),
        source: "cli".into(),
        ..Default::default()
    })
    .unwrap()
}

/// Copy a fixture folder into `to`.
pub fn copy_tree(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_tree(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

/// Register `plans` as a read-only extra root through `<root>/.musterbook.toml` and reopen the store
/// with its cache in the same temp dir.
pub fn with_extra_plans(d: &TempDir, root: &std::path::Path, plans: &std::path::Path) -> Store {
    std::fs::write(
        root.join(".musterbook.toml"),
        format!(
            "[[extra_roots]]\npath = {:?}\nkind = \"plan\"\nreadonly = true\n",
            plans.to_str().unwrap()
        ),
    )
    .unwrap();
    Store::open(root).with_cache_base(d.path().join("cache"))
}
