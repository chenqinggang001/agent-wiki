use agent_wiki::hook::{HookClient, build_hook_json};
use agent_wiki::wiki::{Scope, WikiStore};
use serde_json::{Value, json};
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
