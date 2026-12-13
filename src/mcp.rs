use crate::search;
use crate::wiki::{Scope, WikiStore};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

const SERVER_NAME: &str = "agent-wiki";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

const INSTRUCTIONS: &str = "Local-first Markdown LLM Wiki memory server (~/.agent-wiki). \
    Use get_memory(slug, project) when you see a relevant slug in the SessionStart index, \
    or search_memory(query, project) to search. \
    Use add_memory for new topics, append_memory to add dated updates to an existing topic without rewriting it, \
    update_memory to replace obsolete content, delete_memory to move to OS Trash, and lint_wiki to verify links/indexes.";

pub fn run_stdio(store: &WikiStore) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line_res in stdin.lock().lines() {
        let line = line_res.map_err(|e| format!("stdin read error: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = jsonrpc_error(Value::Null, -32700, format!("Parse error: {e}"));
                write_json_line(&mut out, &err)?;
                continue;
            }
        };

        if let Some(resp) = handle_message(store, &req) {
            write_json_line(&mut out, &resp)?;
        }
    }
    Ok(())
}

fn write_json_line<W: Write>(w: &mut W, val: &Value) -> Result<(), String> {
    let s = serde_json::to_string(val).map_err(|e| format!("serialize error: {e}"))?;
    writeln!(w, "{s}").map_err(|e| format!("stdout write error: {e}"))?;
    w.flush().map_err(|e| format!("stdout flush error: {e}"))
}

pub fn handle_message(store: &WikiStore, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications (no id) produce no response
    let id = id?;

    let resp = match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-03-26");
            let protocol_version = match requested {
                "2024-11-05" | "2025-03-26" | "2025-06-18" => requested,
                _ => "2025-03-26",
            };
            jsonrpc_ok(
                id,
                json!({
                    "protocolVersion": protocol_version,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": SERVER_VERSION
                    },
                    "instructions": INSTRUCTIONS
                }),
            )
        }
        "ping" => jsonrpc_ok(id, json!({})),
        "tools/list" => jsonrpc_ok(id, json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(store, name, &args) {
                Ok(text) => jsonrpc_ok(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": text }],
                        "isError": false
                    }),
                ),
                Err(msg) => jsonrpc_ok(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": msg }],
                        "isError": true
                    }),
                ),
            }
        }
        other => jsonrpc_error(id, -32601, format!("Method not found: {other}")),
    };

    Some(resp)
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn jsonrpc_error(id: Value, code: i32, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    str_arg(args, key)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing required parameter '{key}'"))
}

