//! Called under the same admission gate as Apply, launch, and terminal access.
//! Record removal intent before invoking Git so a crash never requires guessing
//! whether a missing worktree was ours to recreate.
use crate::{
    err,
    store::{Db, Task},
    workspace::{branch, git, verify},
    Result,
};
use rusqlite::{params, OptionalExtension};
use std::{
    fs::{self, File},
    io,
    os::{fd::AsRawFd, macos::fs::MetadataExt},
    path::Path,
    process::Command,
    sync::Mutex,
};

pub(crate) fn identity(path: &Path) -> Result<String> {
    let m = fs::symlink_metadata(path).map_err(err)?;
    if m.is_symlink() {
        return Err("The workspace path is a symbolic link.".into());
    }
    Ok(format!(
        "{}:{}:{}:{}",
        m.st_dev(),
        m.st_ino(),
        m.st_birthtime(),
        m.st_birthtime_nsec()
    ))
}

fn repository(task: &Task) -> Result<String> {
    let root = Path::new(&task.repo);
    Ok(format!(
        "{}/{}",
        identity(root)?,
        identity(&root.join(".git"))?
    ))
}

fn ownership(task: &Task, path: &Path) -> Result<String> {
    Ok(format!(
        "{}/{}/{}",
        repository(task)?,
        identity(path)?,
        identity(&path.join(".git"))?
    ))
}

pub fn record(db: &Db, task: &Task, path: &Path) -> Result<()> {
    if db
        .0
        .execute(
            "UPDATE tasks SET workspace_stamp=?,cleaned_source=NULL WHERE id=? AND repo=?",
            params![ownership(task, path)?, task.id, task.repo],
        )
        .map_err(err)?
        != 1
    {
        return Err("Cannot record worktree ownership.".into());
    }
    Ok(())
}

fn idle(path: &Path) -> Result<()> {
    // macOS lsof exits 1 when only some paths under +D match. Require a
    // positive match for exactly our probe handle, with no diagnostics.
    let probe = File::open(path.join(".git")).map_err(err)?;
    let expected = format!("p{}\nf{}\n", std::process::id(), probe.as_raw_fd());
    let scan = Command::new("/usr/sbin/lsof")
        .args(["-nP", "+w", "-Fp", "+D"])
        .arg(path)
        .output()
        .map_err(err)?;
    if !matches!(scan.status.code(), Some(0 | 1))
        || !scan.stderr.is_empty()
        || scan.stdout != expected.as_bytes()
    {
        return Err("A terminal or other process may be using this worktree.".into());
    }
    Ok(())
}

fn pristine(path: &Path) -> Result<()> {
    // Git worktree remove alone permits ignored files, and status alone can
    // hide material changes behind assume-unchanged or skip-worktree bits.
    if git(path, &["ls-files", "-v", "-z"])?
        .split_terminator('\0')
        .any(|entry| !entry.starts_with("H "))
        || !git(
            path,
            &[
                "-c",
                "core.untrackedCache=false",
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignored=matching",
                "--ignore-submodules=none",
            ],
        )?
        .is_empty()
    {
        return Err(
            "There are local changes, untracked or ignored files, or hidden index entries.".into(),
        );
    }
    let admin = git(path, &["rev-parse", "--absolute-git-dir"])?;
    for marker in [
        "index.lock",
        "MERGE_HEAD",
        "REVERT_HEAD",
        "CHERRY_PICK_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "BISECT_START",
        "locked",
    ] {
        if Path::new(&admin).join(marker).try_exists().map_err(err)? {
            return Err("The worktree is locked or has an unfinished Git operation.".into());
        }
    }
    Ok(())
}

