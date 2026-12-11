use crate::redact::SecretFinding;
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("yaml: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("already exists: {0} (pass overwrite to replace it)")]
    Exists(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0} changed since it was read; re-read and retry")]
    Conflict(String),
    #[error("refused: content looks like a secret ({})", describe(.0))]
    Secret(Vec<SecretFinding>),
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("{0} uses front matter schema {1}, newer than this Musterbook (1); refusing to write")]
    FutureSchema(String, i64),
    #[error("too large: {0}")]
    TooLarge(String),
}

fn describe(f: &[SecretFinding]) -> String {
    f.iter()
        .map(|x| format!("{} at {} line {}", x.kind, x.field, x.line))
        .collect::<Vec<_>>()
        .join("; ")
}

impl Error {
    /// Stable machine-readable code, used by the MCP server and `--json` output.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Io(_) => "io",
            Error::Sql(_) => "index",
            Error::Yaml(_) | Error::Json(_) => "parse",
            Error::InvalidPath(_) => "invalid_path",
            Error::Exists(_) => "exists",
            Error::NotFound(_) => "not_found",
            Error::Conflict(_) => "conflict",
            Error::Secret(_) => "secret_refused",
            Error::Invalid(_) => "invalid",
            Error::FutureSchema(..) => "future_schema",
            Error::TooLarge(_) => "too_large",
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
