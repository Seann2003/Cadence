// The single-instance supervisor serializes admission and recovery through
// the same DB mutex. A run owns its slot from Starting through group exit,
// even when the supervisor restarts or only a helper survives.
use crate::store::Db;
use crate::{err, recovery, Desktop, Result};
use rusqlite::OptionalExtension;

pub fn limit(db: &Db) -> Result<usize> {
    Ok(db
        .setting("concurrency")
        .map_err(err)?
        .and_then(|v| v.parse().ok())
        .filter(|n| (1..=10).contains(n))
        .unwrap_or(2))
}

#[derive(serde::Serialize)]
pub struct Slots {
    pub used: usize,
    detached: usize,
    uncertain: usize,
}

pub fn slots(db: &Db) -> Result<Slots> {
    db.0.query_row(
        "SELECT count(*), count(*) FILTER (WHERE status='Detached'),
        count(*) FILTER (WHERE status='Check workspace') FROM occupied_slots",
        [],
        |r| {
            Ok(Slots {
                used: r.get(0)?,
                detached: r.get(1)?,
                uncertain: r.get(2)?,
            })
        },
    )
    .map_err(err)
}

// Keep submission order among eligible tasks. A saturated project's backlog
// must never reserve a machine slot or stall an unrelated project.
fn try_start(db: &Db, id: &str) -> Result<bool> {
    if slots(db)?.used >= limit(db)? {
        return Ok(false);
    }
    let first: Option<String> =
        db.0.query_row(
            "SELECT t.id FROM tasks t LEFT JOIN project_settings p USING(repo)
         WHERE t.status='Queued' AND (p.concurrency IS NULL OR p.concurrency >
            (SELECT count(*) FROM occupied_slots s WHERE s.repo=t.repo))
         ORDER BY (SELECT max(rowid) FROM runs WHERE task=t.id) LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)?;
    if first.as_deref() != Some(id) {
        return Ok(false);
    }
    recovery::starting(db, id)?;
    Ok(true)
}

impl Desktop {
    pub async fn acquire_slot(&self, id: &str) -> Result<()> {
        loop {
            // Subscribe before checking, so a completion between the query
            // and the await cannot be missed.
            let changed = self.slots_changed.notified();
            if try_start(&self.db.lock().unwrap(), id)? {
                self.slots_changed.notify_waiters();
                return Ok(());
            }
            changed.await;
        }
    }

    pub fn recheck_processes(&self) -> Result<usize> {
        let result = recovery::sweep(&self.db.lock().unwrap());
        // Each recovered task commits independently, including on partial error.
        if !matches!(result, Ok(0)) {
            self.slots_changed.notify_waiters();
        }
        result
    }

    pub fn change_limit(&self, value: usize) -> Result<()> {
        if !(1..=10).contains(&value) {
            return Err("Choose 1 to 10 concurrent agents.".into());
        }
        let live = self.live.lock().unwrap();
        let db = self.db.lock().unwrap();
        if !live.is_empty() || slots(&db)?.used != 0 {
            return Err("Change the limit when all tasks are idle.".into());
        }
        db.save("concurrency", &value.to_string()).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::process::CommandExt,
        process::{Command, Stdio},
    };
    use tokio::time::{timeout, Duration};

