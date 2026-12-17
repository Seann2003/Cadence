use crate::{
    err,
    store::{Db, Task},
    workspace::{git, git_index, head, verify},
    Result,
};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Mutex};

#[derive(Serialize, Debug)]
pub struct Preview {
    pub key: String,
    pub target: String,
    pub tip: String,
    pub patch: String,
    pub blocked: Option<String>,
    pub reviewed: bool,
    source: String,
    candidate: String,
    pub(crate) result: String,
}

pub(crate) fn target_branch(root: &Path) -> Result<String> {
    let name = git(root, &["symbolic-ref", "--quiet", "HEAD"])
        .map_err(|_| "Check out a local branch in the project first.")?;
    Ok(name
        .strip_prefix("refs/heads/")
        .ok_or("Choose a local branch.")?
        .to_owned())
}
pub(crate) fn clean(root: &Path) -> Result<()> {
    if !git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )?
    .is_empty()
    {
        return Err(
            "The project has local edits. Commit or move them yourself, then refresh.".into(),
        );
    }
    check_operation(root)
}
pub(crate) fn check_operation(root: &Path) -> Result<()> {
    let dir = git(root, &["rev-parse", "--absolute-git-dir"])?;
    for marker in [
        "MERGE_HEAD",
        "REVERT_HEAD",
        "CHERRY_PICK_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "index.lock",
        "BISECT_START",
    ] {
        if Path::new(&dir).join(marker).try_exists().map_err(err)? {
            return Err("Finish the current Git operation before applying.".into());
        }
    }
    Ok(())
}
pub(crate) fn freeze(path: &Path) -> Result<String> {
    // Start with a copy so staged additions (including explicitly added ignored files)
    // stay tracked. Never stage into the actual worktree index.
    let tmp = tempfile::tempdir().map_err(err)?;
    let index = tmp.path().join("index");
    let original = git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?;
    std::fs::copy(original, &index).map_err(err)?;
    let run = |args: &[&str]| git_index(path, args, Some(&index));
    if !run(&["ls-files", "-u"])?.is_empty() {
        return Err("Resolve the task’s unmerged files first.".into());
    }
    crate::projects::check_files(&run(&["ls-files", "-z", "--others", "--exclude-standard"])?)?;
    run(&["add", "--all", "--", "."])?;
    run(&["write-tree"])
}
pub(crate) fn patch(path: &Path, old: &str, new: &str) -> Result<String> {
    git(
        path,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--full-index",
            old,
            new,
            "--",
        ],
    )
}

fn ancestor(repo: &Path, old: &str, new: &str) -> Result<()> {
    git(repo, &["merge-base", "--is-ancestor", old, new])
        .map(|_| ())
        .map_err(|_| "History changed or is incomplete. Check both branches in Terminal.".into())
}

