use crate::{
    cleanup, err,
    provider::{Input, Session},
    recovery,
    store::{redact, Db, Task},
    Result,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::os::unix::process::CommandExt;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, sync::mpsc};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Policy {
    pub identity: String,
    pub mode: String,
    pub setup: String,
    pub claude_trusted: bool,
    pub cross_review: bool,
    pub concurrency: Option<usize>,
}

pub fn validate_mode(mode: &str) -> Result<()> {
    match mode {
        "read-only" | "supervised" | "auto" | "dangerous" => Ok(()),
        _ => Err("Unknown task permission mode.".into()),
    }
}

fn identity(repo: &str) -> Result<String> {
    let root = Path::new(repo);
    let common = match crate::projects::location(repo)? {
        crate::projects::Location::Local(stamp) => return Ok(format!("folder/{stamp}")),
        crate::projects::Location::Git(path) => path.canonicalize().map_err(err)?,
    };
    Ok(format!(
        "{}/{}/{}",
        cleanup::identity(root)?,
        cleanup::identity(&root.join(".git"))?,
        cleanup::identity(&common)?
    ))
}

pub fn stored(db: &Db, repo: &str) -> Result<Option<Policy>> {
    db.0.query_row(
        "SELECT identity,mode,setup,claude_trusted,cross_review,concurrency FROM project_settings WHERE repo=?",
        [repo],
        |r| {
            Ok(Policy {
                identity: r.get(0)?,
                mode: r.get(1)?,
                setup: r.get(2)?,
                claude_trusted: r.get(3)?,
                cross_review: r.get(4)?,
                concurrency: r.get(5)?,
            })
        },
    )
    .optional()
    .map_err(err)
}

pub fn current(db: &Db, repo: &str) -> Result<Policy> {
    db.0.query_row("SELECT 1 FROM projects WHERE path=?", [repo], |_| Ok(()))
        .map_err(|_| "Unknown project.")?;
    let stamp = identity(repo)?;
    Ok(stored(db, repo)?
        .filter(|p| p.identity == stamp)
        .unwrap_or(Policy {
            identity: stamp,
            mode: "supervised".into(),
            setup: String::new(),
            claude_trusted: false,
            cross_review: false,
            concurrency: None,
        }))
}

pub fn save(db: &Db, repo: &str, p: &Policy, approve_setup: bool) -> Result<()> {
    if !matches!(p.mode.as_str(), "supervised" | "read-only") {
        return Err("Choose supervised or read-only as the project default.".into());
    }
    let old = current(db, repo)?;
    if old.identity.starts_with("folder/") && !p.setup.is_empty() {
        return Err("Setup requires an isolated worktree.".into());
    }
    if old.identity != p.identity {
        return Err("Project changed. Reopen project settings.".into());
    }
    if p.setup.len() > 4096 || p.setup.contains('\0') || redact(&p.setup) != p.setup {
        return Err("Remove possible credentials and keep the command under 4 KB.".into());
    }
    if !p.setup.is_empty() && p.setup != old.setup && !approve_setup {
        return Err("Approve this exact setup command before saving.".into());
    }
    if p.concurrency.is_some_and(|n| !(1..=10).contains(&n)) {
        return Err("Choose a project limit between 1 and 10.".into());
    }
    if old.identity.starts_with("folder/") && (p.cross_review || p.concurrency.is_some()) {
        return Err("Local folders run one task at a time without patch review.".into());
    }
    if old.concurrency != p.concurrency
        && db
            .0
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM occupied_slots WHERE repo=?1)
                     OR EXISTS(SELECT 1 FROM tasks WHERE repo=?1 AND status='Queued')",
                [repo],
                |r| r.get::<_, bool>(0),
            )
            .map_err(err)?
    {
        return Err(
            "Wait for this project's tasks to finish before changing its concurrency limit.".into(),
        );
    }
    if old.mode!=p.mode && db.0.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE repo=? AND status IN ('Starting','Running','Approval','Stopping'))",[repo],|r|r.get::<_,bool>(0)).map_err(err)? {
        return Err("Wait for active tasks to finish before changing the default.".into())
    }
    db.0.execute("INSERT OR REPLACE INTO project_settings(repo,identity,mode,setup,claude_trusted,cross_review,concurrency) VALUES(?,?,?,?,?,?,?)",
        params![repo,p.identity,p.mode,p.setup,p.claude_trusted,p.cross_review,p.concurrency]).map_err(err)?;
    Ok(())
}

