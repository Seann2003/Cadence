//! Reconcile persisted runs after losing the provider's private stdio channel.
//! Sweeps never send signals. Only a separate user-confirmed action can stop a detached group.
use crate::{err, store::Db, Result};
use rusqlite::params;
use std::{io, mem::MaybeUninit};
use uuid::Uuid;

// Unlike wall time, the kernel boot identifier survives sleep and clock changes.
pub(crate) fn boot() -> Result<Uuid> {
    let mut bytes = [0u8; 37];
    let mut size = bytes.len();
    // SAFETY: sysctl receives a writable buffer with its exact capacity and no new value.
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || !(36..=37).contains(&size) {
        return Err("Could not verify the macOS boot session.".into());
    }
    Uuid::try_parse_ascii(&bytes[..36]).map_err(err)
}

// The app launches a separate process group per provider and retains the
// leader until teardown. A different process at the same PID is not ours.
pub(crate) fn identity(pid: i32, boot: Uuid) -> Option<String> {
    if pid <= 1 {
        return None;
    }
    let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: this flavor writes one proc_bsdinfo. Read only a complete result.
    let len = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if len != size {
        return None;
    }
    let info = unsafe { info.assume_init() };
    if info.pbi_uid != unsafe { libc::geteuid() }
        || info.pbi_pid != pid as u32
        || info.pbi_pgid != info.pbi_pid
        || info.pbi_start_tvsec == 0
    {
        return None;
    }
    Some(format!(
        "{boot}:{pid}:{}:{}",
        info.pbi_start_tvsec, info.pbi_start_tvusec
    ))
}

pub fn starting(db: &Db, id: &str) -> Result<()> {
    let stamp = boot()?.to_string();
    // This marker also covers the gap between fork and registration. During
    // the same boot an unidentified child must keep the workspace locked.
    let n =
        db.0.execute(
            "UPDATE tasks SET status='Starting',pid=NULL,process_stamp=?
         WHERE id=? AND status='Queued' AND pid IS NULL",
            params![stamp, id],
        )
        .map_err(err)?;
    if n != 1 {
        return Err("This task no longer owns a launch slot.".into());
    }
    Ok(())
}

pub fn register(db: &Db, id: &str, pid: u32) -> Result<()> {
    let token = identity(i32::try_from(pid).map_err(err)?, boot()?)
        .ok_or("Could not verify the new process group.")?;
    if db
        .0
        .execute(
            "UPDATE tasks SET pid=?,process_stamp=? WHERE id=?",
            params![pid, token, id],
        )
        .map_err(err)?
        != 1
    {
        return Err("The task no longer exists.".into());
    }
    Ok(())
}

fn absent(target: i32) -> bool {
    // Signal 0 probes existence only. EPERM and all other errors stay unknown.
    let rc = unsafe { libc::kill(target, 0) };
    rc != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

pub fn group_gone(pid: u32) -> bool {
    i32::try_from(pid).is_ok_and(|pid| pid > 1 && absent(-pid) && absent(pid))
}

// The CLI can exit just before its helpers. Wait while the run still owns
// its permits. Never signal a group once its leader has been reaped.
pub async fn wait_for_helpers(pid: u32) {
    use tokio::time::{sleep, Duration};
    for _ in 0..20 {
        if group_gone(pid) {
            return;
        }
        sleep(Duration::from_millis(50)).await;
    }
}

fn classify(pid: Option<i64>, stamp: Option<&str>, boot: Uuid) -> &'static str {
    if let Some(previous) = stamp
        .and_then(|token| token.split(':').next())
        .and_then(|s| Uuid::try_parse(s).ok())
    {
        if previous != boot {
            return "Interrupted";
        }
    }
    let Some(pid) = pid.and_then(|n| i32::try_from(n).ok()).filter(|n| *n > 1) else {
        return "Check workspace";
    };
    if group_gone(pid as u32) {
        "Interrupted"
    } else if stamp.is_some() && identity(pid, boot).as_deref() == stamp {
        "Detached"
    } else {
        // This includes group survivors, denied inspection, PID reuse, and
        // pre-upgrade rows which only have a PID.
        "Check workspace"
    }
}

