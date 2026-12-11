//! index.sqlite: derived, safe to delete. docs + chunks + chunks_fts (FTS5).
//! Schema version lives in PRAGMA user_version; a mismatch drops and rebuilds everything.
use crate::doc;
use crate::error::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

pub const SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub path: String,
    pub corpus: String,
    pub id: Option<String>,
    pub kind: Option<String>,
    pub title: String,
    pub heading: String,
    pub snippet: String,
    pub score: f64,
    pub updated: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SearchOpts {
    pub corpora: Vec<String>,
    pub kind: Option<String>,
    pub tag: Option<String>,
    pub limit: usize,
    /// Repository scope for memory notes: when set, a memory note is returned only if it has no
    /// `repo` (global) or its `repo` is one of these identities (see `repo::normalize`).
    /// Skills, routines and plans are never filtered.
    pub repo_ids: Option<Vec<String>>,
}

impl Default for SearchOpts {
    fn default() -> Self {
        SearchOpts {
            corpora: vec!["memory".into()],
            kind: None,
            tag: None,
            limit: 10,
            repo_ids: None,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct SyncStats {
    pub scanned: usize,
    pub indexed: usize,
    pub unchanged: usize,
    pub removed: usize,
}

pub struct Index {
    pub conn: Connection,
}

const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS docs (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  corpus TEXT NOT NULL,
  doc_id TEXT,
  kind TEXT,
  title TEXT NOT NULL,
  tags TEXT NOT NULL DEFAULT '',
  front TEXT NOT NULL DEFAULT '{}',
  updated TEXT,
  mtime_ns INTEGER NOT NULL,
  size INTEGER NOT NULL,
  hash TEXT NOT NULL,
  indexed_ns INTEGER NOT NULL,
  parse_error TEXT
);
CREATE INDEX IF NOT EXISTS docs_doc_id ON docs(doc_id);
CREATE TABLE IF NOT EXISTS chunks (
  id INTEGER PRIMARY KEY,
  doc INTEGER NOT NULL REFERENCES docs(id) ON DELETE CASCADE,
  ord INTEGER NOT NULL,
  heading TEXT NOT NULL,
  text TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS chunks_doc ON chunks(doc);
CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
  text, heading, title, tags,
  tokenize = 'porter unicode61 remove_diacritics 2'
);
"#;

fn now_ns() -> i64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

pub fn mtime_ns(m: &std::fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

impl Index {
    pub fn open(root: &Path) -> Result<Index> {
        let conn = Connection::open(root.join("index.sqlite"))?;
        conn.busy_timeout(Duration::from_secs(10))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;",
        )?;
        let v: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v != SCHEMA_VERSION {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            let v2: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            if v2 != SCHEMA_VERSION {
                conn.execute_batch(
                    "DROP TABLE IF EXISTS chunks_fts; DROP TABLE IF EXISTS chunks; DROP TABLE IF EXISTS docs;",
                )?;
                conn.execute_batch(DDL)?;
                conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))?;
            }
            conn.execute_batch("COMMIT")?;
        }
        Ok(Index { conn })
    }

    fn delete_path(tx: &Connection, rel: &str) -> Result<()> {
        if let Some(id) = tx
            .query_row("SELECT id FROM docs WHERE path=?1", [rel], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
        {
            tx.execute(
                "DELETE FROM chunks_fts WHERE rowid IN (SELECT id FROM chunks WHERE doc=?1)",
                [id],
            )?;
            tx.execute("DELETE FROM chunks WHERE doc=?1", [id])?;
            tx.execute("DELETE FROM docs WHERE id=?1", [id])?;
        }
        Ok(())
    }

    fn upsert(
        tx: &Connection,
        rel: &str,
        bytes: &[u8],
        mtime: i64,
        size: i64,
        hash: &str,
    ) -> Result<()> {
        Self::delete_path(tx, rel)?;
        let text = String::from_utf8_lossy(bytes);
        let a = doc::analyze(rel, &text);
        tx.execute(
            "INSERT INTO docs(path,corpus,doc_id,kind,title,tags,front,updated,mtime_ns,size,hash,indexed_ns,parse_error)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![rel, a.corpus, a.doc_id, a.kind, a.title, a.tags, a.front_json, a.updated, mtime, size, hash, now_ns(), a.error],
        )?;
        let doc_rowid = tx.last_insert_rowid();
        for (i, (h, t)) in a.chunks.iter().enumerate() {
            tx.execute(
                "INSERT INTO chunks(doc,ord,heading,text) VALUES (?1,?2,?3,?4)",
                params![doc_rowid, i as i64, h, t],
            )?;
            let cid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO chunks_fts(rowid,text,heading,title,tags) VALUES (?1,?2,?3,?4,?5)",
                params![cid, t, h, a.title, a.tags],
            )?;
        }
        Ok(())
    }

    /// Index (or re-index, or remove) a single file. `abs` may no longer exist.
    pub fn index_path(&mut self, rel: &str, abs: &Path) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        match std::fs::read(abs) {
            Ok(bytes) => {
                let md = std::fs::metadata(abs)?;
                Self::upsert(
                    &tx,
                    rel,
                    &bytes,
                    mtime_ns(&md),
                    md.len() as i64,
                    &crate::atomic::hash_bytes(&bytes),
                )?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::delete_path(&tx, rel)?,
            Err(e) => return Err(e.into()),
        }
        tx.commit()?;
        Ok(())
    }

    /// Bring the index in line with the files: stat everything, rehash what changed, drop what is gone.
    /// `files`: (index path, filesystem path) pairs.
    pub fn sync(&mut self, files: &[(String, std::path::PathBuf)]) -> Result<SyncStats> {
        let mut stats = SyncStats {
            scanned: files.len(),
            ..Default::default()
        };
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut existing: HashMap<String, (i64, i64, String, i64)> = HashMap::new();
        {
            let mut st = tx.prepare("SELECT path, mtime_ns, size, hash, indexed_ns FROM docs")?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?),
                ))
            })?;
            for r in rows {
                let (p, v) = r?;
                existing.insert(p, v);
            }
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for (rel, abs) in files {
            let rel: &String = rel;
            let md = match std::fs::metadata(abs) {
                Ok(m) => m,
                Err(_) => continue,
            };
            seen.insert(rel.as_str());
            let (mt, size) = (mtime_ns(&md), md.len() as i64);
            if let Some((emt, esize, ehash, eidx)) = existing.get(rel) {
                // Racy-timestamp guard: a file modified within 2s of being indexed is always rehashed.
                let racy = mt + 2_000_000_000 > *eidx;
                if *emt == mt && *esize == size && !racy {
                    stats.unchanged += 1;
                    continue;
                }
                let bytes = match std::fs::read(abs) {
                    Ok(b) => b,
                    Err(_) => continue,
                };
                let h = crate::atomic::hash_bytes(&bytes);
                if &h == ehash {
                    tx.execute(
                        "UPDATE docs SET mtime_ns=?1,size=?2 WHERE path=?3",
                        params![mt, size, rel],
                    )?;
                    stats.unchanged += 1;
                } else {
                    Self::upsert(&tx, rel, &bytes, mt, size, &h)?;
                    stats.indexed += 1;
                }
            } else {
                let bytes = match std::fs::read(abs) {
                    Ok(b) => b,
                    Err(_) => continue,
                };
                let h = crate::atomic::hash_bytes(&bytes);
                Self::upsert(&tx, rel, &bytes, mt, size, &h)?;
                stats.indexed += 1;
            }
        }
        let gone: Vec<String> = existing
            .keys()
            .filter(|p| !seen.contains(p.as_str()))
            .cloned()
            .collect();
        for p in &gone {
            Self::delete_path(&tx, p)?;
            stats.removed += 1;
        }
        tx.commit()?;
        Ok(stats)
    }

    pub fn doc_paths(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT path FROM docs ORDER BY path")?;
        let v = st
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(v)
    }

    pub fn path_for_id(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT path FROM docs WHERE doc_id=?1 ORDER BY path LIMIT 1",
                [id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn count_docs(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM docs", [], |r| r.get(0))?)
    }

    pub fn search(&self, query: &str, o: &SearchOpts) -> Result<Vec<Hit>> {
        let toks = tokens(query);
        if toks.is_empty() {
            return Ok(vec![]);
        }
        let run = |joiner: &str| -> Result<Vec<Hit>> {
            let n = toks.len();
            let m = toks
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    if i + 1 == n {
                        format!("\"{t}\"*")
                    } else {
                        format!("\"{t}\"")
                    }
                })
                .collect::<Vec<_>>()
                .join(joiner);
            let mut sql = String::from(
                "SELECT d.path, d.corpus, d.doc_id, d.kind, d.title, d.updated, c.heading,
                        snippet(chunks_fts, 0, '[', ']', '…', 24), bm25(chunks_fts, 1.0, 2.0, 3.0, 2.0) AS s,
                        json_extract(d.front, '$.repo')
                 FROM chunks_fts JOIN chunks c ON c.id = chunks_fts.rowid JOIN docs d ON d.id = c.doc
                 WHERE chunks_fts MATCH ?1",
            );
            let mut binds: Vec<String> = vec![m];
            if !o.corpora.is_empty() {
                let ph: Vec<String> = o
                    .corpora
                    .iter()
                    .map(|c| {
                        binds.push(c.clone());
                        format!("?{}", binds.len())
                    })
                    .collect();
                sql.push_str(&format!(" AND d.corpus IN ({})", ph.join(",")));
            }
            if let Some(k) = &o.kind {
                binds.push(k.clone());
                sql.push_str(&format!(" AND d.kind = ?{}", binds.len()));
            }
            if let Some(t) = &o.tag {
                binds.push(format!("% {t} %"));
                sql.push_str(&format!(
                    " AND (' ' || d.tags || ' ') LIKE ?{}",
                    binds.len()
                ));
            }
            sql.push_str(&format!(
                " ORDER BY s, d.path, c.ord LIMIT {}",
                (o.limit.max(1) * 6).min(600)
            ));
            let mut st = self.conn.prepare(&sql)?;
            let rows = st.query_map(rusqlite::params_from_iter(binds.iter()), |r| {
                let hit = Hit {
                    path: r.get(0)?,
                    corpus: r.get(1)?,
                    id: r.get(2)?,
                    kind: r.get(3)?,
                    title: r.get(4)?,
                    updated: r.get(5)?,
                    heading: r.get(6)?,
                    snippet: r.get(7)?,
                    score: -(r.get::<_, f64>(8)?),
                };
                Ok((hit, r.get::<_, Option<String>>(9)?))
            })?;
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for h in rows {
                let (h, repo) = h?;
                if let Some(ids) = &o.repo_ids {
                    if h.corpus == "memory" {
                        if let Some(r) = repo
                            .as_deref()
                            .map(crate::repo::normalize)
                            .filter(|r| !r.is_empty())
                        {
                            if !ids.contains(&r) {
                                continue;
                            }
                        }
                    }
                }
                if seen.insert(h.path.clone()) {
                    out.push(h);
                    if out.len() >= o.limit.max(1) {
                        break;
                    }
                }
            }
            Ok(out)
        };
        let mut hits = run(" AND ")?;
        if hits.is_empty() && toks.len() > 1 {
            hits = run(" OR ")?;
        }
        Ok(hits)
    }
}

fn tokens(q: &str) -> Vec<String> {
    q.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_lowercase())
        .take(24)
        .collect()
}