pub fn remove(db: &Mutex<Db>, task: &Task, path: &Path) -> Result<()> {
    let (stamp, source, candidate, target, squash) = db
        .lock()
        .unwrap()
        .0
        .query_row(
            "SELECT t.workspace_stamp,i.source,i.candidate,i.target,i.squash
         FROM tasks t JOIN integrations i ON t.id=i.task WHERE t.id=? AND t.repo=?
         AND t.workspace_stamp IS NOT NULL AND t.cleaned_source IS NULL
         AND t.status IN ('Ready','Finished','Failed','Stopped','Interrupted') AND t.pid IS NULL
         ORDER BY i.rowid DESC LIMIT 1",
            params![task.id, task.repo],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()
        .map_err(err)?
        .ok_or("Could not confirm an idle Cadence-owned worktree and integration.")?;
    if ownership(task, path)? != stamp {
        return Err("The original worktree or project was replaced.".into());
    }
    verify(&task.repo, path, &task.id)?;
    let repo = Path::new(&task.repo);
    if git(
        repo,
        &["rev-parse", "--verify", &format!("refs/heads/{target}")],
    )? != squash
        || git(path, &["rev-parse", "HEAD"])? != source
        || git(path, &["rev-parse", "HEAD^{tree}"])? != candidate
    {
        return Err(
            "The integrated snapshot differs from the current branch or task commit.".into(),
        );
    }
    pristine(path)?;
    // Skip expensive process scans on dirty checkouts (including potentially
    // large ignored build directories). Recheck after the scan too.
    idle(path)?;
    pristine(path)?;
    if ownership(task, path)? != stamp || git(path, &["rev-parse", "HEAD"])? != source {
        return Err("Worktree changed while checking cleanup.".into());
    }
    let count = db
        .lock()
        .unwrap()
        .0
        .execute(
            "UPDATE tasks SET cleaned_source=? WHERE id=? AND workspace_stamp=? AND pid IS NULL
         AND status IN ('Ready','Finished','Failed','Stopped','Interrupted')
         AND EXISTS (SELECT 1 FROM integrations WHERE task=tasks.id AND squash=? AND done=1)
         AND NOT EXISTS (SELECT 1 FROM integrations WHERE task=tasks.id AND done=0)",
            params![source, task.id, stamp, squash],
        )
        .map_err(err)?;
    if count != 1 {
        return Err("The task is busy or its integration is unconfirmed.".into());
    }
    let removal = git(
        repo,
        &[
            "worktree",
            "remove",
            "--",
            path.to_str().ok_or("Invalid worktree path.")?,
        ],
    );
    if removal.is_err() && ownership(task, path).as_ref() == Ok(&stamp) {
        db.lock().unwrap().0.execute(
            "UPDATE tasks SET cleaned_source=NULL WHERE id=? AND workspace_stamp=? AND cleaned_source=?",
            params![task.id,stamp,source]
        ).map_err(err)?;
    }
    removal?;
    Ok(())
}

pub fn restore(db: &Mutex<Db>, task: &Task, path: &Path) -> Result<bool> {
    let pending = db.lock().unwrap().0.query_row(
        "SELECT workspace_stamp,cleaned_source FROM tasks WHERE id=? AND repo=? AND cleaned_source IS NOT NULL",
        params![task.id,task.repo], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))
    ).optional().map_err(err)?;
    let Some((stamp, source)) = pending else {
        return Ok(false);
    };
    let restored = match fs::symlink_metadata(path) {
        Ok(_) => {
            // The previous cleanup stopped between recording intent and
            // removal. Never claim a checkout created by someone else.
            if ownership(task, path)? != stamp {
                return Err("The task path is occupied by a different checkout.".into());
            }
            false
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let repo = Path::new(&task.repo);
            let name = branch(&task.id);
            if !stamp.starts_with(&format!("{}/", repository(task)?))
                || git(
                    repo,
                    &["rev-parse", "--verify", &format!("refs/heads/{name}")],
                )? != source
            {
                return Err(
                    "The project or retained branch changed. Check it in Git before resuming."
                        .into(),
                );
            }
            git(
                repo,
                &[
                    "worktree",
                    "add",
                    "--no-guess-remote",
                    "--",
                    path.to_str().ok_or("Invalid worktree path.")?,
                    &name,
                ],
            )?;
            true
        }
        Err(e) => return Err(err(e)),
    };
    verify(&task.repo, path, &task.id)?;
    if restored && git(path, &["rev-parse", "HEAD"])? != source {
        return Err("The retained task branch moved during checkout.".into());
    }
    let db = db.lock().unwrap();
    let tx = db.0.unchecked_transaction().map_err(err)?;
    record(&db, task, path)?;
    if restored {
        tx.execute("UPDATE tasks SET setup_pending=1 WHERE id=?", [&task.id])
            .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{integration, projects, workspace};
    use std::process::Stdio;
    #[test]
    fn only_an_idle_owned_clean_integrated_checkout_can_be_reclaimed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let repo = projects::test_repository(&root);
        let project = Path::new(&repo);
        git(project, &["config", "user.name", "Tester"]).unwrap();
        git(project, &["config", "user.email", "test@example.invalid"]).unwrap();
        let path = root.join("task checkout");
        let id = "one";
        let base = workspace::head(&repo).unwrap();
        workspace::create(&repo, &path, id, &base).unwrap();
        let db = Mutex::new(Db::open(&root.join("db")).unwrap());
        let task = {
            let db = db.lock().unwrap();
            db.0.execute("INSERT INTO projects(path) VALUES(?)", [&repo])
                .unwrap();
            db.prepare(id, &repo, &base, "edit", 0).unwrap();
            db.status(id, "Ready").unwrap();
            let task = db.task(id).unwrap();
            record(&db, &task, &path).unwrap();
            task
        };
        let keep = || {
            let reason = remove(&db, &task, &path).unwrap_err();
            assert!(path.join(".git").exists());
            reason
        };
        let commit = || {
            git(&path, &["add", "."]).unwrap();
            git(&path, &["commit", "--no-gpg-sign", "-m", "edit"]).unwrap();
        };
        fs::write(path.join(".gitignore"), "/ignored\n").unwrap();
        let file = path.join("edit");
        fs::write(&file, "v1").unwrap();
        commit();
        keep();
        let preview = integration::preview(&db, &task, &path).unwrap();
        integration::apply(&db, &task, &path, &preview.key).unwrap();
        let source = git(&path, &["rev-parse", "HEAD"]).unwrap();
        db.lock().unwrap().status(id, "Running").unwrap();
        keep();
        db.lock().unwrap().status(id, "Ready").unwrap();
        db.lock()
            .unwrap()
            .0
            .execute("UPDATE tasks SET workspace_stamp='other'", [])
            .unwrap();
        assert!(keep().contains("replaced"));
        record(&db.lock().unwrap(), &task, &path).unwrap();
        let mut terminal = Command::new("/bin/cat")
            .current_dir(&path)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        assert!(keep().contains("terminal"));
        drop(terminal.stdin.take());
        terminal.wait().unwrap();
        for name in ["ignored", "new"] {
            let new = path.join(name);
            fs::write(&new, "secret").unwrap();
            assert!(keep().contains("local changes"));
            assert_eq!(fs::read_to_string(&new).unwrap(), "secret");
            fs::remove_file(new).unwrap();
        }
        fs::write(&file, "v2").unwrap();
        keep();
        git(&path, &["update-index", "--assume-unchanged", "edit"]).unwrap();
        keep();
        git(&path, &["update-index", "--no-assume-unchanged", "edit"]).unwrap();
        git(&path, &["add", "edit"]).unwrap();
        keep();
        fs::write(&file, "v1").unwrap();
        git(&path, &["add", "edit"]).unwrap();

        // Simulate interrupted removal with the original checkout still present.
        db.lock()
            .unwrap()
            .0
            .execute("UPDATE tasks SET cleaned_source=?", [&source])
            .unwrap();
        assert!(!restore(&db, &task, &path).unwrap());
        remove(&db, &task, &path).unwrap();
        assert!(!path.exists());
        let retained = "refs/heads/cadence/one";
        assert_eq!(git(project, &["rev-parse", retained]).unwrap(), source);
        git(project, &["update-ref", retained, &base, &source]).unwrap();
        assert!(restore(&db, &task, &path).is_err());
        assert!(!path.exists());
        git(project, &["update-ref", retained, &source, &base]).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(restore(&db, &task, &path).is_err());
        fs::remove_dir(&path).unwrap();
        assert!(restore(&db, &task, &path).unwrap());
        assert!(!restore(&db, &task, &path).unwrap());
        let reopened = db.lock().unwrap().task(id).unwrap();
        assert!(reopened.setup_pending && !reopened.cleaned);
        assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), source);
        assert_eq!(fs::read_to_string(&file).unwrap(), "v1");
        assert!(integration::preview(&db, &task, &path)
            .unwrap()
            .patch
            .is_empty());
        fs::write(&file, "v3").unwrap();
        commit();
        assert!(keep().contains("snapshot"));
    }
}