/// A fresh identity check for one operation. Never reuse across turns.
pub fn verified(db: &Db, repo: &str) -> Result<Option<Policy>> {
    let p = stored(db, repo)?;
    if p.as_ref()
        .is_some_and(|v| identity(repo).as_ref() != Ok(&v.identity))
    {
        return Err(
            "Project or permissions changed. Review project settings before retrying.".into(),
        );
    }
    Ok(p)
}

pub fn require_grant(provider: &str, policy: Option<&Policy>) -> Result<()> {
    if crate::harness::get(provider)?.needs_grant && !policy.is_some_and(|v| v.claude_trusted) {
        return Err("Review Claude access in Project settings before sending.".into());
    }
    Ok(())
}

// Consent captured at submission must still match when a slot becomes available.
pub fn authorize(db: &Db, t: &Task, expected: &Option<Policy>, setup_only: bool) -> Result<()> {
    let p = verified(db, &t.repo)?;
    if &p != expected {
        return Err(
            "Project or permissions changed. Review project settings before retrying.".into(),
        );
    }
    if !setup_only {
        require_grant(&t.provider, p.as_ref())?;
    }
    Ok(())
}

pub async fn setup(
    session: &Session<'_>,
    path: &Path,
    script: &str,
    rx: &mut mpsc::UnboundedReceiver<Input>,
) -> Result<bool> {
    if !script.is_empty() {
        session.message("activity", "Running approved worktree setup.")?;
        let home = tempfile::tempdir().map_err(err)?;
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-s")
            .env_clear()
            .env("HOME", home.path())
            .env("TMPDIR", home.path())
            .env(
                "PATH",
                "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
            )
            .current_dir(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        cmd.as_std_mut().process_group(0);
        let mut child = cmd.spawn().map_err(err)?;
        let pid = child.id().ok_or("Missing setup process.")?;
        let mut pipe = child.stdin.take().unwrap();
        let result=async {
            recovery::register(&session.db.lock().unwrap(),session.id,pid)?;
            let work=async {
                pipe.write_all(script.as_bytes()).await.map_err(err)?;
                drop(pipe);
                let status=child.wait().await.map_err(err)?;
                if !status.success(){return Err(format!("Setup failed ({status}). Files retained. Check project settings or retry setup."))}
                Ok(true)
            };
            tokio::select!{
                biased;
                _=rx.recv()=>Ok(false),
                result=tokio::time::timeout(Duration::from_secs(300),work)=>result.map_err(|_|"Setup timed out after 5 minutes.")?,
            }
        }.await;
        if child.id().is_some() {
            // Only signal a group while its leader remains our unreaped child.
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
            child.wait().await.map_err(err)?;
        }
        if !result? {
            return Ok(false);
        }
        if !recovery::group_gone(pid) {
            return Err("Setup left a process running. Check this workspace.".into());
        }
    }
    session.db(|db|db.0.execute("UPDATE tasks SET setup_pending=0,pid=NULL,process_stamp=substr(process_stamp,1,36) WHERE id=?",[session.id]))?;
    if !script.is_empty() {
        session.message("activity", "Worktree setup completed.")?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace;
    use std::{collections::HashMap, fs, sync::Mutex};
    fn repo_at(path: &Path) {
        fs::create_dir(path).unwrap();
        workspace::git(path, &["init", "-q"]).unwrap();
        workspace::git(
            path,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-m",
                "start",
            ],
        )
        .unwrap();
    }
    #[test]
    fn local_grants_do_not_follow_a_replaced_project_or_a_revoked_queue_entry() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("repo");
        repo_at(&root);
        let repo = root.to_str().unwrap();
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.0.execute("INSERT INTO projects VALUES(?)", [repo])
            .unwrap();
        for id in ["a", "b"] {
            db.prepare(id, repo, "abc", "example", 0).unwrap();
        }
        db.0.execute(
            "UPDATE tasks SET provider='claude',mode_override='read-only' WHERE id='a'",
            [],
        )
        .unwrap();
        let a = db.task("a").unwrap();
        assert_eq!(a.mode, "read-only");
        assert_eq!(db.task("b").unwrap().mode, "supervised");
        assert!(authorize(&db, &a, &None, false).is_err());
        assert!(validate_mode("full-access").is_err());
        let mut p = current(&db, repo).unwrap();
        p.claude_trusted = true;
        p.setup = "echo hello".into();
        assert!(save(&db, repo, &p, false).is_err());
        save(&db, repo, &p, true).unwrap();
        let before = stored(&db, repo).unwrap();
        authorize(&db, &a, &before, false).unwrap();
        p.claude_trusted = false;
        save(&db, repo, &p, false).unwrap();
        assert!(authorize(&db, &a, &before, false).is_err());
        p.claude_trusted = true;
        save(&db, repo, &p, false).unwrap();
        p.setup = "echo different".into();
        assert!(save(&db, repo, &p, false).is_err());
        p.setup = "api_key=demo-value".into();
        assert!(save(&db, repo, &p, true).is_err());
        fs::rename(&root, dir.path().join("old")).unwrap();
        repo_at(&root);
        assert!(authorize(&db, &a, &before, false).is_err());
        let fresh = current(&db, repo).unwrap();
        assert!(!fresh.claude_trusted && fresh.setup.is_empty());
        assert!(save(&db, repo, before.as_ref().unwrap(), true).is_err());
    }
    #[test]
    fn project_limits_and_review_consent_are_local_and_revocable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("repo");
        repo_at(&root);
        let repo = root.to_str().unwrap();
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.0.execute("INSERT INTO projects VALUES(?)", [repo])
            .unwrap();
        db.prepare("a", repo, "abc", "example", 0).unwrap();
        let mut p = current(&db, repo).unwrap();
        assert_eq!(p.concurrency, None);
        assert!(!p.cross_review);
        for invalid in [0, 11] {
            p.concurrency = Some(invalid);
            assert!(save(&db, repo, &p, false).is_err());
        }
        p.concurrency = Some(2);
        p.cross_review = true;
        save(&db, repo, &p, false).unwrap();
        assert_eq!(current(&db, repo).unwrap(), p);
        for busy in ["Queued", "Running", "Approval", "Detached"] {
            db.status("a", busy).unwrap();
            p.concurrency = None;
            assert!(save(&db, repo, &p, false).is_err());
        }
        p.concurrency = Some(2);
        p.cross_review = false;
        save(&db, repo, &p, false).unwrap();
        assert!(!stored(&db, repo).unwrap().unwrap().cross_review);
        db.status("a", "Check workspace").unwrap();
        p.concurrency = None;
        db.0.execute("UPDATE tasks SET process_stamp='unknown' WHERE id='a'", [])
            .unwrap();
        assert!(save(&db, repo, &p, false).is_err());
        // An interrupted worktree preparation has no process to reserve a slot.
        db.0.execute("UPDATE tasks SET process_stamp=NULL WHERE id='a'", [])
            .unwrap();
        save(&db, repo, &p, false).unwrap();
        assert_eq!(current(&db, repo).unwrap(), p);
    }
    #[tokio::test]
    async fn setup_failure_keeps_files_retry_and_stop_do_not_launch_a_provider() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        db.prepare("a", "repo", "base", "task", 0).unwrap();
        db.0.execute("UPDATE tasks SET status='Queued',setup_pending=1", [])
            .unwrap();
        recovery::starting(&db, "a").unwrap();
        let db = Mutex::new(db);
        let live = Mutex::new(HashMap::new());
        let session = Session {
            db: &db,
            live: &live,
            id: "a",
            limits: None,
            notify: &|| {},
            review: false,
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let path = dir.path();
        let pending = || db.lock().unwrap().task("a").unwrap().setup_pending;
        assert!(setup(&session, path, "touch keep; exit 7", &mut rx)
            .await
            .unwrap_err()
            .contains("7"));
        assert!(pending() && path.join("keep").exists());
        tx.send(Input::Stop).unwrap();
        assert!(!setup(&session, path, "sleep 15", &mut rx).await.unwrap());
        assert!(pending());
        assert!(setup(&session,path,"test \"$HOME\" = \"$TMPDIR\" && test -z \"$USER\" && test ! -f .env && echo ok >> marker",&mut rx).await.unwrap());
        assert!(!pending());
        assert_eq!(fs::read_to_string(path.join("marker")).unwrap(), "ok\n");
        assert!(db.lock().unwrap().task("a").unwrap().thread.is_none());
    }
}
