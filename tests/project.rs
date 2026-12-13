use agent_wiki::project::resolve_project_id;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temp_dir(label: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "agent-wiki-proj-test-{}-{}",
        label,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn non_git_uses_folder_name() {
    let dir = temp_dir("nongit").join("my-workspace");
    fs::create_dir_all(&dir).unwrap();
    assert_eq!(resolve_project_id(&dir), "my-workspace");
    let _ = fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn git_subdir_and_worktree_resolve_to_main_repo() {
    let base = temp_dir("git");
    let repo = base.join("demo-repo");
    let sub = repo.join("packages").join("api");
    fs::create_dir_all(&sub).unwrap();

    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status()
        .unwrap();
    assert!(status.success());

    let _ = Command::new("git")
        .args(["config", "user.email", "test@example.com"])
        .current_dir(&repo)
        .status();
    let _ = Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&repo)
        .status();
    fs::write(repo.join("README.md"), "hi\n").unwrap();
    let _ = Command::new("git")
        .args(["add", "."])
        .current_dir(&repo)
        .status();
    let commit_ok = Command::new("git")
        .args(["commit", "-q", "-m", "init"])
        .current_dir(&repo)
        .status()
        .unwrap()
        .success();
    assert!(commit_ok);

    assert_eq!(resolve_project_id(&sub), "demo-repo");

    let wt = base.join("demo-repo-feature");
    let wt_ok = Command::new("git")
        .args(["worktree", "add", "-q", "-b", "feat", wt.to_str().unwrap()])
        .current_dir(&repo)
        .status()
        .unwrap()
        .success();
    assert!(wt_ok);
    assert_eq!(resolve_project_id(&wt), "demo-repo");

    let _ = fs::remove_dir_all(&base);
}
