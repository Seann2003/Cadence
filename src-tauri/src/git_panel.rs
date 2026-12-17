//! Project checkout and task checkout are separate Git targets. Never repoint a task.
use crate::{
    err,
    integration::{check_operation, clean, freeze, patch, target_branch},
    projects,
    store::redact,
    workspace::{git, git_index},
    Desktop, Result, Shared,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tauri::State;

pub fn project(state: &Desktop, repo: &str) -> Result<()> {
    let known: bool = state
        .db
        .lock()
        .unwrap()
        .0
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE path=?1
         AND NOT EXISTS(SELECT 1 FROM local_projects WHERE repo=?1))",
            [repo],
            |r| r.get(0),
        )
        .map_err(err)?;
    if !known || projects::local_stamp(repo)?.is_some() {
        return Err("Select a registered Git repository.".into());
    }
    Ok(())
}

pub fn slug(url: &str) -> Option<String> {
    let path = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .into_iter()
    .find_map(|p| url.strip_prefix(p))?
    .trim_end_matches('/');
    let name = path.strip_suffix(".git").unwrap_or(path);
    projects::remote("github", name).ok()?;
    Some(name.to_owned())
}

pub fn github(path: &Path) -> Option<String> {
    slug(&git(path, &["remote", "get-url", "origin"]).ok()?)
}

#[derive(Deserialize)]
pub struct Target {
    repo: String,
    id: Option<String>,
}
impl Target {
    fn path(&self, state: &Desktop, write: bool) -> Result<PathBuf> {
        project(state, &self.repo)?;
        let Some(id) = self.id.as_ref() else {
            return Ok(PathBuf::from(&self.repo));
        };
        let task = state.task(id)?;
        if task.local || task.repo != self.repo {
            return Err("Task and repository do not match.".into());
        }
        if write
            && !matches!(
                task.status.as_str(),
                "Finished" | "Ready" | "Stopped" | "Interrupted" | "Failed"
            )
        {
            return Err("Stop this task and check its workspace first.".into());
        }
        if task.cleaned && !write {
            return Err("Open Git to restore the retained branch.".into());
        }
        if write {
            state.restore(&task)?
        }
        state.path(&task)
    }
}

#[derive(Serialize)]
pub struct Status {
    branch: String,
    origin: Option<String>,
    base: String,
    added: u64,
    removed: u64,
    new_files: usize,
    branches: Vec<String>,
    remotes: Vec<String>,
    #[serde(skip)]
    tree: String,
    #[serde(skip)]
    staged: String,
    head: String,
    ahead: u64,
    dirty: bool,
    pushable: bool,
    key: String,
    diff: String,
    changes: String,
    commits: String,
    blocked: Option<String>,
}

fn rev(path: &Path, name: &str) -> Result<String> {
    git(
        path,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{name}^{{commit}}"),
        ],
    )
}

