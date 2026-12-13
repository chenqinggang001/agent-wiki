use agent_wiki::mcp::handle_message;
use agent_wiki::wiki::WikiStore;
use serde_json::json;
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
