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