fn status(path: &Path, detail: bool) -> Result<Status> {
    let branch = target_branch(path)?;
    let head = rev(path, "HEAD")?;
    let origin = github(path);
    let pushable = origin.is_some()
        && git(path, &["remote", "get-url", "--push", "--all", "origin"])
            .ok()
            .and_then(|u| slug(&u))
            == origin
        && git(path, &["config", "--bool", "remote.origin.mirror"]).as_deref() != Ok("true");
    let remote = format!("refs/remotes/origin/{branch}");
    let upstream = rev(path, &remote).ok();
    let base_ref = if upstream.is_some() {
        remote
    } else {
        git(path, &["symbolic-ref", "refs/remotes/origin/HEAD"])
            .ok()
            .filter(|v| v.starts_with("refs/remotes/origin/") && rev(path, v).is_ok())
            .or_else(|| {
                [
                    "refs/remotes/origin/main",
                    "refs/remotes/origin/master",
                    "refs/heads/main",
                ]
                .into_iter()
                .find(|name| rev(path, name).is_ok())
                .map(str::to_string)
            })
            .unwrap_or_else(|| "HEAD".into())
    };
    let base = base_ref
        .trim_start_matches("refs/remotes/")
        .trim_start_matches("refs/heads/")
        .to_string();
    let base_tip = rev(path, &base_ref)?;
    let ancestor = git(path, &["merge-base", &base_tip, &head])?;
    let new_files = git(path, &["ls-files", "-z", "--others", "--exclude-standard"])?
        .split_terminator('\0')
        .count();
    let candidate = if detail {
        check_operation(path)?;
        Some(freeze(path)?)
    } else {
        None
    };
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--numstat",
        "--no-renames",
        &ancestor,
    ];
    if let Some(tree) = &candidate {
        args.push(tree)
    }
    args.push("--");
    let (mut added, mut removed) = (0, 0);
    for line in git(path, &args)?.lines() {
        let mut cols = line.split('\t');
        added += cols.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        removed += cols.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    }
    let ahead = git(
        path,
        &["rev-list", "--count", &format!("{ancestor}..{head}")],
    )?
    .parse()
    .map_err(err)?;
    let mut info = Status {
        branch,
        origin,
        base,
        added,
        removed,
        new_files,
        branches: vec![],
        remotes: vec![],
        tree: String::new(),
        staged: String::new(),
        head,
        ahead,
        dirty: false,
        pushable,
        key: String::new(),
        diff: String::new(),
        changes: String::new(),
        commits: String::new(),
        blocked: None,
    };
    if let Some(tree) = candidate {
        info.branches = git(
            path,
            &["for-each-ref", "--format=%(refname:strip=2)", "refs/heads/"],
        )?
        .lines()
        .map(String::from)
        .collect();
        info.remotes = git(
            path,
            &[
                "for-each-ref",
                "--format=%(refname:strip=3)",
                "refs/remotes/origin/",
            ],
        )?
        .lines()
        .filter(|name| *name != "HEAD")
        .map(String::from)
        .collect();
        info.diff = patch(path, &ancestor, &tree)?;
        info.changes = patch(path, &info.head, &tree)?;
        info.dirty = !info.changes.is_empty();
        info.commits = git(
            path,
            &[
                "log",
                "--oneline",
                "--no-decorate",
                "-50",
                &format!("{ancestor}..{}", info.head),
            ],
        )?;
        let staged = git(path, &["write-tree"])?;
        let tracked = git(path, &["rev-parse", "HEAD^{tree}"])?;
        if staged != tracked && staged != tree {
            info.blocked = Some("Finish staging or unstage your changes in Terminal first.".into());
        }
        for from in [&ancestor, &info.head] {
            let names = git(
                path,
                &[
                    "diff",
                    "--name-only",
                    "-z",
                    "--no-renames",
                    from,
                    &tree,
                    "--",
                ],
            )?;
            if let Err(e) = projects::check_files(&names) {
                info.blocked = Some(e)
            }
        }
        for text in [&info.changes, &info.diff] {
            if redact(text) != *text
                || text
                    .lines()
                    .any(|l| l.starts_with("Binary files ") || l.contains(" 160000"))
            {
                info.blocked = Some(
                    "Check possible credentials, binary files or submodules in Terminal.".into(),
                );
            }
        }
        info.key = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&(
                    &path,
                    &info.branch,
                    &info.head,
                    &info.origin,
                    &base_tip,
                    &tree,
                    &staged,
                    &info.branches,
                    &info.remotes
                ))
                .map_err(err)?
            )
        );
        info.tree = tree;
        info.staged = staged;
    }
    Ok(info)
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    Remote,
    Summary,
    Preview,
    Fetch {
        origin: String,
    },
    Switch {
        branch: String,
        create: bool,
        track: bool,
        key: String,
    },
    Publish {
        key: String,
        message: Option<String>,
        push: bool,
    },
}

