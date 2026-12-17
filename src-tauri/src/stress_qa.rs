//! The real supervisor owns the queue, worktrees, process groups and SQLite.
//! Only the window notifications and signed-in Codex binary are replaced.
use super::*;
use std::{
    collections::HashSet,
    path::Path,
    sync::mpsc::sync_channel,
    time::{Duration, Instant},
};

// A failed assertion must not strand fixtures waiting for a reply.
struct StopOnDrop(Shared);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        if let Ok(live) = self.0.live.lock() {
            for run in live.values() {
                let _ = run.tx.send(Input::Stop);
            }
        }
    }
}

#[test]
fn ten_tasks_respect_global_and_project_limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::open(dir.path().join("state")).unwrap();
    desktop.providers.get_mut().unwrap().insert(
        "codex",
        Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../qa/codex_fixture.py")),
    );
    let state = Arc::new(desktop);
    let capped = projects::test_repository(dir.path());
    let second = tempfile::tempdir_in(dir.path()).unwrap();
    let other = projects::test_repository(second.path());
    let _cleanup = StopOnDrop(state.clone());
    {
        let db = state.db.lock().unwrap();
        db.0.execute("INSERT INTO projects VALUES(?),(?)", params![capped, other])
            .unwrap();
        let mut policy = policy::current(&db, &capped).unwrap();
        policy.concurrency = Some(1);
        policy::save(&db, &capped, &policy, false).unwrap();
        // Record every launch, including ones that finish between assertions.
        // A second process for a task will violate the primary key.
        db.0.execute_batch(
            "CREATE TEMP TABLE launches(
                task TEXT PRIMARY KEY, pid INTEGER, repo TEXT, active INTEGER, in_project INTEGER
            );
            CREATE TEMP TRIGGER observe AFTER UPDATE OF pid ON tasks
            WHEN NEW.pid IS NOT NULL BEGIN
                INSERT INTO launches SELECT NEW.id, NEW.pid, NEW.repo, count(*), sum(repo=NEW.repo)
                FROM tasks WHERE pid IS NOT NULL;
            END;",
        )
        .unwrap();
    }

    let (wake, events) = sync_channel(1);
    let submit = |id: &str, action: String| {
        let wake = wake.clone();
        submit_run(
            &state,
            move |_| {
                let _ = wake.try_send(());
            },
            id.into(),
            action,
            "decline".into(),
            None,
            None,
        )
        .unwrap();
    };
    // Fixtures wait at Approval until explicitly answered. Wait for transitions
    // instead of guessing how fast Git, the scheduler or Python will run.
    let wait = |approvals: usize, queued: usize, stopped: usize| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let tasks = state.db.lock().unwrap().for_list().unwrap();
            let count = |status: &str| tasks.iter().filter(|t| t.status == status).count();
            if count("Approval") == approvals
                && count("Queued") == queued
                && count("Stopped") == stopped
                && count("Finished") + count("Ready") + approvals + queued + stopped == tasks.len()
            {
                return tasks;
            }
            if count("Failed") + count("Check workspace") > 0
                || events
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .is_err()
            {
                panic!(
                    "Unexpected task states: {:?}",
                    tasks
                        .iter()
                        .map(|t| (&t.title, &t.status))
                        .collect::<Vec<_>>()
                );
            }
        }
    };
    let mut branches = HashSet::new();
    let mut ids = Vec::new();
    for repo in [&capped, &other] {
        for n in 0..5 {
            let id = prepare_task(
                &state,
                NewTask {
                    repo: repo.clone(),
                    title: format!("{} {n}", if repo == &capped { "capped" } else { "other" }),
                    id: Uuid::new_v4().to_string(),
                    budget: 100,
                    provider: "codex".into(),
                    mode: None,
                },
            )
            .unwrap();
            let path = state.trees.join(&id);
            let branch = workspace::git(&path, &["symbolic-ref", "--short", "HEAD"]).unwrap();
            assert_eq!(branch, workspace::branch(&id));
            assert!(branches.insert(branch));
            ids.push(id);
        }
    }

    // Establish who holds the first slot, then enqueue the other nine without
    // waiting for any provider to finish. Replay the same action in each repo.
    for (index, id) in ids.iter().enumerate() {
        let action = Uuid::new_v4().to_string();
        submit(id, action.clone());
        if index == 0 || index == 5 {
            submit(id, action);
        }
        if index == 0 {
            wait(1, 0, 0);
        }
    }

    // Both queues have waiters. Cancel one of each while both slots are held,
    // then retry with new action IDs. No provider should start on cancellation.
    let pending = wait(2, 8, 0);
    for repo in [&capped, &other] {
        let t = pending
            .iter()
            .find(|t| t.repo == *repo && t.status == "Queued")
            .unwrap();
        state.live.lock().unwrap()[&t.id]
            .tx
            .send(Input::Stop)
            .unwrap();
    }
    for t in wait(2, 6, 2).iter().filter(|t| t.status == "Stopped") {
        assert!(!t.has_thread && t.tokens.is_none() && t.setup_pending);
        submit(&t.id, Uuid::new_v4().to_string());
    }

    // Keep the capped project's first approval pending while the other project
    // drains. Afterwards one global slot must stay free despite the backlog.
    for remaining in (1..=10).rev() {
        let expected = if remaining > 5 { &other } else { &capped };
        let active = if remaining > 5 { 2 } else { 1 };
        let tasks = wait(active, remaining - active, 0);
        assert_eq!(
            scheduling::slots(&state.db.lock().unwrap()).unwrap().used,
            active
        );
        let t = tasks
            .iter()
            .find(|t| t.repo == *expected && t.status == "Approval")
            .unwrap();
        let mut live = state.live.lock().unwrap();
        let run = live.get_mut(&t.id).unwrap();
        assert_eq!(run.requests.len(), 1);
        assert_eq!(Path::new(&run.requests[0].cwd), state.trees.join(&t.id));
        let key = run.requests[0].key.clone();
        run.answer(&key, false).unwrap();
    }
    let completed = wait(0, 0, 0);
    assert_eq!(completed.len(), 10);
    assert!(!state.busy());
    assert_eq!(
        scheduling::slots(&state.db.lock().unwrap()).unwrap().used,
        0
    );
    let db = state.db.lock().unwrap();
    for t in completed {
        assert_eq!(t.tokens, Some(15));
        let history = db.messages(&t.id, None).unwrap();
        assert_eq!(
            history
                .iter()
                .filter(|m| m.role == "assistant" && m.body == "decline")
                .count(),
            1
        );
    }
    let (starts, peak, project_peak, runs, uncleared): (usize, usize, usize, usize, usize) =
        db.0.query_row(
            "SELECT count(*), max(active), max(in_project) FILTER (WHERE repo=?),
                (SELECT count(*) FROM runs),
                (SELECT count(*) FROM tasks WHERE pid IS NOT NULL
                  OR process_stamp IS NOT NULL OR running_provider IS NOT NULL)
             FROM launches",
            [&capped],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap();
    assert_eq!((starts, peak, project_peak), (10, 2, 1));
    assert_eq!(runs, 12); // Ten completed runs plus two queued cancellations.
    assert_eq!(uncleared, 0);
    let mut pids = db.0.prepare("SELECT pid FROM launches").unwrap();
    for pid in pids.query_map([], |r| r.get(0)).unwrap() {
        assert!(recovery::group_gone(pid.unwrap()));
    }
}

