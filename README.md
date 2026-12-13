# agent-wiki

Minimalist, zero-dependency alternative to Claude Memory — a single **~1 MB Rust CLI & stdio MCP** that manages plain Markdown LLM wikis shared across **Claude Code**, **Codex**, and **Antigravity (`agy`)**.

> No daemon, no ports, no Docker, no Postgres, no external LLM or embedding API keys.  
> Just plain Markdown files you own (Obsidian & Git ready).

## Why

- **One binary, zero background services**: `agent-wiki mcp` runs on-demand over stdio and exits with the session.
- **Summary + body separation**: Every topic page has frontmatter `description` synced automatically into a concise `index.md` (`- [[slug]] — summary`).
- **Dated compounding history**: `append_memory` auto-prefixes `YYYY-MM-DD` entries to existing pages without rewriting prior context.
- **Session-start context injection**: `agent-wiki hook <agy|claude|codex>` resolves the project ID automatically (Git main repo name including worktrees, or folder name for non-Git directories) and injects `index.md` in ~20ms.
- **Local CJK + English BM25 search**: Fast full-text search across slugs, summaries, and Markdown bodies without vector DBs.
- **Safe deletion & concurrency**: Advisory file locking + atomic writes; `delete_memory` moves files to the OS Trash / Recycle Bin.

## Directory Layout

Default root is `~/.agent-wiki` (override via `AGENT_WIKI_DIR` or `--root`):

```text
~/.agent-wiki/
├── global/
│   ├── index.md
│   └── <slug>.md
└── projects/
    └── <project>/
        ├── index.md
        └── <slug>.md
```

Each page uses standard YAML frontmatter compatible with Obsidian:

```markdown
---
name: deploy-guide
description: Production deployment workflow and host pointers
category: reference
updated: 2026-12-13
---

Main notes with [[other-slug]] wikilinks.

- 2026-12-13: Appended dated update.
```

## Install

### Via npm (no Rust required)

```bash
npm install -g @chenqinggang/agent-wiki
```

Or run directly with `npx`:

```bash
npx -y @chenqinggang/agent-wiki mcp
```

### From source (Rust)

```bash
cargo install --path .
```

## MCP Tools (`agent-wiki mcp`)

| Tool | Purpose |
| --- | --- |
| `add_memory` | Create `<slug>.md` with a one-line `summary` and rebuild `index.md` |
| `append_memory` | Append a dated `YYYY-MM-DD` update to an existing page (optionally updating `summary`) |
| `get_memory` | Read a page by `slug` |
| `search_memory` | Local BM25 search across project + global (or all scopes) |
| `list_memories` | List index summaries |
| `update_memory` | Replace an obsolete page body and refresh `index.md` |
| `delete_memory` | Move a page to OS Trash and remove it from `index.md` |
| `lint_wiki` | Detect broken `[[wikilinks]]` and rebuild drifted `index.md` |

## Client Setup

### Antigravity CLI (`agy`)

`~/.gemini/config/mcp_config.json`:
```json
{
  "mcpServers": {
    "agent-wiki": {
      "command": "agent-wiki",
      "args": ["mcp"]
    }
  }
}
```

`~/.gemini/config/hooks.json`:
```json
{
  "agent-wiki-session-context": {
    "SessionStart": [
      { "type": "command", "command": "agent-wiki hook agy", "timeout": 5 }
    ]
  }
}
```

### Claude Code

`~/.claude.json`:
```json
{
  "mcpServers": {
    "agent-wiki": {
      "type": "stdio",
      "command": "agent-wiki",
      "args": ["mcp"]
    }
  }
}
```

`~/.claude/settings.json` (`hooks.SessionStart`):
```json
{
  "hooks": [
    { "type": "command", "command": "agent-wiki hook claude", "timeout": 5 }
  ]
}
```

### Codex

`~/.codex/config.toml`:
```toml
[mcp_servers.agent-wiki]
command = "agent-wiki"
args = ["mcp"]
```

`~/.codex/hooks.json` (`hooks.SessionStart`):
```json
{
  "hooks": [
    { "type": "command", "command": "agent-wiki hook codex", "timeout": 5 }
  ]
}
```

## CLI Usage

```bash
# Migrate an existing Claude Code project memory directory
agent-wiki migrate-claude ~/.claude/projects/<project-slug>/memory --project my-project

# Check links and rebuild index.md
agent-wiki lint --project my-project

# Search / list / read / append from terminal
agent-wiki search "deploy" --project my-project
agent-wiki list --project my-project
agent-wiki get deploy-guide --project my-project
agent-wiki append deploy-guide --project my-project --content "Switched to blue-green deploy"

# Check resolved project ID for current working directory
agent-wiki project
```

## Sync Across Machines

Initialize `~/.agent-wiki` as a private Git repository (or open it directly as an Obsidian vault):

```bash
cd ~/.agent-wiki && git init
```

## License

MIT