fn publish(path: &Path, info: &Status, message: Option<String>, push: bool) -> Result<String> {
    if let Some(e) = &info.blocked {
        return Err(e.clone());
    }
    if push && !info.pushable {
        return Err("Push requires one matching GitHub origin and push destination.".into());
    }
    // A net diff can hide credentials added in one commit and removed later.
    if push {
        check_outgoing(path, &info.head)?;
    }
    let mut tip = info.head.clone();
    if let Some(msg) = message {
        let msg = msg.trim();
        if !info.dirty
            || msg.is_empty()
            || msg.len() > 4096
            || msg.contains('\0')
            || redact(msg) != msg
        {
            return Err(
                "Enter a commit message without credentials and review local edits.".into(),
            );
        }
        let tree = &info.tree;
        let mut args = vec!["commit-tree", tree, "-p", &tip, "-m", msg];
        if git(path, &["config", "--bool", "commit.gpgSign"]).as_deref() == Ok("true") {
            args.push("-S");
        }
        let commit = git(path, &args)?;
        // Follow Git's index.lock convention. Prepare the updated index before
        // moving the ref. Never reset another writer's staging or touch files.
        let index = PathBuf::from(git(
            path,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )?);
        let lock = tempfile::Builder::new()
            .prefix("index.lock")
            .rand_bytes(0)
            .tempfile_in(index.parent().ok_or("Missing Git directory.")?)
            .map_err(err)?
            .into_temp_path();
        std::fs::copy(&index, &lock).map_err(err)?;
        let locked = |args: &[&str]| git_index(path, args, Some(&lock));
        if locked(&["write-tree"])? != info.staged
            || target_branch(path)? != info.branch
            || freeze(path)? != *tree
        {
            return Err("Checkout changed. Review again.".into());
        }
        if info.staged != *tree {
            locked(&["read-tree", "-m", &tip, tree])?;
            if locked(&["write-tree"])? != *tree {
                return Err("Index changed. Review again.".into());
            }
        }
        git(
            path,
            &[
                "update-ref",
                "-m",
                "Cadence commit",
                &format!("refs/heads/{}", info.branch),
                &commit,
                &tip,
            ],
        )?;
        lock.persist(index)
            .map_err(|_| format!("Committed {commit}. Check the index before continuing."))?;
        tip = commit;
    } else if !push
        || info.dirty
        || (info.ahead == 0 && rev(path, &format!("refs/remotes/origin/{}", info.branch)).is_ok())
    {
        return Err("No clean commit to push. Refresh and check the branch.".into());
    }
    if push {
        let prefix = format!("Commit {tip} is local. Push was not confirmed.");
        let current = status(path, false).map_err(|e| format!("{prefix} {e}"))?;
        if current.head != tip
            || current.branch != info.branch
            || !current.pushable
            || current.origin != info.origin
        {
            return Err(prefix);
        }
        let spec = format!("{tip}:refs/heads/{}", info.branch);
        network(path, &push_args(&spec)).map_err(|e| format!("{prefix} {}", redact(&e)))?;
        return Ok(format!("Pushed {} to origin/{}", &tip[..10], info.branch));
    }
    Ok(format!("Committed {} on {}", &tip[..10], info.branch))
}

fn push_args(spec: &str) -> [&str; 6] {
    [
        "push",
        "--porcelain",
        "--no-follow-tags",
        "--recurse-submodules=no",
        "origin",
        spec,
    ]
}

fn check_outgoing(path: &Path, head: &str) -> Result<()> {
    let range = [head, "--not", "--remotes=origin", "--"];
    let log = |options: &[&str]| {
        let mut args = vec![
            "log",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--diff-merges=first-parent",
        ];
        args.extend_from_slice(options);
        args.extend(range);
        git(path, &args)
    };
    let files = log(&["--format=", "--name-only", "-z"])?;
    projects::check_files(&files)?;
    let history = log(&["--format=%B", "-p"])?;
    if redact(&history) != history {
        return Err("Check earlier commits for credentials before pushing.".into());
    }
    Ok(())
}

fn network(path: &Path, args: &[&str]) -> Result<String> {
    const SSH: &str = "core.sshCommand=/usr/bin/ssh -o ConnectTimeout=15 -o ServerAliveInterval=10 -o ServerAliveCountMax=3 -o BatchMode=yes -o StrictHostKeyChecking=yes";
    let mut options = vec![
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.https.allow=always",
        "-c",
        "protocol.ssh.allow=always",
        "-c",
        "http.lowSpeedLimit=1",
        "-c",
        "http.lowSpeedTime=30",
        "-c",
        SSH,
    ];
    options.extend_from_slice(args);
    git(path, &options).map_err(|e| redact(&e))
}

fn switch(path: &Path, info: &Status, branch: &str, create: bool, track: bool) -> Result<String> {
    if branch.starts_with('-')
        || branch.starts_with("cadence/")
        || matches!(branch, "@" | "HEAD")
        || git(path, &["check-ref-format", &format!("refs/heads/{branch}")]).is_err()
    {
        return Err("Check the branch name and refresh.".into());
    }
    clean(path)?;
    let mut args = vec!["switch", "--no-overwrite-ignore", "--no-guess"];
    let upstream = format!("refs/remotes/origin/{branch}");
    match (create, track) {
        (true, false) => args.extend(["-c", branch]),
        (false, false) if info.branches.iter().any(|v| v == branch) => args.push(branch),
        (false, true) if info.remotes.iter().any(|v| v == branch) => {
            args.extend(["--track", "-c", branch, &upstream])
        }
        _ => return Err("Unknown branch. Refresh and try again.".into()),
    }
    git(path, &args)?;
    Ok(format!("Switched to {branch}"))
}

