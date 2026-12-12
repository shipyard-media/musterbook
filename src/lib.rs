//! Musterbook: durable memory, skills and routines as plain Markdown under ~/Musterbook,
//! with a rebuildable SQLite FTS5 index and an MCP server.
pub mod atomic;
pub mod doc;
pub mod doctor;
pub mod error;
pub mod import;
pub mod index;
pub mod mcp;
pub mod paths;
pub mod redact;
pub mod repo;
pub mod schema;
pub mod skillinstall;
pub mod store;
pub mod sync;
pub mod ts;
pub mod watch;

pub use error::{Error, Result};
pub use store::Store;