// Recover on the next explicit project access. A receipt can only be consumed
// after the exact commit is visible, or discarded at the unchanged old tip.
fn reconcile(db: &Mutex<Db>, task: &Task, target: &str, tip: &str) -> Result<()> {
    let pending = db
        .lock()
        .unwrap()
        .0
        .query_row(
            "SELECT tip,squash,result FROM integrations WHERE task=? AND target=? AND done=0",
            params![task.id, target],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(err)?;
    let Some((old, commit, tree)) = pending else {
        return Ok(());
    };
    let repo = Path::new(&task.repo);
    clean(repo)?;
    if tip == old {
        db.lock()
            .unwrap()
            .0
            .execute(
                "DELETE FROM integrations WHERE squash=? AND done=0",
                [commit],
            )
            .map_err(err)?;
        return Ok(());
    }
    ancestor(repo, &commit, tip)?;
    if git(repo, &["rev-parse", &format!("{commit}^{{tree}}")])? != tree
        || git(repo, &["rev-parse", &format!("{commit}^")])? != old
    {
        return Err("Cannot confirm the previous Apply. Check Git history.".into());
    }
    let db = db.lock().unwrap();
    let tx = db.0.unchecked_transaction().map_err(err)?;
    if tx
        .execute(
            "UPDATE integrations SET done=1 WHERE squash=? AND done=0",
            [&commit],
        )
        .map_err(err)?
        == 1
    {
        db.msg(
            &task.id,
            "receipt",
            &format!("Applied locally to {target} · {}", &commit[..10]),
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)
}

pub fn preview(db: &Mutex<Db>, task: &Task, path: &Path) -> Result<Preview> {
    let repo = Path::new(&task.repo);
    verify(&task.repo, path, &task.id)?;
    let target = target_branch(repo)?;
    let tip = head(&task.repo)?;
    let source = git(path, &["rev-parse", "HEAD"])?;
    reconcile(db, task, &target, &tip)?;
    let prior=db.lock().unwrap().0.query_row(
        "SELECT source,candidate,squash FROM integrations WHERE task=? AND target=? AND done=1 ORDER BY rowid DESC LIMIT 1",
        params![task.id,target],|r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional().map_err(err)?;
    let (source_base, base, target_base) =
        prior.unwrap_or_else(|| (task.base.clone(), task.base.clone(), task.base.clone()));
    ancestor(repo, &source_base, &source)?;
    ancestor(repo, &target_base, &tip)?;
    let candidate = freeze(path)?;
    let merge = git(
        repo,
        &[
            "merge-tree",
            "--write-tree",
            &format!("--merge-base={base}"),
            &tip,
            &candidate,
        ],
    );
    let (result, patch, blocked) = match merge {
        Ok(tree) => {
            let tree = tree
                .lines()
                .next()
                .ok_or("Git produced no tree.")?
                .to_string();
            let diff = patch(repo, &tip, &tree)?;
            let blocked = if diff.lines().any(|l| {
                l.starts_with("Binary files ")
                    || l.starts_with("GIT binary patch")
                    || l.contains(" 160000")
            }) {
                Some("Inspect binary or submodule changes manually in Terminal.".into())
            } else {
                clean(repo).err()
            };
            (tree, diff, blocked)
        }
        Err(reason) => (String::new(), patch(repo, &base, &candidate)?, Some(reason)),
    };
    let key = format!(
        "{:x}",
        Sha256::digest(
            serde_json::to_vec(&(
                &task.id, &task.repo, &target, &tip, &source, &base, &candidate, &result, &patch
            ))
            .map_err(err)?
        )
    );
    let reviewed = db
        .lock()
        .unwrap()
        .0
        .query_row(
            "SELECT review_key IS ? FROM tasks WHERE id=?",
            params![key, task.id],
            |r| r.get(0),
        )
        .map_err(err)?;
    Ok(Preview {
        key,
        target,
        tip,
        source,
        candidate,
        result,
        patch,
        blocked,
        reviewed,
    })
}

pub fn checked(db: &Mutex<Db>, task: &Task, path: &Path, key: &str) -> Result<Preview> {
    let p = preview(db, task, path)?;
    if p.key != key {
        return Err("These changes are stale. Refresh and review the new patch.".into());
    }
    if let Some(reason) = p.blocked {
        return Err(reason);
    }
    if p.patch.is_empty() {
        return Err("Nothing to apply.".into());
    }
    Ok(p)
}

pub fn apply(db: &Mutex<Db>, task: &Task, path: &Path, key: &str) -> Result<()> {
    let p = checked(db, task, path, key)?;
    let repo = Path::new(&task.repo);
    let commit = git(
        repo,
        &["commit-tree", &p.result, "-p", &p.tip, "-m", &task.title],
    )?;
    git(
        repo,
        &[
            "update-ref",
            &format!("refs/cadence/snapshots/{}/{}", task.id, commit),
            &p.candidate,
        ],
    )?;
    db.lock().unwrap().0.execute("INSERT INTO integrations(task,target,tip,source,candidate,result,squash) VALUES(?,?,?,?,?,?,?)",params![task.id,p.target,p.tip,p.source,p.candidate,p.result,commit]).map_err(err)?;
    clean(repo)?;
    if target_branch(repo)? != p.target || head(&task.repo)? != p.tip {
        return Err("Target changed during Apply. Refresh changes.".into());
    }
    git(
        repo,
        &[
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-overwrite-ignore",
            "--no-edit",
            &commit,
        ],
    )?;
    if head(&task.repo)? != commit || target_branch(repo)? != p.target {
        return Err(
            "Check Git history before continuing. Could not confirm the target commit.".into(),
        );
    }
    reconcile(db, task, &p.target, &commit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{projects, workspace};
    use std::fs::{read_to_string, write};

    #[test]
    fn stale_conflict_followup_and_crash_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let repo = projects::test_repository(&root);
        let r = Path::new(&repo);
        git(r, &["config", "user.name", "Tester"]).unwrap();
        git(r, &["config", "user.email", "test@example.invalid"]).unwrap();
        let commit = || {
            git(r, &["add", "."]).unwrap();
            git(r, &["commit", "--no-gpg-sign", "-m", "edit"]).unwrap();
        };
        write(r.join("a"), "base\n").unwrap();
        write(r.join(".gitignore"), "ignored\n").unwrap();
        commit();
        let db = Mutex::new(Db::open(&root.join("state.sqlite")).unwrap());
        db.lock()
            .unwrap()
            .0
            .execute("INSERT INTO projects VALUES(?)", [&repo])
            .unwrap();
        let base = head(&repo).unwrap();
        let setup = |id: &str| {
            let path = root.join(id);
            workspace::create(&repo, &path, id, &base).unwrap();
            let db = db.lock().unwrap();
            db.prepare(id, &repo, &base, id, 0).unwrap();
            write(path.join("a"), id).unwrap();
            (db.task(id).unwrap(), path)
        };
        let (first, a) = setup("one");
        let (second, b) = setup("two");
        let other = preview(&db, &second, &b).unwrap();
        write(a.join("extra"), "staged").unwrap();
        git(&a, &["add", "extra"]).unwrap();
        write(a.join("extra"), "unstaged").unwrap();
        write(a.join("fresh"), "brand new").unwrap();
        write(a.join("ignored"), "secret").unwrap();
        let p = preview(&db, &first, &a).unwrap();
        assert!(
            p.patch.contains("brand new")
                && p.patch.contains("unstaged")
                && !p.patch.contains("secret")
        );
        assert_eq!(git(&a, &["show", ":extra"]).unwrap(), "staged");
        write(a.join("fresh"), "different").unwrap();
        assert!(apply(&db, &first, &a, &p.key)
            .unwrap_err()
            .contains("stale"));
        write(a.join("fresh"), "brand new").unwrap();
        write(r.join("untracked"), "mine").unwrap();
        assert!(apply(&db, &first, &a, &p.key).is_err());
        assert_eq!(head(&repo).unwrap(), base);
        std::fs::remove_file(r.join("untracked")).unwrap();
        apply(&db, &first, &a, &p.key).unwrap();
        assert_eq!(git(r, &["show", "-s", "--format=%P"]).unwrap(), base);
        assert_eq!(git(r, &["rev-parse", "HEAD^{tree}"]).unwrap(), p.result);
        assert_eq!(git(&a, &["show", ":extra"]).unwrap(), "staged");
        // Reproduce an interruption after Git succeeded but before completion.
        db.lock()
            .unwrap()
            .0
            .execute_batch("UPDATE integrations SET done=0; DELETE FROM messages;")
            .unwrap();
        assert!(apply(&db, &first, &a, &p.key).is_err());
        assert!(preview(&db, &first, &a).unwrap().patch.is_empty());
        assert_eq!(db.lock().unwrap().messages("one", None).unwrap().len(), 1);
        assert!(apply(&db, &second, &b, &other.key).is_err());
        assert!(preview(&db, &second, &b)
            .unwrap()
            .blocked
            .unwrap()
            .contains("CONFLICT"));
        assert_eq!(read_to_string(b.join("a")).unwrap(), "two");
        write(r.join("a"), "newer").unwrap();
        commit();
        write(a.join("b"), "follow-up").unwrap();
        let next = preview(&db, &first, &a).unwrap();
        assert!(!next.patch.contains("newer"));
        apply(&db, &first, &a, &next.key).unwrap();
        assert_eq!(read_to_string(r.join("a")).unwrap(), "newer");
        assert_eq!(read_to_string(r.join("b")).unwrap(), "follow-up");
        write(r.join("ignored"), "private").unwrap();
        git(&a, &["add", "-f", "ignored"]).unwrap();
        let collision = preview(&db, &first, &a).unwrap();
        assert!(apply(&db, &first, &a, &collision.key).is_err());
        assert_eq!(read_to_string(r.join("ignored")).unwrap(), "private");
    }
}
