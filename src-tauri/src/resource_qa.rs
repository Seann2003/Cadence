// Compiled only into the lifecycle harness. Run via qa/resources.py.
use super::*;
use std::path::Path;

pub(super) fn seed(state: &Desktop, repo: &str) {
    let db = state.db.lock().unwrap();
    let tx = db.0.unchecked_transaction().unwrap();
    let body = "long message ".repeat(300);
    for i in 0..100 {
        let id = format!("history-{i}");
        db.prepare(&id, repo, "base", &id, 0).unwrap();
        db.status(&id, "Finished").unwrap();
        let count = if i == 99 { 600 } else { 1 };
        for j in 0..count {
            db.msg(
                &id,
                "user",
                &format!("{id} page {j} {}", if count > 1 { &body } else { "" }),
            )
            .unwrap();
        }
    }
    tx.commit().unwrap();
}

fn sample(dir: &Path, phase: &str) {
    // The sampler lives outside the app's process tree.
    fs::write(dir.join(phase), std::process::id().to_string()).unwrap();
    until("footprint sample", || {
        dir.join(format!("{phase}.done")).exists()
    });
}

fn choose(app: &AppHandle, name: &str) {
    let script = format!(
        r#"(() => {{
        const row = Array.from(document.querySelectorAll('.sessionRow')).find(b=>b.title.split('\n')[0]==='{name}');
        if (!row || row.disabled) return false;
        row.click();
        return true;
    }})()"#
    );
    until("select task", || web(app, &script));
}

pub(super) fn run(app: &AppHandle, id: &str, start: impl Fn(&str) -> String, dir: &Path) {
    let state = app.state::<Shared>();
    let key = start("decline");
    assert!(web(
        app,
        "(() => {document.querySelector('.moreRows').click();return true})()"
    ));
    for i in 0..100 {
        choose(app, &format!("history-{i}"));
        let ready = format!(
            "document.querySelector('.prompt')?.textContent.startsWith('history-{i} page ')==true"
        );
        until("rendered history", || web(app, &ready));
        assert_eq!(pending(app, id), key);
        if matches!(i, 24 | 49 | 74) {
            sample(dir, &format!("switch-{}", i + 1));
        }
    }
    for page in (0..10).rev() {
        let ready = format!("document.querySelectorAll('.prompt').length===60 && document.querySelector('.prompt').textContent.startsWith('history-99 page {} ')",page*60);
        until("bounded long history page", || web(app, &ready));
        if page > 0 {
            assert!(web(app, "(() => {Array.from(document.querySelectorAll('.paging button')).find(b=>b.textContent.includes('Older')).click();return true})()"));
        }
    }
    sample(dir, "long");
    respond(app.state(), id.into(), key, false).unwrap();
    until("offscreen completion", || !state.busy());
    choose(app, "Lifecycle test");
    until("background result", || {
        web(
            app,
            "document.querySelector('.message')?.textContent.includes('decline')===true",
        )
    });
    assert_eq!(state.task(id).unwrap().status, "Finished");
    for i in 1..=10 {
        start("decline");
        let pid: u32 = state
            .db
            .lock()
            .unwrap()
            .0
            .query_row("SELECT pid FROM tasks WHERE id=?", [id], |r| r.get(0))
            .unwrap();
        stop(app.state(), id.into()).unwrap();
        until("confirmed stop", || {
            !state.busy() && state.task(id).unwrap().status == "Stopped"
        });
        assert!(recovery::group_gone(pid));
        assert_eq!(
            scheduling::slots(&state.db.lock().unwrap()).unwrap().used,
            0
        );
        until("approval removed", || {
            web(app, "document.querySelector('.request')===null")
        });
        if matches!(i, 2 | 5 | 10) {
            sample(dir, &format!("stop-{i}"));
        }
    }
    thread::sleep(Duration::from_secs(60));
    sample(dir, "settled");
    app.exit(0);
}
