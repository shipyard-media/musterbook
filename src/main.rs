use clap::{Parser, Subcommand};
use musterbook::index::SearchOpts;
use musterbook::store::{default_root, Store, WriteReq, CORPORA};
use musterbook::{doctor, mcp, schema, watch, Error};
use serde_json::json;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "musterbook",
    version,
    about = "Musterbook memory, skills and routines: plain Markdown, rebuildable SQLite FTS5 index, MCP server"
)]
struct Cli {
    /// Musterbook root (default: $MUSTERBOOK_HOME or ~/Musterbook)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create the folder layout and an empty index (idempotent)
    Init,
    /// Add a memory, skill or routine
    Add {
        #[command(subcommand)]
        what: Add,
    },
    /// Full-text search
    Search {
        query: Vec<String>,
        /// memory | skills | routines | plans | all
        #[arg(long, default_value = "memory")]
        scope: String,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Scope memory to a repository: a directory (its git remote, else its path), a remote URL
        /// or a path. Returns that repository's notes plus global ones.
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Print a note, skill or routine (by path, mem_ id or skill name)
    Show {
        key: String,
        #[arg(long)]
        json: bool,
    },
    /// Delete this root's cached index and rebuild it from the Markdown files
    Reindex,
    /// Print the resolved root, cache directory and extra roots
    Paths {
        #[arg(long)]
        json: bool,
    },
    /// Validate front matter, find duplicates, orphans and secrets. Exit 1 on errors.
    Doctor {
        #[arg(long)]
        json: bool,
        /// Remove leftover temp files
        #[arg(long)]
        fix: bool,
    },
    /// Keep the index in sync with file changes (FSEvents on macOS) until interrupted
    Watch {
        #[arg(long)]
        poll: bool,
    },
    /// Run the MCP server on stdio
    Mcp {
        /// Do not watch files; the index is still synced before every search
        #[arg(long)]
        no_watch: bool,
        /// Advertise memory_search instead of memory.search (for clients that reject dots)
        #[arg(long)]
        underscore_names: bool,
    },
    /// Print a front matter JSON Schema: memory | skill | routine | plan | common
    Schema { which: String },
    /// Import memories from other tools (review first, then apply)
    Import(musterbook::import::cli::ImportArgs),
    /// Write your rules into each agent's own instruction file (CLAUDE.md, AGENTS.md, Cursor, Grok Build)
    Sync(musterbook::sync::cli::SyncArgs),
    /// Install the bundled Musterbook agent skill into Claude Code, Codex, Cursor or a folder
    Skill(musterbook::skillinstall::SkillArgs),
}

#[derive(Subcommand)]
enum Add {
    Memory {
        title: String,
        /// Body text; use --stdin to read it from stdin
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        stdin: bool,
        #[arg(long, default_value = "fact")]
        kind: String,
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        /// Path under memory/, e.g. projects/exeat.md
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value = "cli")]
        source: String,
        /// Scope the note to one repository: `.` or a directory (its git remote, else its path),
        /// a remote URL or a path. Omit for a global note.
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        overwrite: bool,
    },
    Skill {
        name: String,
        #[arg(long)]
        description: String,
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        overwrite: bool,
    },
    Routine {
        name: String,
        /// 5-field cron, local time
        #[arg(long)]
        schedule: String,
        #[arg(long)]
        skill: Option<String>,
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        overwrite: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let store = Store::open(default_root(cli.root.as_deref()));
    match run(cli, store) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("musterbook: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli, store: Store) -> Result<ExitCode, Error> {
    match cli.cmd {
        Cmd::Init => {
            store.init()?;
            println!("initialised {}", store.root.display());
        }
        Cmd::Add { what } => match what {
            Add::Memory {
                title,
                body,
                stdin,
                kind,
                tags,
                path,
                source,
                repo,
                overwrite,
            } => {
                let body = if stdin {
                    let mut s = String::new();
                    std::io::stdin().read_to_string(&mut s)?;
                    s
                } else {
                    body.unwrap_or_default()
                };
                let repo = repo.map(|v| {
                    musterbook::repo::resolve_value(
                        &v,
                        &std::env::current_dir().unwrap_or_default(),
                    )
                });
                let r = store.write_memory(&WriteReq {
                    path,
                    title,
                    body,
                    kind: Some(kind),
                    tags,
                    source,
                    repo,
                    overwrite,
                    ..Default::default()
                })?;
                println!("{}  {}", r.path, r.id);
            }
            Add::Skill {
                name,
                description,
                body,
                overwrite,
            } => {
                println!(
                    "{}",
                    store.add_skill(
                        &name,
                        &description,
                        &body.unwrap_or_else(|| "Describe the steps here.".into()),
                        overwrite
                    )?
                );
            }
            Add::Routine {
                name,
                schedule,
                skill,
                body,
                overwrite,
            } => {
                println!(
                    "{}",
                    store.add_routine(
                        &name,
                        &schedule,
                        skill.as_deref(),
                        &body.unwrap_or_else(|| "Prompt text.".into()),
                        overwrite
                    )?
                );
            }
        },
        Cmd::Search {
            query,
            scope,
            kind,
            tag,
            limit,
            repo,
            json,
        } => {
            let corpora = if scope == "all" {
                CORPORA.iter().map(|s| s.to_string()).collect()
            } else {
                vec![scope]
            };
            let repo_ids = repo.map(|v| {
                let r = musterbook::repo::resolve_value(
                    &v,
                    &std::env::current_dir().unwrap_or_default(),
                );
                let mut ids = vec![r];
                if let Ok(d) = std::fs::canonicalize(&v) {
                    ids.extend(musterbook::repo::detect(&d).ids());
                }
                ids
            });
            let hits = store.search(
                &query.join(" "),
                &SearchOpts {
                    corpora,
                    kind,
                    tag,
                    limit,
                    repo_ids,
                },
            )?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({"results": hits}))?
                );
            } else if hits.is_empty() {
                println!("no results");
            } else {
                for h in hits {
                    let kind = h.kind.map(|k| format!(" [{k}]")).unwrap_or_default();
                    println!("{}{}  {}", h.path, kind, h.title);
                    println!("    {}", h.snippet.replace('\n', " "));
                }
            }
        }
        Cmd::Show { key, json } => {
            let d = store.read(&key, &["memory", "skills", "routines", "plans"])?;
            if json {
                println!("{}", serde_json::to_string_pretty(&d)?);
            } else {
                print!("{}", std::fs::read_to_string(store.abs(&d.path))?);
                eprintln!("-- {} sha256:{}", d.path, d.hash);
            }
        }
        Cmd::Paths { json } => {
            let extras: Vec<String> = store
                .extra_mounts()
                .into_iter()
                .map(|(p, d)| format!("{p} <- {}", d.display()))
                .collect();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &json!({"root": store.root, "cache": store.cache_dir(), "index": store.index_file(), "extra_roots": store.extra.iter().map(|e| json!({"path": e.path, "kind": e.kind, "readonly": e.readonly})).collect::<Vec<_>>() })
                    )?
                );
            } else {
                println!("root   {}", store.root.display());
                println!("cache  {}", store.cache_dir().display());
                for x in extras {
                    println!("extra  {x} (read-only)");
                }
                if let Some(e) = &store.config_error {
                    println!("config error: {e}");
                }
            }
        }
        Cmd::Reindex => {
            let s = store.reindex()?;
            println!("rebuilt index: {} files indexed", s.indexed);
        }
        Cmd::Doctor { json, fix } => {
            let f = doctor::run(&store, fix)?;
            let errors = f.iter().filter(|x| x.severity == "error").count();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &json!({"ok": errors == 0, "errors": errors, "findings": f})
                    )?
                );
            } else {
                for x in &f {
                    println!(
                        "{:5} {:20} {}  {}",
                        x.severity,
                        x.code,
                        x.path.as_deref().unwrap_or("-"),
                        x.message
                    );
                }
                println!("{} finding(s), {} error(s)", f.len(), errors);
            }
            if errors > 0 {
                return Ok(ExitCode::from(1));
            }
        }
        Cmd::Watch { poll } => {
            store.sync_index()?;
            let h = watch::start(store.clone(), poll);
            eprintln!("watching {} ({})", store.root.display(), h.backend);
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        Cmd::Mcp {
            no_watch,
            underscore_names,
        } => {
            store.init()?;
            let _w = if no_watch {
                None
            } else {
                Some(watch::start(store.clone(), false))
            };
            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            mcp::serve(store, underscore_names, stdin.lock(), stdout.lock())?;
            let _ = std::io::stdout().flush();
        }
        Cmd::Import(a) => {
            return Ok(ExitCode::from(
                musterbook::import::cli::run(&store, a)? as u8
            ))
        }
        Cmd::Sync(a) => return Ok(ExitCode::from(musterbook::sync::cli::run(&store, a)? as u8)),
        Cmd::Skill(a) => {
            return Ok(ExitCode::from(
                musterbook::skillinstall::run(&store, a)? as u8
            ))
        }
        Cmd::Schema { which } => {
            let s = match which.as_str() {
                "memory" => schema::MEMORY,
                "skill" => schema::SKILL,
                "routine" => schema::ROUTINE,
                "plan" => schema::PLAN,
                "common" => schema::COMMON,
                _ => {
                    return Err(Error::Invalid(
                        "schema must be memory, skill, routine, plan or common".into(),
                    ))
                }
            };
            print!("{s}");
        }
    }
    Ok(ExitCode::SUCCESS)
}