fn reviewed(path: &Path, key: &str) -> Result<Status> {
    let info = status(path, true)?;
    if info.key != key {
        return Err("The branch, remote or files changed. Refresh and review again.".into());
    }
    Ok(info)
}

fn execute(state: &Desktop, target: Target, operation: Operation) -> Result<serde_json::Value> {
    // Remote discovery and the passive sidebar must never occupy the integration gate.
    if matches!(operation, Operation::Remote) {
        project(state, &target.repo)?;
        let path = Path::new(&target.repo);
        return Ok(
            serde_json::json!({"origin":github(path),"branch":target_branch(path).unwrap_or_default()}),
        );
    }
    if matches!(operation, Operation::Summary) {
        return serde_json::to_value(status(&target.path(state, false)?, false)?).map_err(err);
    }
    let _gate = state.integration.lock().unwrap();
    let path = target.path(state, true)?;
    let notice = match operation {
        Operation::Preview => return serde_json::to_value(status(&path, true)?).map_err(err),
        Operation::Fetch { origin } => {
            if github(&path).as_deref() != Some(&origin) {
                return Err("GitHub origin changed.".into());
            }
            network(
                &path,
                &[
                    "fetch",
                    "--no-tags",
                    "--no-recurse-submodules",
                    "--no-write-fetch-head",
                    "--no-prune",
                    "--refmap=",
                    "origin",
                    "+refs/heads/*:refs/remotes/origin/*",
                ],
            )?;
            "Fetched origin".to_string()
        }
        Operation::Switch {
            branch,
            create,
            track,
            key,
        } => {
            if target.id.is_some() {
                return Err("Task branches are fixed. Select the project checkout.".into());
            }
            switch(&path, &reviewed(&path, &key)?, &branch, create, track)?
        }
        Operation::Publish { key, message, push } => {
            publish(&path, &reviewed(&path, &key)?, message, push)?
        }
        _ => unreachable!(),
    };
    Ok(serde_json::json!({"notice":notice}))
}