// Called under the live and database locks. Match the confirmation to the
// original run, then re-read the leader identity immediately before signalling.
// A lone surviving helper cannot prove ownership of its process group.
fn stop_detached(db: &Db, id: &str, run: &str) -> Result<u32> {
    let task = db.task(id).map_err(err)?;
    if task.detached_run.as_deref() != Some(run) {
        return Err("The detached run changed. Recheck the task.".into());
    }
    let (pid, stamp): (i32, String) =
        db.0.query_row(
            "SELECT pid, process_stamp FROM tasks WHERE id=? AND status='Detached'",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(err)?;
    let boot = boot()?;
    if pid <= 1 || pid == unsafe { libc::getpgrp() } || identity(pid, boot).as_ref() != Some(&stamp)
    {
        return Err("Cannot verify the detached process. Nothing was stopped.".into());
    }
    db.msg(
        id,
        "system",
        "Force stop requested for the detached process group.",
    )
    .map_err(err)?;
    if identity(pid, boot).as_ref() != Some(&stamp) {
        return Err("Process identity changed. Nothing was stopped.".into());
    }
    // SAFETY: this is the verified, same-user group created for this run.
    if unsafe { libc::killpg(pid, libc::SIGKILL) } != 0 {
        return Err(format!(
            "Could not stop the process group: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(pid as u32)
}

#[tauri::command]
pub async fn force_stop(
    state: tauri::State<'_, crate::Shared>,
    app: tauri::AppHandle,
    id: String,
    run: String,
) -> Result<()> {
    let result = {
        let live = state.live.lock().unwrap();
        if live.contains_key(&id) {
            return Err("This task is connected. Use Stop instead.".into());
        }
        stop_detached(&state.db.lock().unwrap(), &id, &run)
    };
    if let Ok(pid) = &result {
        wait_for_helpers(*pid).await;
    }
    // Only the normal sweep can release the reservation once exit is proven.
    state.recheck_processes()?;
    crate::refresh(&app);
    result.map(|_| ())
}

pub fn sweep(db: &Db) -> Result<usize> {
    let mut statement = db.0.prepare(
        "SELECT id,status,pid,process_stamp FROM tasks WHERE status IN ('Check workspace','Detached')"
    ).map_err(err)?;
    let pending = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(err)?;
    if pending.is_empty() {
        return Ok(0);
    }
    let boot = boot()?;
    let mut changed = 0;
    for (id, old, pid, stamp) in pending {
        let state = classify(pid, stamp.as_deref(), boot);
        if state == old {
            continue;
        }
        let tx = db.0.unchecked_transaction().map_err(err)?;
        let n = tx
            .execute(
                "UPDATE tasks SET status=?1,
             running_provider=CASE WHEN ?1='Interrupted' THEN NULL ELSE running_provider END,
             pid=CASE WHEN ?1='Interrupted' THEN NULL ELSE pid END,
             process_stamp=CASE WHEN ?1='Interrupted' THEN NULL ELSE process_stamp END
             WHERE id=?2 AND status=?3 AND pid IS ?4 AND process_stamp IS ?5",
                params![state, id, old, pid, stamp],
            )
            .map_err(err)?;
        if n == 1 {
            let reason = match state {
                "Interrupted" => "The previous process has exited. Check the task files before continuing.",
                "Detached" => "The previous process is still running without a connection. Cadence will recheck before allowing another run.",
                _ => "Process ownership is uncertain. No process was stopped. The workspace remains locked.",
            };
            db.msg(&id, "system", reason).map_err(err)?;
            changed += 1;
        }
        tx.commit().map_err(err)?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
        sync::{Barrier, Mutex},
    };

    #[test]
    fn force_stop_requires_a_matching_detached_run_and_releases_only_after_exit() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Db::open(&dir.path().join("test.sqlite")).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        db.prepare("id", "repo", "abc", "task", 0).unwrap();
        db.status("id", "Ready").unwrap();
        db.queue("id", "current", "test", false).unwrap();
        starting(&db, "id").unwrap();
        let mut process = Command::new("/bin/cat")
            .process_group(0)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut helper = Command::new("/bin/cat")
            .process_group(process.id() as i32)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        register(&db, "id", process.id()).unwrap();
        assert!(stop_detached(&db, "id", "current").is_err());
        db.status("id", "Detached").unwrap();
        assert!(stop_detached(&db, "id", "previous").is_err());
        db.0.execute("UPDATE tasks SET process_stamp='wrong'", [])
            .unwrap();
        assert!(stop_detached(&db, "id", "current").is_err());
        assert!(process.try_wait().unwrap().is_none());
        register(&db, "id", process.id()).unwrap();
        stop_detached(&db, "id", "current").unwrap();
        assert_eq!(db.task("id").unwrap().status, "Detached");
        assert!(!process.wait().unwrap().success());
        assert!(!helper.wait().unwrap().success());
        assert_eq!(sweep(&db).unwrap(), 1);
        assert_eq!(db.task("id").unwrap().status, "Interrupted");
        assert!(stop_detached(&db, "id", "current").is_err());
        assert!(db
            .messages("id", None)
            .unwrap()
            .iter()
            .any(|m| m.body.contains("Force stop")));
    }

    #[test]
    fn survivor_detaches_then_unlocks_once_after_exit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("task.sqlite");
        let mut db = Db::open(&path).unwrap();
        db.0.execute("INSERT INTO projects(path) VALUES('repo')", [])
            .unwrap();
        for id in ["lost", "starting"] {
            db.prepare(id, "repo", "abc", "test", 0).unwrap();
            db.status(id, "Ready").unwrap();
            db.queue(id, id, "work", false).unwrap();
            starting(&db, id).unwrap();
        }
        let mut child = Command::new("/bin/cat")
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        register(&db, "lost", child.id()).unwrap();
        db.status("lost", "Approval").unwrap();
        assert_eq!(sweep(&db).unwrap(), 0);
        drop(db);
        let mut db = Db::open(&path).unwrap();
        assert_eq!(sweep(&db).unwrap(), 1);
        assert_eq!(db.task("lost").unwrap().status, "Detached");
        assert_eq!(db.task("starting").unwrap().status, "Check workspace");
        assert!(db.queue("lost", "second", "retry", false).is_err());
        assert_eq!(sweep(&db).unwrap(), 0);
        assert!(child.try_wait().unwrap().is_none());
        drop(child.stdin.take());
        child.wait().unwrap();
        assert_eq!(sweep(&db).unwrap(), 1);
        assert_eq!(db.task("lost").unwrap().status, "Interrupted");
        assert_eq!(
            db.0.query_row(
                "SELECT pid IS NULL AND process_stamp IS NULL FROM tasks WHERE id='lost'",
                [],
                |r| r.get::<_, i32>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(sweep(&db).unwrap(), 0);
        let db = Mutex::new(db);
        let barrier = Barrier::new(2);
        let attempts = std::thread::scope(|scope| {
            let resume = || {
                barrier.wait();
                db.lock()
                    .unwrap()
                    .queue("lost", "second", "resume", false)
                    .unwrap()
            };
            let a = scope.spawn(resume);
            let b = scope.spawn(resume);
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_ne!(attempts[0], attempts[1]);
        assert!(db
            .lock()
            .unwrap()
            .queue("lost", "third", "resume", false)
            .is_err());
    }

    #[tokio::test]
    async fn group_survivor_prevents_relaunch_even_after_leader_exit() {
        let mut leader = Command::new("/bin/cat")
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = leader.id() as i32;
        let boot = boot().unwrap();
        let stamp = identity(pid, boot).unwrap();
        let mut helper = Command::new("/bin/cat")
            .process_group(pid)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        drop(leader.stdin.take());
        leader.wait().unwrap();
        // A helper still running after the grace period must keep the lock.
        wait_for_helpers(pid as u32).await;
        assert_eq!(
            classify(Some(pid.into()), Some(&stamp), boot),
            "Check workspace"
        );
        let release = async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            drop(helper.stdin.take());
            helper.wait().unwrap();
        };
        let wait = async {
            wait_for_helpers(pid as u32).await;
            assert!(group_gone(pid as u32));
        };
        tokio::join!(wait, release);
        assert_eq!(
            classify(Some(pid.into()), Some(&stamp), boot),
            "Interrupted"
        );
    }

    #[test]
    fn reused_pid_unknown_and_reboot_clears_unregistered_attempt() {
        let this = boot().unwrap();
        let other = Uuid::new_v4().to_string();
        let pid = Some(std::process::id() as i64);
        assert_eq!(classify(pid, None, this), "Check workspace");
        assert_eq!(
            classify(pid, Some(&format!("{this}:123:1:1")), this),
            "Check workspace"
        );
        assert_eq!(classify(None, Some(&other), this), "Interrupted");
        assert_eq!(
            classify(pid, Some(&format!("{other}:123:1:1")), this),
            "Interrupted"
        );
        assert_eq!(classify(Some(-1), None, this), "Check workspace");
    }

    #[tokio::test]
    async fn resume_rechecks_read_only_permissions_and_keeps_files_on_expiry() {
        use crate::provider::Session;
        use std::{collections::HashMap, fs, path::Path, time::Duration};
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().canonicalize().unwrap();
        let draft = cwd.join("work");
        fs::write(&draft, "in progress").unwrap();
        let db = Db::open(&cwd.join("state.sqlite")).unwrap();
        db.0.execute("INSERT INTO projects(path) VALUES('repo')", [])
            .unwrap();
        db.prepare("task", "repo", "abc", "saved", 100).unwrap();
        db.0.execute(
            "UPDATE tasks SET mode_override='read-only',status='Ready'",
            [],
        )
        .unwrap();
        let db = Mutex::new(db);
        let live = Mutex::new(HashMap::new());
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qa/codex_fixture.py");
        let session = Session {
            db: &db,
            live: &live,
            review: false,
            id: "task",
            limits: None,
            notify: &|| {},
        };
        for action in ["start", "resume", "expired"] {
            {
                let mut d = db.lock().unwrap();
                if action == "expired" {
                    d.0.execute("UPDATE tasks SET thread='expired'", [])
                        .unwrap();
                }
                d.queue("task", action, "decline", false).unwrap();
                starting(&d, "task").unwrap();
            }
            // With no live request handler, an approval can only be declined by the adapter.
            let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
            let result = tokio::time::timeout(
                Duration::from_secs(8),
                session.run(&fixture, &cwd, "decline", rx),
            )
            .await
            .unwrap();
            let d = db.lock().unwrap();
            let task = d.task("task").unwrap();
            assert_eq!(task.tokens, Some(15));
            assert_eq!(fs::read_to_string(&draft).unwrap(), "in progress");
            if action == "expired" {
                assert!(result.unwrap_err().contains("expired"));
                assert_eq!(task.thread.as_deref(), Some("expired"));
            } else {
                assert_eq!(result.unwrap(), "Finished");
                assert_eq!(task.thread.as_deref(), Some("readonly-builder"));
                d.0.execute("UPDATE tasks SET status='Check workspace'", [])
                    .unwrap();
                assert_eq!(sweep(&d).unwrap(), 1);
                assert_eq!(d.task("task").unwrap().status, "Interrupted");
            }
        }
    }
}
