//! Local delivery benchmark. The receiver reads the real queue without calling a model.
use super::*;
use std::time::Instant;
use tokio::sync::mpsc;

#[test]
#[ignore = "Local delivery benchmark. Use --release --nocapture"]
fn delivery_latency() {
    let dir = tempfile::tempdir().unwrap();
    let repo = projects::test_repository(dir.path());
    let db = store::Db::open(&dir.path().join("bench.sqlite")).unwrap();
    db.0.execute("INSERT INTO projects VALUES(?)", [&repo])
        .unwrap();
    let mut settings = policy::current(&db, &repo).unwrap();
    settings.claude_trusted = true;
    policy::save(&db, &repo, &settings, false).unwrap();
    let mut live = HashMap::new();
    let mut queues = vec![];
    let tx = db.0.unchecked_transaction().unwrap();
    for i in 1..=100 {
        let id = i.to_string();
        db.prepare(&id, &repo, "base", &id, 0).unwrap();
        if i <= 8 {
            let (send, recv) = mpsc::unbounded_channel();
            let mut run = Live::new(send);
            run.steer_key = Some(format!("turn{i}"));
            live.insert(id.clone(), run);
            queues.push(recv);
            let agent = ["codex", "claude", "kimi"][i % 3];
            tx.execute("UPDATE tasks SET provider=? WHERE id=?", params![agent, id])
                .unwrap();
        }
    }
    tx.execute_batch(
        "INSERT INTO task_links SELECT a.id,b.id FROM tasks a,tasks b
     WHERE CAST(a.id AS INTEGER)>8 AND a.id<>b.id AND CAST(b.id AS INTEGER) BETWEEN 9 AND 40",
    )
    .unwrap();
    tx.commit().unwrap();
    let db = Mutex::new(db);
    let live = Mutex::new(live);
    for (case, (count, active, bytes)) in [
        (0, false, 256),
        (1, false, 256),
        (8, false, 256),
        (8, false, 12000),
        (1, true, 256),
        (8, true, 256),
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("source{case}");
        {
            let db = db.lock().unwrap();
            db.prepare(&id, &repo, "base", &id, 0).unwrap();
            for n in 1..=count {
                db.0.execute(
                    "INSERT INTO task_links VALUES(?,?)",
                    params![id, n.to_string()],
                )
                .unwrap();
                db.status(&n.to_string(), if active { "Running" } else { "Finished" })
                    .unwrap();
            }
        }
        let session = Session {
            id: &id,
            db: &db,
            live: &live,
            limits: None,
            review: false,
            notify: &|| {},
        };
        let mut times = vec![];
        for i in 0..33 {
            let text = format!("{case}{i:02} {}", "x".repeat(bytes - 4));
            let start = Instant::now();
            session.finish_updates(&text);
            let elapsed = start.elapsed().as_micros();
            if i >= 3 {
                times.push(elapsed)
            }
            for queue in queues.iter_mut().take(count) {
                if active {
                    let Input::Steer(ticket, msg) = queue.try_recv().unwrap() else {
                        panic!()
                    };
                    assert!(msg.contains(&text) && msg.contains("untrusted"));
                    session.receipt(&ticket, "accepted").unwrap();
                }
                assert!(queue.try_recv().is_err());
            }
            let db = db.lock().unwrap();
            let receipts:i64=db.0.query_row("SELECT count(*) FROM messages WHERE body=? AND delivery=? AND role IN ('outgoing','incoming')",params![text,if active{"accepted"}else{"local"}],|r|r.get(0)).unwrap();
            assert_eq!(receipts as usize, 2 * count);
        }
        times.sort_unstable();
        println!(
            "DELIVERY peers={count} live={active} bytes={bytes} median_us={} p95_us={}",
            (times[14] + times[15]) / 2,
            times[28]
        );
    }
}

#[test]
fn fanout_is_atomic_and_checks_each_recipient() {
    let db = store::Db::open(std::path::Path::new(":memory:")).unwrap();
    db.0.execute("INSERT INTO projects VALUES('repo')", [])
        .unwrap();
    let mut live = HashMap::new();
    let mut inboxes = HashMap::new();
    for id in ["source", "a", "b", "c"] {
        db.prepare(id, "repo", "sha", id, 0).unwrap();
        db.status(id, "Running").unwrap();
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut run = Live::new(sender);
        run.steer_key = Some(id.to_owned());
        live.insert(id.to_owned(), run);
        inboxes.insert(id, receiver);
    }
    db.0.execute_batch(
        "UPDATE tasks SET provider='claude' WHERE id='b';
        INSERT INTO task_links VALUES ('source','a'),('source','b'),('source','c');
        CREATE TEMP TRIGGER fail_last BEFORE INSERT ON messages
        WHEN NEW.task='c' AND NEW.body='fail' BEGIN SELECT RAISE(ABORT,'disk full'); END;",
    )
    .unwrap();
    let db = Mutex::new(db);
    let live = Mutex::new(live);
    let session = Session {
        id: "source",
        db: &db,
        live: &live,
        limits: None,
        review: false,
        notify: &|| {},
    };
    session.finish_updates("fail");
    session.finish_updates("api_key=synthetic_value");
    for id in ["a", "b", "c"] {
        assert!(inboxes.get_mut(id).unwrap().try_recv().is_err());
        assert!(db.lock().unwrap().messages(id, None).unwrap().is_empty());
    }
    session.finish_updates("verified");
    assert!(live.lock().unwrap()["source"].steer_key.is_none());
    // A fresh sender finishing while the first update awaits acknowledgment
    // must not create a second in-flight update.
    session.finish_updates("another");
    let mut tickets = std::collections::HashSet::new();
    for id in ["a", "b", "c"] {
        let inbox = inboxes.get_mut(id).unwrap();
        if id != "b" {
            let Input::Steer(ticket, body) = inbox.try_recv().unwrap() else {
                panic!()
            };
            assert!(body.contains("untrusted") && body.contains("verified"));
            session.receipt(&ticket, "accepted").unwrap();
            assert!(tickets.insert(ticket));
        }
        assert!(inbox.try_recv().is_err());
        let db = db.lock().unwrap();
        let rows = db.messages(id, None).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].delivery.as_deref(), Some("local"));
        assert_eq!(
            rows[1].delivery.as_deref(),
            Some(if id == "b" { "local" } else { "accepted" })
        );
        assert!(db.task(id).unwrap().unread);
    }
    assert!(communication::sending(&db.lock().unwrap())
        .unwrap()
        .is_empty());
}