#[tauri::command]
pub async fn git_panel(
    state: State<'_, Shared>,
    target: Target,
    operation: Operation,
) -> Result<serde_json::Value> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || execute(&state, target, operation))
        .await
        .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn only_plain_github_destinations() {
        for url in [
            "https://github.com/org/test.git",
            "git@github.com:org/test",
            "ssh://git@github.com/org/test.git",
        ] {
            assert_eq!(slug(url).as_deref(), Some("org/test"));
        }
        for url in [
            "https://github.com/org/../test",
            "https://github.com/org/test#x",
            "https://user@github.com/org/test",
            "git@github.com:org/test\nother",
            "git@github.com.example.com:org/test",
        ] {
            assert!(slug(url).is_none());
        }
    }
    #[test]
    fn publish_only_reviewed_files_and_keep_index_safe() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = projects::test_repository(tmp.path());
        let path = Path::new(&repo);
        for (name, value) in [
            ("user.name", "QA"),
            ("user.email", "qa@example.invalid"),
            ("commit.gpgSign", "false"),
        ] {
            git(path, &["config", name, value]).unwrap();
        }
        let file = path.join("retry");
        fs::write(&file, "hello\n").unwrap();
        let before = status(path, true).unwrap();
        assert_eq!((before.new_files, before.added), (1, 1));
        assert_eq!(git(path, &["diff", "--cached", "--name-only"]).unwrap(), "");
        fs::write(&file, "new\n").unwrap();
        assert!(reviewed(path, &before.key).is_err());
        assert!(publish(path, &before, Some("Old".into()), false).is_err());
        let ready = status(path, true).unwrap();
        fs::write(path.join(".git/index.lock"), "held").unwrap();
        assert!(publish(path, &ready, Some("Should fail".into()), false).is_err());
        assert_eq!(
            fs::read_to_string(path.join(".git/index.lock")).unwrap(),
            "held"
        );
        fs::remove_file(path.join(".git/index.lock")).unwrap();
        assert_eq!(rev(path, "HEAD").unwrap(), before.head);
        publish(path, &ready, Some("First".into()), false).unwrap();
        clean(path).unwrap();
        assert_eq!(git(path, &["show", "HEAD:retry"]).unwrap(), "new");
        fs::write(&file, "staged").unwrap();
        git(path, &["add", "retry"]).unwrap();
        fs::write(&file, "unstaged").unwrap();
        let partial = status(path, true).unwrap();
        assert!(partial.blocked.is_some());
        assert!(publish(path, &partial, Some("Partial".into()), false).is_err());
        assert_eq!(git(path, &["show", ":retry"]).unwrap(), "staged");
        fs::write(&file, "staged").unwrap();
        publish(
            path,
            &status(path, true).unwrap(),
            Some("Second".into()),
            false,
        )
        .unwrap();
        clean(path).unwrap();
        git(
            path,
            &["remote", "add", "origin", "https://github.com/org/test.git"],
        )
        .unwrap();
        git(
            path,
            &[
                "remote",
                "set-url",
                "--push",
                "origin",
                "git@github.com:org/other.git",
            ],
        )
        .unwrap();
        check_outgoing(path, "HEAD").unwrap();
        fs::write(&file, "api_key=fixture-only").unwrap();
        git(path, &["commit", "-am", "unsafe"]).unwrap();
        fs::write(&file, "staged").unwrap();
        git(path, &["commit", "-am", "revert"]).unwrap();
        assert!(check_outgoing(path, "HEAD").is_err());
        let mismatch = status(path, true).unwrap();
        assert!(!mismatch.pushable);
        assert!(publish(path, &mismatch, None, true).is_err());
    }

    #[test]
    fn pushes_only_the_specified_tip_without_force_or_tags() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = projects::test_repository(tmp.path());
        let path = Path::new(&repo);
        let bare = tmp.path().join("local.git");
        git(tmp.path(), &["init", "--bare", "local.git"]).unwrap();
        git(path, &["remote", "add", "origin", bare.to_str().unwrap()]).unwrap();
        git(path, &["tag", "keep-local"]).unwrap();
        let head = rev(path, "HEAD").unwrap();
        let push = |tip: &str| {
            let spec = format!("{tip}:refs/heads/topic");
            let mut args = vec!["-c", "protocol.file.allow=always"];
            args.extend(push_args(&spec));
            network(path, &args)
        };
        push(&head).unwrap();
        assert_eq!(rev(&bare, "refs/heads/topic").unwrap(), head);
        assert!(rev(&bare, "refs/tags/keep-local").is_err());
        git(
            path,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=qa@example.invalid",
                "commit",
                "--allow-empty",
                "--no-gpg-sign",
                "-m",
                "next",
            ],
        )
        .unwrap();
        let next = rev(path, "HEAD").unwrap();
        push(&next).unwrap();
        assert!(push(&head).is_err());
        assert_eq!(rev(&bare, "refs/heads/topic").unwrap(), next);
    }

    #[test]
    fn only_registered_checkouts_accept_git_commands() {
        let tmp = tempfile::tempdir().unwrap();
        let state = Desktop::open(tmp.path().join("data")).unwrap();
        let repo = projects::test_repository(tmp.path());
        let target = || Target {
            repo: repo.clone(),
            id: None,
        };
        assert!(execute(&state, target(), Operation::Remote).is_err());
        crate::register(&state, &repo).unwrap();
        let info = execute(&state, target(), Operation::Preview).unwrap();
        assert_eq!(info["branch"], "main");
        assert!(info.get("tree").is_none());
        assert!(execute(
            &state,
            target(),
            Operation::Fetch {
                origin: "someone/else".into()
            }
        )
        .is_err());
        let remote = execute(&state, target(), Operation::Remote).unwrap();
        assert!(remote["origin"].is_null());
        assert!(remote.get("key").is_none());
        let path = Path::new(&repo);
        fs::rename(path.join(".git"), path.join("saved")).unwrap();
        assert!(execute(&state, target(), Operation::Remote).is_err());
    }

    #[test]
    fn switching_respects_dirty_and_reserved_branches() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = projects::test_repository(tmp.path());
        let path = Path::new(&repo);
        let base = status(path, true).unwrap();
        for name in ["--force", "cadence/task", "../escape", "@", "HEAD"] {
            assert!(switch(path, &base, name, true, false).is_err());
        }
        switch(path, &base, "work", true, false).unwrap();
        fs::write(path.join("new"), "new").unwrap();
        assert!(switch(path, &base, "main", false, false).is_err());
        fs::remove_file(path.join("new")).unwrap();
        switch(path, &base, "main", false, false).unwrap();
        git(
            path,
            &["remote", "add", "origin", "https://github.com/org/test.git"],
        )
        .unwrap();
        git(path, &["update-ref", "refs/remotes/origin/topic", "HEAD"]).unwrap();
        switch(path, &status(path, true).unwrap(), "topic", false, true).unwrap();
        assert_eq!(
            git(path, &["rev-parse", "--abbrev-ref", "@{upstream}"]).unwrap(),
            "origin/topic"
        );
    }
}
