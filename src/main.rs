use agent_wiki::hook::{self, HookClient};
use agent_wiki::wiki::{Scope, WikiStore};
use agent_wiki::{mcp, project, search};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "agent-wiki",
    version,
    about = "Minimalist, zero-dependency Rust CLI & stdio MCP for plain Markdown LLM wikis"
)]
struct Cli {
    /// Override wiki root directory (default: $AGENT_WIKI_DIR or ~/.agent-wiki)
    #[arg(long, global = true)]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run stdio MCP server (no daemon or port required)
    Mcp,

    /// Run SessionStart hook for agy, claude, or codex (reads JSON from stdin)
    Hook {
        /// Client type: agy | claude | codex
        client: String,
    },

    /// Resolve the project ID for a directory (default: current directory)
    Project {
        #[arg(long)]
        cwd: Option<PathBuf>,
    },

    /// Create a new memory page and update index.md
    Add {
        slug: String,
        #[arg(long)]
        summary: String,
        #[arg(long)]
        content: String,
        #[arg(short, long)]
        project: Option<String>,
        #[arg(short, long)]
        category: Option<String>,
    },

    /// Append a dated note to an existing memory page
    Append {
        slug: String,
        #[arg(long)]
        content: String,
        #[arg(long)]
        summary: Option<String>,
        #[arg(short, long)]
        project: Option<String>,
    },

    /// Read a memory page by slug
    Get {
        slug: String,
        #[arg(short, long)]
        project: Option<String>,
    },

    /// Replace the body of an existing memory page
    Update {
        slug: String,
        #[arg(long)]
        content: String,
        #[arg(long)]
        summary: Option<String>,
        #[arg(short, long)]
        category: Option<String>,
        #[arg(short, long)]
        project: Option<String>,
    },

    /// Move a memory page to OS Trash and update index.md
    Delete {
        slug: String,
        #[arg(short, long)]
        project: Option<String>,
    },

    /// List memory index entries
    List {
        #[arg(short, long)]
        project: Option<String>,
    },

    /// Search memories using local BM25 full-text search
    Search {
        query: String,
        #[arg(short, long)]
        project: Option<String>,
        #[arg(short = 'k', long, default_value_t = 10)]
        top_k: usize,
    },

    /// Check broken [[wikilinks]] and index.md drift
    Lint {
        #[arg(short, long)]
        project: Option<String>,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        fix: bool,
    },

    /// Import memories from a Claude Code memory/ directory
    MigrateClaude {
        /// Path to ~/.claude/projects/<slug>/memory
        source_dir: PathBuf,
        #[arg(short, long)]
        project: Option<String>,
        #[arg(long)]
        overwrite: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let store = WikiStore::new(cli.root.unwrap_or_else(WikiStore::default_root));

    match run(cli.command, &store) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print_json<T: serde::Serialize>(val: &T) -> Result<(), String> {
    let s = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    println!("{s}");
    Ok(())
}

fn run(cmd: Commands, store: &WikiStore) -> Result<(), String> {
    match cmd {
        Commands::Mcp => mcp::run_stdio(store),
        Commands::Hook { client } => {
            let c = HookClient::parse(&client)?;
            println!("{}", hook::run_hook(store, c));
            Ok(())
        }
        Commands::Project { cwd } => {
            let dir = match cwd {
                Some(p) => p,
                None => std::env::current_dir().map_err(|e| e.to_string())?,
            };
            println!("{}", project::resolve_project_id(&dir));
            Ok(())
        }
        Commands::Add {
            slug,
            summary,
            content,
            project,
            category,
        } => {
            let scope = Scope::from_option(project.as_deref())?;
            let note = store.add_note(&scope, &slug, &summary, &content, category.as_deref())?;
            print_json(&note)
        }
        Commands::Append {
            slug,
            content,
            summary,
            project,
        } => {
            let scope = Scope::from_option(project.as_deref())?;
            let note = store.append_note(&scope, &slug, &content, summary.as_deref())?;
            print_json(&note)
        }
        Commands::Get { slug, project } => {
            let scope = Scope::from_option(project.as_deref())?;
            let note = store.get_note(&scope, &slug)?;
            print_json(&note)
        }
        Commands::Update {
            slug,
            content,
            summary,
            category,
            project,
        } => {
            let scope = Scope::from_option(project.as_deref())?;
            let note = store.update_note(
                &scope,
                &slug,
                &content,
                summary.as_deref(),
                category.as_deref(),
            )?;
            print_json(&note)
        }
        Commands::Delete { slug, project } => {
            let scope = Scope::from_option(project.as_deref())?;
            let msg = store.delete_note(&scope, &slug)?;
            println!("{msg}");
            Ok(())
        }
        Commands::List { project } => {
            let entries = store.list_entries(project.as_deref())?;
            print_json(&entries)
        }
        Commands::Search {
            query,
            project,
            top_k,
        } => {
            let hits = search::search(store, &query, project.as_deref(), top_k)?;
            print_json(&hits)
        }
        Commands::Lint { project, fix } => {
            let reports = store.lint(project.as_deref(), fix)?;
            print_json(&reports)
        }
        Commands::MigrateClaude {
            source_dir,
            project,
            overwrite,
        } => {
            let scope = Scope::from_option(project.as_deref())?;
            let report = store.migrate_claude_dir(&source_dir, &scope, overwrite)?;
            print_json(&report)
        }
    }
}
