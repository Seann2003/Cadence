use crate::Result;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_index(dir, args, None)
}
pub(super) fn git_index(dir: &Path, args: &[&str], index: Option<&Path>) -> Result<String> {
    let mut cmd = Command::new("/usr/bin/git");
    // Don't let a parent shell's index or checkout override the selected worktree.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    if let Some(index) = index {
        cmd.env("GIT_INDEX_FILE", index);
    }
    let mut child = cmd
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--no-replace-objects",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "submodule.recurse=false",
        ])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().unwrap();
    let mut bytes = Vec::new();
    // Drain diagnostics even when Git is producing a large patch.
    let err = child.stderr.take().unwrap();
    let diagnostics = std::thread::spawn(move || {
        let mut b = Vec::new();
        let mut err = err;
        let _ = (&mut err).take(16384).read_to_end(&mut b);
        let _ = std::io::copy(&mut err, &mut std::io::sink());
        b
    });
    let read = (&mut out).take(1024 * 1024 + 1).read_to_end(&mut bytes);
    drop(out);
    let status = child.wait().map_err(|e| e.to_string())?;
    let err = diagnostics.join().unwrap_or_default();
    read.map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("Output exceeds 1 MiB. Inspect this worktree in Terminal.".into());
    }
    if !status.success() {
        if args.first() == Some(&"merge-tree") && status.code() == Some(1) {
            return Err(format!(
                "Merge conflict. Resolve in the task worktree.\n{}",
                String::from_utf8_lossy(&bytes)
            ));
        }
        return Err(format!(
            "Git failed. {}",
            String::from_utf8_lossy(&err).trim()
        ));
    }
    Ok(String::from_utf8(bytes)
        .map_err(|_| "Non-UTF-8 Git output. Inspect in Terminal.")?
        .trim_end_matches('\n')
        .to_string())
}

pub fn checkout_root(path: &Path) -> Result<String> {
    let root = git(path, &["rev-parse", "--show-toplevel"])?;
    let dir = Path::new(&root).canonicalize().map_err(|e| e.to_string())?;
    dir.into_os_string()
        .into_string()
        .map_err(|_| "This path isn't valid UTF-8.".into())
}
pub fn root(path: &Path) -> Result<String> {
    let repo = checkout_root(path)?;
    head(&repo).map_err(|_| "Select a Git repository with at least one commit.")?;
    Ok(repo)
}
pub fn head(repo: &str) -> Result<String> {
    git(Path::new(repo), &["rev-parse", "--verify", "HEAD^{commit}"])
}
pub fn branch(id: &str) -> String {
    format!("cadence/{id}")
}
pub fn create(repo: &str, path: &Path, id: &str, base: &str) -> Result<()> {
    if path.exists() {
        return Err("Worktree path already exists.".into());
    }
    git(
        Path::new(repo),
        &[
            "worktree",
            "add",
            "-b",
            &branch(id),
            "--",
            path.to_str().ok_or("Invalid worktree path")?,
            base,
        ],
    )?;
    verify(repo, path, id)
}
pub fn verify(repo: &str, path: &Path, id: &str) -> Result<()> {
    let common = |dir: &Path| -> Result<PathBuf> {
        Path::new(&git(
            dir,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?)
        .canonicalize()
        .map_err(|e| e.to_string())
    };
    if path
        .canonicalize()
        .map_err(|_| "The task worktree is missing.")?
        != path
        || Path::new(&root(path)?) != path
        || path == Path::new(repo)
        || crate::projects::git_marker(Path::new(repo))?.is_none()
        || common(path)? != common(Path::new(repo))?
        || git(path, &["symbolic-ref", "--short", "HEAD"])? != branch(id)
    {
        return Err("The worktree, repository or task branch changed. No agent started.".into());
    }
    Ok(())
}
pub fn diff(path: &Path, base: &str) -> Result<String> {
    let patch = git(
        path,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            base,
            "--",
        ],
    )?;
    let new = git(path, &["ls-files", "--others", "--exclude-standard"])?;
    if new.is_empty() {
        Ok(patch)
    } else {
        Ok(format!(
            "Untracked files (contents excluded)\n{new}\n\n{patch}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ten_isolated_checkouts_and_dirty_source() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let source = dir.join("project with spaces");
        std::fs::create_dir(&source).unwrap();
        git(&source, &["init", "-b", "main"]).unwrap();
        let filename = source.join("shared");
        std::fs::write(&filename, "base").unwrap();
        git(&source, &["add", "shared"]).unwrap();
        git(
            &source,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-m",
                "base",
            ],
        )
        .unwrap();
        std::fs::write(&filename, "mine").unwrap();
        let repo = root(&source).unwrap();
        let base = head(&repo).unwrap();
        for j in 0..10 {
            let id = j.to_string();
            let path = dir.join(format!("task {j}"));
            create(&repo, &path, &id, &base).unwrap();
            assert!(create(&repo, &path, &id, &base).is_err());
            assert_eq!(
                std::fs::read_to_string(path.join("shared")).unwrap(),
                "base"
            );
            std::fs::write(path.join("shared"), &id).unwrap();
            assert!(diff(&path, &base).unwrap().contains(&format!("+{id}")));
            assert!(verify(&repo, &path, "other").is_err());
        }
        assert_eq!(std::fs::read_to_string(filename).unwrap(), "mine");
        assert_eq!(
            git(&source, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
            "main"
        );
        assert_eq!(git(&source, &["show", ":shared"]).unwrap(), "base");
    }
}
