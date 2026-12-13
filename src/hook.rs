use crate::project::resolve_project_id;
use crate::wiki::{Scope, WikiStore};
use serde_json::{Value, json};
use std::io::{self, Read};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookClient {
    Agy,
    Claude,
    Codex,
}

impl HookClient {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "agy" | "antigravity" => Ok(HookClient::Agy),
            "claude" | "cc" | "claude-code" => Ok(HookClient::Claude),
            "codex" | "cx" => Ok(HookClient::Codex),
            other => Err(format!(
                "unsupported hook client '{other}'; expected one of: agy, claude, codex"
            )),
        }
    }
}

pub fn run_hook(store: &WikiStore, client: HookClient) -> String {
    let mut raw = String::new();
    let _ = io::stdin().read_to_string(&mut raw);
    let payload: Value = serde_json::from_str(raw.trim()).unwrap_or_else(|_| json!({}));
    build_hook_json(store, client, &payload)
}

pub fn build_hook_json(store: &WikiStore, client: HookClient, payload: &Value) -> String {
    let cwd = resolve_cwd(client, payload);
    let project_id = resolve_project_id(&cwd);
    let text = render_session_context(store, &project_id);

    let out = match client {
        HookClient::Agy => json!({
            "injectSteps": [
                {
                    "systemMessage": {
                        "systemMessage": text
                    }
                }
            ]
        }),
        HookClient::Claude | HookClient::Codex => json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": text
            }
        }),
    };

    serde_json::to_string(&out).unwrap_or_else(|_| "{}".to_string())
}

fn resolve_cwd(client: HookClient, payload: &Value) -> PathBuf {
    if client == HookClient::Agy {
        if let Some(ws) = payload
            .get("workspacePaths")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            return PathBuf::from(ws);
        }
    }

    if let Some(cwd) = payload
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        return PathBuf::from(cwd);
    }

    if client == HookClient::Claude {
        if let Ok(dir) = std::env::var("CLAUDE_PROJECT_DIR") {
            if !dir.trim().is_empty() {
                return PathBuf::from(dir);
            }
        }
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn render_session_context(store: &WikiStore, project_id: &str) -> String {
    let proj_scope = Scope::Project(project_id.to_string());
    let proj_index = store.read_index_raw(&proj_scope);
    let global_index = store.read_index_raw(&Scope::Global);

    let mut sections = vec![
        "## Agent Wiki 记忆目录".to_string(),
        format!(
            "当前项目记忆域：`project=\"{project_id}\"`（跨项目通用记忆不填 `project`）。需要某篇详情时直接调 `get_memory(slug, project)` 或 `search_memory`。"
        ),
    ];

    if let Some(idx) = proj_index {
        let count = idx.lines().filter(|l| !l.trim().is_empty()).count();
        sections.push(format!("\n### 项目记忆（{project_id}，{count} 条）\n{}", idx.trim_end()));
    }

    if let Some(idx) = global_index {
        let count = idx.lines().filter(|l| !l.trim().is_empty()).count();
        sections.push(format!("\n### 全局记忆（{count} 条）\n{}", idx.trim_end()));
    }

    sections.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn hook_formats_for_agy_claude_codex() {
        let dir = std::env::temp_dir().join(format!("agent-wiki-hook-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let ws = dir.join("my-proj");
        fs::create_dir_all(&ws).unwrap();

        let store = WikiStore::new(dir.join("wiki"));
        store
            .add_note(
                &Scope::Project("my-proj".to_string()),
                "rule-one",
                "第一条项目记忆摘要",
                "详细内容",
                None,
            )
            .unwrap();

        let agy_raw = build_hook_json(
            &store,
            HookClient::Agy,
            &json!({"workspacePaths": [ws.to_str().unwrap()]}),
        );
        let agy_val: Value = serde_json::from_str(&agy_raw).unwrap();
        let agy_msg = agy_val["injectSteps"][0]["systemMessage"]["systemMessage"]
            .as_str()
            .unwrap();
        assert!(agy_msg.contains("project=\"my-proj\""));
        assert!(agy_msg.contains("[[rule-one]] — 第一条项目记忆摘要"));

        let cc_raw = build_hook_json(
            &store,
            HookClient::Claude,
            &json!({"cwd": ws.to_str().unwrap()}),
        );
        let cc_val: Value = serde_json::from_str(&cc_raw).unwrap();
        assert_eq!(cc_val["hookSpecificOutput"]["hookEventName"], "SessionStart");
        assert!(cc_val["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("rule-one"));

        let _ = fs::remove_dir_all(&dir);
    }
}