    #[test]
    fn excess_unregistered_launches_hold_capacity_until_a_new_boot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.sqlite");
        let mut db = Db::open(&path).unwrap();
        db.save("concurrency", "1").unwrap();
        db.0.execute("INSERT INTO projects VALUES ('repo')", [])
            .unwrap();
        for id in ["one", "two", "next"] {
            db.prepare(id, "repo", "abc", id, 0).unwrap();
            db.status(id, "Ready").unwrap();
            if id != "next" {
                db.queue(id, id, "pending", false).unwrap();
                recovery::starting(&db, id).unwrap();
            }
        }
        drop(db);
        let mut db = Db::open(&path).unwrap();
        assert_eq!(recovery::sweep(&db).unwrap(), 0);
        db.queue("next", "next", "work", false).unwrap();
        for (id, used) in [("one", 2), ("two", 1)] {
            assert_eq!(slots(&db).unwrap().uncertain, used);
            assert!(!try_start(&db, "next").unwrap());
            db.0.execute(
                "UPDATE tasks SET process_stamp=? WHERE id=?",
                [uuid::Uuid::new_v4().to_string(), id.to_string()],
            )
            .unwrap();
            assert_eq!(recovery::sweep(&db).unwrap(), 1);
        }
        assert!(try_start(&db, "next").unwrap());
        assert_eq!(slots(&db).unwrap().used, 1);
    }

    #[tokio::test]
    async fn restart_counts_survivors_until_the_whole_group_exits() {
        let dir = tempfile::tempdir().unwrap();
        let spawn = |group| {
            Command::new("/bin/cat")
                .process_group(group)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        };
        let mut leader = spawn(0);
        let mut helper = spawn(leader.id() as i32);
        let mut other = spawn(0);
        {
            let mut db = Db::open(&dir.path().join("cadence.sqlite")).unwrap();
            db.0.execute_batch(
                "INSERT INTO projects VALUES ('a'),('b');
                INSERT INTO project_settings(repo,identity,mode,setup,claude_trusted,concurrency)
                VALUES('a','a','supervised','',0,1);",
            )
            .unwrap();
            for (id, repo, pid) in [("lost", "a", leader.id()), ("other", "b", other.id())] {
                db.prepare(id, repo, "abc", id, 0).unwrap();
                db.status(id, "Ready").unwrap();
                db.enqueue(id, id, "run", false, Some("codex"), None)
                    .unwrap();
                recovery::starting(&db, id).unwrap();
                recovery::register(&db, id, pid).unwrap();
                db.status(id, "Running").unwrap();
            }
            db.prepare("failed-preparation", "b", "abc", "No agent", 0)
                .unwrap();
        }
        let app = Desktop::open(dir.path().to_owned()).unwrap();
        let check = |used, detached, uncertain| {
            let s = slots(&app.db.lock().unwrap()).unwrap();
            assert_eq!(
                (s.used, s.detached, s.uncertain),
                (used, detached, uncertain)
            );
        };
        check(2, 2, 0);
        assert_eq!(app.recheck_processes().unwrap(), 0);
        assert!(app.change_limit(3).is_err());
        {
            let mut db = app.db.lock().unwrap();
            for (id, repo) in [("wait-a", "a"), ("first-b", "b"), ("second-b", "b")] {
                db.prepare(id, repo, "abc", id, 0).unwrap();
                db.status(id, "Ready").unwrap();
                db.queue(id, id, "run", false).unwrap();
            }
        }
        let blocked = |id| timeout(Duration::from_millis(30), app.acquire_slot(id));
        assert!(blocked("first-b").await.is_err());
        drop(leader.stdin.take());
        leader.wait().unwrap();
        assert_eq!(app.recheck_processes().unwrap(), 1);
        check(2, 1, 1);
        assert!(blocked("first-b").await.is_err());

        // Wait before releasing the process to exercise the wakeup path.
        let release = async {
            tokio::task::yield_now().await;
            drop(other.stdin.take());
            other.wait().unwrap();
            assert_eq!(app.recheck_processes().unwrap(), 1);
            assert!(!try_start(&app.db.lock().unwrap(), "second-b").unwrap());
        };
        let (result, ()) = tokio::join!(
            timeout(Duration::from_secs(2), app.acquire_slot("first-b")),
            release
        );
        result.unwrap().unwrap();
        check(2, 0, 1);
        app.db
            .lock()
            .unwrap()
            .status("first-b", "Finished")
            .unwrap();
        assert!(blocked("wait-a").await.is_err());
        blocked("second-b").await.unwrap().unwrap();
        drop(helper.stdin.take());
        helper.wait().unwrap();
        assert_eq!(app.recheck_processes().unwrap(), 1);
        assert_eq!(app.recheck_processes().unwrap(), 0);
        check(1, 0, 0);
        blocked("wait-a").await.unwrap().unwrap();
        check(2, 0, 0);
        let db = app.db.lock().unwrap();
        let released: usize = db.0.query_row(
            "SELECT count(*) FROM tasks WHERE status='Interrupted' AND running_provider IS NULL",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(released, 2);
    }
}
