use agent_wiki::wiki::{Scope, WikiStore};
use std::fs;
use std::path::PathBuf;

fn temp_store(label: &str) -> (WikiStore, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "agent-wiki-store-{}-{}",
        label,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    (WikiStore::new(dir.clone()), dir)
}

#[test]
fn crud_append_and_lint_roundtrip() {
    let (store, dir) = temp_store("crud");
    let scope = Scope::Project("demo".to_string());

    let added = store
        .add_note(
            &scope,
            "deploy-guide",
            "部署指南：含端口与重启步骤",
            "服务器在 10.0.0.1，关联 [[missing-link]]。",
            Some("reference"),
        )
        .unwrap();
    assert_eq!(added.slug, "deploy-guide");
    assert!(store.read_index_raw(&scope).unwrap().contains("deploy-guide"));

    // Append without date -> auto-prefixed
    let appended = store
        .append_note(&scope, "deploy-guide", "升级到新版本", Some("部署指南：已升级新版"))
        .unwrap();
    assert!(appended
        .content
        .contains(&format!("- {}: 升级到新版本", WikiStore::today())));
    assert_eq!(appended.summary, "部署指南：已升级新版");

    // Append with explicit date -> no duplicate prefix
    let appended2 = store
        .append_note(&scope, "deploy-guide", "- 2026-12-13: 二次确认", None)
        .unwrap();
    assert!(appended2.content.contains("- 2026-12-13: 二次确认"));
    assert!(!appended2.content.contains(": - 2026-12-13"));

    // Lint detects broken wikilink
    let reports = store.lint(Some("demo"), true).unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].broken_links.len(), 1);
    assert_eq!(reports[0].broken_links[0].target_slug, "missing-link");

    // Update works
    let updated = store
        .update_note(&scope, "deploy-guide", "新版正文", None, None)
        .unwrap();
    assert_eq!(updated.content, "新版正文");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migrate_claude_preserves_nested_metadata() {
    let (store, dir) = temp_store("migrate");
    let src = dir.join("claude_src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("MEMORY.md"), "- [test](test-note.md) — index\n").unwrap();
    fs::write(
        src.join("test-note.md"),
        "---\nname: test-note\ndescription: 示例摘要\nmetadata:\n  node_type: memory\n  type: feedback\n  modified: 2026-11-06T09:12:52.655Z\n---\n\n正文内容\n",
    )
    .unwrap();

    let scope = Scope::Project("agent".to_string());
    let rep = store.migrate_claude_dir(&src, &scope, false).unwrap();
    assert_eq!(rep.imported, 1);
    let note = store.get_note(&scope, "test-note").unwrap();
    assert_eq!(note.summary, "示例摘要");
    assert_eq!(note.category.as_deref(), Some("feedback"));
    assert_eq!(note.updated, "2026-11-06");
    assert_eq!(note.content, "正文内容");

    let _ = fs::remove_dir_all(&dir);
}