/// Same ten warmed worktrees at every supported concurrency limit.
/// Measure submit through process teardown and durable local result delivery.
#[test]
#[ignore = "Local process concurrency sweep. Run in release with --nocapture"]
fn parallel_sweep() {
    let dir = tempfile::tempdir().unwrap();
    let mut desktop = Desktop::open(dir.path().join("state")).unwrap();
    desktop.providers.get_mut().unwrap().insert(
        "codex",
        Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../qa/codex_fixture.py")),
    );
    let state = Arc::new(desktop);
    let _cleanup = StopOnDrop(state.clone());
    let repo = projects::test_repository(dir.path());
    register(&state, &repo).unwrap();
    let ids: Vec<_> = (0..10)
        .map(|n| {
            prepare_task(
                &state,
                NewTask {
                    repo: repo.clone(),
                    title: format!("Part {n}"),
                    id: Uuid::new_v4().to_string(),
                    budget: 0,
                    provider: "codex".into(),
                    mode: None,
                },
            )
            .unwrap()
        })
        .collect();
    {
        let db = state.db.lock().unwrap();
        db.prepare("collector", &repo, "sha", "Collector", 0)
            .unwrap();
        for id in &ids {
            db.0.execute("INSERT INTO task_links VALUES(?,'collector')", [id])
                .unwrap();
        }
    }
    let (wake, events) = sync_channel(1);
    let mut samples = [const { Vec::new() }; 10];
    for (round, slots) in [2]
        .into_iter()
        .chain(1..=10)
        .chain((1..=10).rev())
        .chain([5, 1, 7, 3, 9, 2, 6, 10, 4, 8])
        .enumerate()
    {
        state.change_limit(slots).unwrap();
        let start = Instant::now();
        let prefix = format!("parallel-probe-{round}-");
        for (n, id) in ids.iter().enumerate() {
            let notify = wake.clone();
            submit_run(
                &state,
                move |_| {
                    let _ = notify.try_send(());
                },
                id.clone(),
                Uuid::new_v4().to_string(),
                format!("{prefix}{n}"),
                None,
                None,
            )
            .unwrap();
        }
        while state.busy() {
            events
                .recv_timeout(Duration::from_secs(30).saturating_sub(start.elapsed()))
                .unwrap();
        }
        let elapsed = start.elapsed().as_millis();
        let db = state.db.lock().unwrap();
        for (n, id) in ids.iter().enumerate() {
            let task = db.task(id).unwrap();
            assert_eq!(
                task.status,
                "Finished",
                "{:?}",
                db.messages(id, None)
                    .unwrap()
                    .iter()
                    .map(|m| &m.body)
                    .collect::<Vec<_>>()
            );
            let got:usize=db.0.query_row("SELECT count(*) FROM messages WHERE task='collector' AND role='incoming' AND body=? AND delivery='local'",[format!("{prefix}{n}")],|r|r.get(0)).unwrap();
            assert_eq!(got, 1);
        }
        assert_eq!(scheduling::slots(&db).unwrap().used, 0);
        if round > 0 {
            samples[slots - 1].push(elapsed);
        }
    }
    for (i, mut times) in samples.into_iter().enumerate() {
        times.sort_unstable();
        println!("PARALLEL slots={} ms={times:?}", i + 1);
    }
}
