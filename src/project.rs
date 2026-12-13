use std::path::{Path, PathBuf};
use std::process::Command;

/// Resolve a stable short project identifier from a working directory:
/// - Inside a Git repository (including worktrees): the main repository directory name.
/// - Outside a Git repository: the working directory's folder name.
pub fn resolve_project_id(cwd: &Path) -> String {
    let abs_cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());

    if let Some(git_name) = resolve_git_main_repo_name(&abs_cwd) {
        return git_name;
    }

    abs_cwd
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("default")
        .to_string()
}

fn resolve_git_main_repo_name(abs_cwd: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(abs_cwd)
        .args(["rev-parse", "--git-common-dir", "--show-toplevel"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8(output.stdout).ok()?;
    let mut lines = stdout.lines().map(str::trim).filter(|l| !l.is_empty());
    let common_dir = lines.next()?;
    let toplevel = lines.next()?;

    let common_path = {
        let p = PathBuf::from(common_dir);
        let joined = if p.is_absolute() { p } else { abs_cwd.join(p) };
        joined.canonicalize().unwrap_or(joined)
    };

    if common_path.file_name().and_then(|s| s.to_str()) == Some(".git") {
        if let Some(name) = common_path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
        {
            return Some(name.to_string());
        }
    }

    let top_path = PathBuf::from(toplevel);
    let top_canon = top_path.canonicalize().unwrap_or(top_path);
    top_canon
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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

        // Create an initial commit so git worktree add works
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
}