fn call_tool(store: &WikiStore, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "add_memory" => {
            let slug = req_str(args, "slug")?;
            let summary = req_str(args, "summary")?;
            let content = req_str(args, "content")?;
            let scope = Scope::from_option(str_arg(args, "project"))?;
            let category = str_arg(args, "category");
            let note = store.add_note(&scope, slug, summary, content, category)?;
            serde_json::to_string_pretty(&note).map_err(|e| e.to_string())
        }
        "append_memory" => {
            let slug = req_str(args, "slug")?;
            let content = req_str(args, "content")?;
            let scope = Scope::from_option(str_arg(args, "project"))?;
            let summary = str_arg(args, "summary");
            let note = store.append_note(&scope, slug, content, summary)?;
            serde_json::to_string_pretty(&note).map_err(|e| e.to_string())
        }
        "get_memory" => {
            let slug = req_str(args, "slug")?;
            let scope = Scope::from_option(str_arg(args, "project"))?;
            let note = store.get_note(&scope, slug)?;
            serde_json::to_string_pretty(&note).map_err(|e| e.to_string())
        }
        "search_memory" => {
            let query = req_str(args, "query")?;
            let project = str_arg(args, "project");
            let top_k = args
                .get("top_k")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(10);
            let hits = search::search(store, query, project, top_k)?;
            serde_json::to_string_pretty(&json!({ "results": hits })).map_err(|e| e.to_string())
        }
        "list_memories" => {
            let project = str_arg(args, "project");
            let entries = store.list_entries(project)?;
            serde_json::to_string_pretty(&json!({ "results": entries })).map_err(|e| e.to_string())
        }
        "update_memory" => {
            let slug = req_str(args, "slug")?;
            let content = req_str(args, "content")?;
            let scope = Scope::from_option(str_arg(args, "project"))?;
            let summary = str_arg(args, "summary");
            let category = str_arg(args, "category");
            let note = store.update_note(&scope, slug, content, summary, category)?;
            serde_json::to_string_pretty(&note).map_err(|e| e.to_string())
        }
        "delete_memory" => {
            let slug = req_str(args, "slug")?;
            let scope = Scope::from_option(str_arg(args, "project"))?;
            let msg = store.delete_note(&scope, slug)?;
            serde_json::to_string_pretty(&json!({ "message": msg })).map_err(|e| e.to_string())
        }
        "lint_wiki" => {
            let project = str_arg(args, "project");
            let fix = args.get("fix").and_then(Value::as_bool).unwrap_or(true);
            let reports = store.lint(project, fix)?;
            serde_json::to_string_pretty(&json!({ "reports": reports })).map_err(|e| e.to_string())
        }
        other => Err(format!("unknown tool: {other}")),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "add_memory",
            "description": "Create a new Markdown memory page and automatically update index.md. Fails if slug already exists (use append_memory or update_memory instead).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slug": { "type": "string", "description": "Short kebab-case identifier (used as filename <slug>.md and [[slug]] wikilink target)." },
                    "summary": { "type": "string", "description": "One-line summary shown in index.md for fast session-start scanning." },
                    "content": { "type": "string", "description": "Full Markdown body (may include [[other-slug]] wikilinks)." },
                    "project": { "type": ["string", "null"], "description": "Project scope name (e.g. 'agent'). Omit or pass null for cross-project global memory." },
                    "category": { "type": ["string", "null"], "description": "Optional category (e.g. feedback, project, reference, user)." }
                },
                "required": ["slug", "summary", "content"]
            }
        },
        {
            "name": "append_memory",
            "description": "Append a dated update (auto-prefixed with YYYY-MM-DD if absent) to an existing memory page without rewriting prior history. Optionally updates the index.md summary.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slug": { "type": "string", "description": "Existing memory slug." },
                    "content": { "type": "string", "description": "New progress, correction, or note to append." },
                    "summary": { "type": ["string", "null"], "description": "Optional updated one-line summary for index.md." },
                    "project": { "type": ["string", "null"], "description": "Project scope name, or null for global." }
                },
                "required": ["slug", "content"]
            }
        },
        {
            "name": "get_memory",
            "description": "Read the full Markdown content and metadata of a memory page by slug.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slug": { "type": "string", "description": "Memory slug (with or without .md)." },
                    "project": { "type": ["string", "null"], "description": "Project scope name, or null for global." }
                },
                "required": ["slug"]
            }
        },
        {
            "name": "search_memory",
            "description": "Full-text BM25 search across wiki pages (supports Chinese and English). When project is provided, searches both that project and global memories; when omitted, searches all scopes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Keywords or natural language query." },
                    "project": { "type": ["string", "null"], "description": "Optional project scope filter (also includes global)." },
                    "top_k": { "type": "integer", "default": 10, "description": "Maximum number of results to return." }
                },
                "required": ["query"]
            }
        },
        {
            "name": "list_memories",
            "description": "List memory summaries. When project is given, returns that project plus global memories; when omitted, lists all scopes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": ["string", "null"], "description": "Optional project scope filter." }
                }
            }
        },
        {
            "name": "update_memory",
            "description": "Replace the full body of an existing memory page (use when old content is obsolete; prefer append_memory to preserve history).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slug": { "type": "string", "description": "Existing memory slug." },
                    "content": { "type": "string", "description": "Complete replacement Markdown body." },
                    "summary": { "type": ["string", "null"], "description": "Optional updated one-line summary for index.md." },
                    "category": { "type": ["string", "null"], "description": "Optional updated category." },
                    "project": { "type": ["string", "null"], "description": "Project scope name, or null for global." }
                },
                "required": ["slug", "content"]
            }
        },
        {
            "name": "delete_memory",
            "description": "Move a memory page to the OS Trash / Recycle Bin (recoverable) and remove it from index.md.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slug": { "type": "string", "description": "Existing memory slug." },
                    "project": { "type": ["string", "null"], "description": "Project scope name, or null for global." }
                },
                "required": ["slug"]
            }
        },
        {
            "name": "lint_wiki",
            "description": "Check wiki health: find broken [[wikilinks]], detect index.md drift, and rebuild index.md when fix=true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": { "type": ["string", "null"], "description": "Optional project scope (or 'global'). Omit to lint all scopes." },
                    "fix": { "type": "boolean", "default": true, "description": "Whether to rebuild drifted index.md files (default true)." }
                }
            }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn mcp_initialize_list_and_tool_calls() {
        let dir = std::env::temp_dir().join(format!("agent-wiki-mcp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = WikiStore::new(dir.clone());

        let init = handle_message(
            &store,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "agent-wiki");

        let tools = handle_message(
            &store,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        )
        .unwrap();
        assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 8);

        let add = handle_message(
            &store,
            &json!({
                "jsonrpc":"2.0","id":3,"method":"tools/call",
                "params":{"name":"add_memory","arguments":{
                    "slug":"mcp-test",
                    "summary":"MCP 写入测试",
                    "content":"第一段正文",
                    "project":"agent"
                }}
            }),
        )
        .unwrap();
        assert_eq!(add["result"]["isError"], false);

        let search_resp = handle_message(
            &store,
            &json!({
                "jsonrpc":"2.0","id":4,"method":"tools/call",
                "params":{"name":"search_memory","arguments":{"query":"正文","project":"agent"}}
            }),
        )
        .unwrap();
        let text = search_resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("mcp-test"));

        let _ = fs::remove_dir_all(&dir);
    }
}
