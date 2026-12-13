use agent_wiki::search::search;
use agent_wiki::wiki::{Scope, WikiStore};
use std::fs;

#[test]
fn bm25_finds_chinese_and_english_notes() {
    let dir = std::env::temp_dir().join(format!("agent-wiki-search-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = WikiStore::new(dir.clone());
    let proj = Scope::Project("agent".to_string());

    store
        .add_note(
            &proj,
            "no-co-authored-by",
            "Never add Co-Authored-By lines to git commits or PRs",
            "Do not add Co-Authored-By trailers to commits.",
            Some("feedback"),
        )
        .unwrap();
    store
        .add_note(
            &proj,
            "test-server-deploy",
            "测试服务器位置和发版流程",
            "2026-12-09 起测试环境迁到 1.94.218.135，手动 compose 先设置 IMAGE_TAG。",
            Some("reference"),
        )
        .unwrap();
    store
        .add_note(
            &Scope::Global,
            "trash-only",
            "删文件一律走回收站",
            "禁止使用 rm -rf，统一用 trash。",
            Some("feedback"),
        )
        .unwrap();

    let zh = search(&store, "测试服务器发版流程", Some("agent"), 5).unwrap();
    assert_eq!(zh[0].slug, "test-server-deploy");

    let en = search(&store, "Co-Authored-By git commit", Some("agent"), 5).unwrap();
    assert_eq!(en[0].slug, "no-co-authored-by");

    let gl = search(&store, "回收站 trash", Some("agent"), 5).unwrap();
    assert_eq!(gl[0].slug, "trash-only");
    assert_eq!(gl[0].project, None);

    let _ = fs::remove_dir_all(&dir);
}
