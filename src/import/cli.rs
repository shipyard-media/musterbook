//! Command line for `musterbook import ...`. Kept here so main.rs only forwards.
use super::adapters::{ParseOpts, ADAPTERS};
use super::{apply, clean_plans, list_plans, load_plan, preview, render_text, ApplyOpts, Resolve};
use crate::error::{Error, Result};
use crate::store::Store;
use clap::{Args, Subcommand, ValueEnum};
use serde_json::json;
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;

#[derive(Args, Debug)]
#[command(
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true,
    after_help = "\
Adapters: claude-code, agents-md, cursor, mem0 (also generic JSON/JSONL), markdown (also Basic Memory, Obsidian, pasted lists).
`musterbook import adapters` lists them with the inputs they accept.

Review first, apply second:
  musterbook import claude-code ~/.claude        stage a plan and print the diff (writes nothing to your memory)
  musterbook import apply                        write the NEW items of the latest plan
  musterbook import apply --only c-1a2b3c4d --resolve replace"
)]
pub struct ImportArgs {
    /// Source adapter (see `musterbook import adapters`)
    #[arg(required = true)]
    pub adapter: Option<String>,
    /// File or folder to read
    #[arg(required = true)]
    pub path: Option<PathBuf>,
    /// Preview only. This is the default for `import <adapter>`; accepted for clarity.
    #[arg(long)]
    pub dry_run: bool,
    /// markdown adapter, single file: auto | file | bullets | headings | paragraphs
    #[arg(long)]
    pub split: Option<String>,
    /// Print whole diffs and bodies instead of a short review
    #[arg(long)]
    pub full: bool,
    /// Print the plan as JSON
    #[arg(long)]
    pub json: bool,
    #[command(subcommand)]
    pub sub: Option<ImportSub>,
}

#[derive(Subcommand, Debug)]
pub enum ImportSub {
    /// Write items from a staged plan (human step; asks for confirmation)
    Apply {
        /// Plan id (default: the latest)
        plan: Option<String>,
        /// Comma-separated item ids. Without it only NEW items are written.
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
        /// For near duplicates and conflicts named in --only
        #[arg(long, value_enum, default_value = "new-file")]
        resolve: ResolveArg,
        /// Skip the confirmation prompt
        #[arg(long, short = 'y')]
        yes: bool,
        /// Show what would be written, change nothing
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    /// Show a staged plan again, or one item in full
    Show {
        plan: Option<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List staged plans
    List,
    /// Delete all staged plans
    Clean,
    /// List the adapters and the inputs they take
    Adapters,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
pub enum ResolveArg {
    NewFile,
    Replace,
}

pub fn run(store: &Store, a: ImportArgs) -> Result<i32> {
    match a.sub {
        Some(ImportSub::Adapters) => {
            for x in ADAPTERS {
                println!(
                    "{:12} {}\n{:12} input: {}   aliases: {}",
                    x.name,
                    x.summary,
                    "",
                    x.input,
                    x.aliases.join(", ")
                );
            }
        }
        Some(ImportSub::List) => {
            let plans = list_plans(store);
            if plans.is_empty() {
                println!("no staged plans");
            }
            for (id, _) in plans {
                if let Ok(p) = load_plan(store, Some(&id)) {
                    println!(
                        "{id}  {}  {} item(s), {} applied  ({} <- {})",
                        p.made_at,
                        p.items.len(),
                        p.applied.len(),
                        p.adapter,
                        p.input
                    );
                }
            }
        }
        Some(ImportSub::Clean) => println!("removed {} staged plan(s)", clean_plans(store)?),
        Some(ImportSub::Show { plan, id, json }) => {
            let p = load_plan(store, plan.as_deref())?;
            if let Some(k) = id {
                let it = p.item(&k)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(it)?);
                } else {
                    let mut one = p.clone();
                    one.items = vec![it.clone()];
                    one.skipped.clear();
                    print!("{}", render_text(&one, true));
                }
            } else if json {
                println!("{}", serde_json::to_string_pretty(&p)?);
            } else {
                print!("{}", render_text(&p, a.full));
            }
        }
        Some(ImportSub::Apply {
            plan,
            only,
            resolve,
            yes,
            dry_run,
            json,
        }) => {
            let p = load_plan(store, plan.as_deref())?;
            let opts = ApplyOpts {
                only: if only.is_empty() { None } else { Some(only) },
                resolve: Some(match resolve {
                    ResolveArg::NewFile => Resolve::NewFile,
                    ResolveArg::Replace => Resolve::Replace,
                }),
                dry_run,
            };
            if !dry_run {
                // preview what will be written, then ask a person
                let want = apply(
                    store,
                    Some(&p.id),
                    &ApplyOpts {
                        dry_run: true,
                        ..opts.clone()
                    },
                )?;
                if want.written.is_empty() {
                    println!("nothing to apply ({} skipped)", want.skipped.len());
                    for (id, why) in &want.skipped {
                        println!("  {id}: {why}");
                    }
                    return Ok(0);
                }
                if !yes {
                    if !std::io::stdin().is_terminal() {
                        return Err(Error::Invalid(
                            "apply needs a person: pass --yes, or run it in a terminal to confirm"
                                .into(),
                        ));
                    }
                    println!(
                        "about to write {} memor{} to {}:",
                        want.written.len(),
                        if want.written.len() == 1 { "y" } else { "ies" },
                        store.root.display()
                    );
                    for w in &want.written {
                        println!("  {}  {}", w.item, w.path);
                    }
                    print!("proceed? [y/N] ");
                    std::io::stdout().flush()?;
                    let mut s = String::new();
                    std::io::stdin().lock().read_line(&mut s)?;
                    if !s.trim().eq_ignore_ascii_case("y") {
                        println!("cancelled; nothing written");
                        return Ok(1);
                    }
                }
            }
            let r = apply(store, Some(&p.id), &opts)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
            } else {
                for w in &r.written {
                    println!(
                        "{} {}  {}",
                        if r.dry_run { "would write" } else { "wrote" },
                        w.item,
                        w.path
                    );
                }
                for (id, why) in &r.skipped {
                    println!("skipped {id}: {why}");
                }
                for (id, why) in &r.failed {
                    println!("failed  {id}: {why}");
                }
                println!(
                    "{} written, {} skipped, {} failed",
                    r.written.len(),
                    r.skipped.len(),
                    r.failed.len()
                );
            }
            if !r.failed.is_empty() {
                return Ok(1);
            }
        }
        None => {
            let adapter = a.adapter.expect("clap requires adapter");
            let path = a.path.expect("clap requires path");
            let plan = preview(
                store,
                &adapter,
                &path,
                &ParseOpts {
                    split: a.split,
                    ..Default::default()
                },
            )?;
            if a.json {
                println!("{}", serde_json::to_string_pretty(&json!({"plan": plan}))?);
            } else {
                print!("{}", render_text(&plan, a.full));
            }
        }
    }
    Ok(0)
}
