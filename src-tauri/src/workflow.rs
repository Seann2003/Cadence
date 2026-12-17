//! Local project guidance, task evidence and checks of a frozen integration tree.
use crate::{
    err, integration, policy,
    provider::{Input, Session},
    recovery,
    store::{redact, Db, Task},
    workspace::{git, git_index},
    Desktop, Result, Shared,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    os::unix::process::CommandExt,
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};
use tauri::State;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::mpsc::UnboundedReceiver,
};

#[derive(Serialize, Deserialize, Default)]
pub struct Guide {
    pub notes: String,
    pub recipe: String,
}

fn guide_key(s: &Desktop, task: &Task) -> Result<String> {
    let identity = policy::current(&s.db.lock().unwrap(), &task.repo)?.identity;
    Ok(format!("guide:{identity}:{}", task.repo))
}

#[tauri::command]
pub async fn project_guide(
    state: State<'_, Shared>,
    id: String,
    guide: Option<Guide>,
) -> Result<Value> {
    let s = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || load_guide(&s, &id, guide))
        .await
        .map_err(err)?
}

fn load_guide(s: &Desktop, id: &str, update: Option<Guide>) -> Result<Value> {
    let task = s.task(id)?;
    let key = guide_key(s, &task)?;
    let guide = {
        let db = s.db.lock().unwrap();
        let saved: Guide = db
            .setting(&key)
            .map_err(err)?
            .map(|s| serde_json::from_str(&s))
            .transpose()
            .map_err(err)?
            .unwrap_or_default();
        if let Some(g) = update {
            if g.notes.len() > 6000
                || g.recipe.len() > 4096
                || [&g.notes, &g.recipe]
                    .iter()
                    .any(|v| v.contains('\0') || redact(v) != **v)
            {
                return Err("Keep project notes under 6 KB and checks under 4 KB. Remove possible credentials.".into());
            }
            let tx = db.0.unchecked_transaction().map_err(err)?;
            if saved.recipe != g.recipe {
                let pending: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM settings JOIN tasks ON key='check:'||tasks.id
                    WHERE repo=? AND json_extract(value,'$.status')='Pending')",
                        [&task.repo],
                        |r| r.get(0),
                    )
                    .map_err(err)?;
                if pending {
                    return Err(
                        "Wait for local checks or stop them before changing the command.".into(),
                    );
                }
                // Even if a new recipe would pass, the old receipt only covers the old command.
                tx.execute(
                    "UPDATE settings SET value=json_set(value,'$.status','Stale')
                    WHERE key IN (SELECT 'check:'||id FROM tasks WHERE repo=?)
                      AND json_extract(value,'$.status') IN ('Passed','Failed')",
                    [&task.repo],
                )
                .map_err(err)?;
            }
            db.save(&key, &serde_json::to_string(&g).map_err(err)?)
                .map_err(err)?;
            tx.commit().map_err(err)?;
            g
        } else {
            saved
        }
    };
    // Inspect only tracked manifest names. Never infer commands from their contents.
    let packages = if task.local || task.cleaned {
        vec![]
    } else {
        s.path(&task)
            .and_then(|path| manifests(&path))
            .unwrap_or_default()
    };
    Ok(json!({"guide":guide,"packages":packages}))
}

fn manifests(path: &Path) -> Result<Vec<String>> {
    const FILES: [&str; 9] = [
        "package.json",
        "Cargo.toml",
        "pyproject.toml",
        "go.mod",
        "Package.swift",
        "pom.xml",
        "build.gradle",
        "deno.json",
        "Gemfile",
    ];
    let patterns = FILES.map(|name| format!(":(glob)**/{name}"));
    let mut args = vec!["ls-files", "-z", "--"];
    args.extend(patterns.iter().map(String::as_str));
    let names = git(path, &args)?;
    Ok(names
        .split_terminator('\0')
        .filter(|n| n.len() <= 200 && !n.chars().any(char::is_control) && redact(n) == *n)
        .take(150)
        .map(str::to_owned)
        .collect())
}

#[tauri::command]
pub fn task_evidence(state: State<Shared>, id: String) -> Result<Value> {
    let db = state.db.lock().unwrap();
    let read = |name: &str| -> Result<Option<Value>> {
        db.setting(&format!("{name}:{id}"))
            .map_err(err)?
            .map(|s| serde_json::from_str(&s))
            .transpose()
            .map_err(err)
    };
    let goal: Option<String> =
        db.0.query_row(
            "SELECT body FROM messages WHERE task=? AND role='user' ORDER BY id DESC LIMIT 1",
            [&id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?;
    Ok(json!({"last":read("check")?,"timing":read("timing")?,"goal":goal}))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Check {
        key: String,
        script: String,
        approved: bool,
    },
    Repair {
        key: String,
        ticket: String,
    },
}

impl Operation {
    pub fn validate(&self, task: &Task) -> Result<()> {
        if task.local {
            return Err("Patch checks require an isolated Git task.".into());
        }
        let (Self::Check { key, .. } | Self::Repair { key, .. }) = self;
        if key.len() != 64 || !key.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err("Invalid patch key.".into());
        }
        match self {
            Self::Check {
                script, approved, ..
            } if !approved
                || script.trim().is_empty()
                || script.len() > 4096
                || script.contains('\0')
                || redact(script) != *script =>
            {
                Err("Confirm a check command of up to 4 KB without credentials.".into())
            }
            Self::Repair { .. } if task.mode == "read-only" => {
                Err("Repair requires an editable task.".into())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Check {
    key: String,
    ticket: String,
    script: String,
    status: String,
    detail: String,
    elapsed_ms: u64,
    repair: Option<String>,
}

fn persist(db: &Db, id: &str, check: &Check) -> Result<()> {
    db.save(
        &format!("check:{id}"),
        &serde_json::to_string(check).map_err(err)?,
    )
    .map_err(err)
}

// The same transaction that admits the run consumes its single repair allowance.
// Never pass diagnostic text to a provider unless the user confirms an editable prompt.
pub fn reserve(db: &Db, id: &str, op: &Operation, action: &str) -> Result<()> {
    match op {
        Operation::Check { key, script, .. } => persist(
            db,
            id,
            &Check {
                key: key.clone(),
                ticket: action.into(),
                script: script.clone(),
                status: "Pending".into(),
                detail: String::new(),
                elapsed_ms: 0,
                repair: None,
            },
        ),
        Operation::Repair { key, ticket } => {
            let data = db
                .setting(&format!("check:{id}"))
                .map_err(err)?
                .ok_or("Run checks first.")?;
            let mut check: Check = serde_json::from_str(&data).map_err(err)?;
            if check.key != *key
                || check.ticket != *ticket
                || check.status != "Failed"
                || check.repair.is_some()
            {
                return Err("This failure was already used or superseded. Refresh checks.".into());
            }
            check.repair = Some(action.into());
            persist(db, id, &check)
        }
    }
}

fn checkout(repo: &Path, tree: &str, dir: &Path) -> Result<()> {
    let idx = dir.join("index");
    let root = dir.join("project");
    std::fs::create_dir(&root).map_err(err)?;
    git_index(repo, &["read-tree", tree], Some(&idx))?;
    let prefix = format!("--prefix={}/", root.to_str().ok_or("Invalid check path.")?);
    git_index(repo, &["checkout-index", "--all", &prefix], Some(&idx))?;
    Ok(())
}

fn diagnostic(raw: &[u8]) -> String {
    let clean = redact(&String::from_utf8_lossy(raw));
    let tail: String = clean
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .rev()
        .take(2000)
        .collect();
    tail.chars().rev().collect()
}

// Only retain a bounded tail. Dropping the future on timeout also closes the reader.
async fn tail(mut out: tokio::process::ChildStdout) -> Result<Vec<u8>> {
    let mut buf = [0; 8192];
    let mut last = Vec::new();
    loop {
        let n = out.read(&mut buf).await.map_err(err)?;
        if n == 0 {
            return Ok(last);
        }
        last.extend_from_slice(&buf[..n]);
        if last.len() > 32768 {
            last.drain(..last.len() - 16384);
        }
    }
}

fn classify(success: bool, text: &str) -> &'static str {
    let lower = text.to_lowercase();
    let empty = [
        "no tests found",
        "no tests ran",
        "no tests collected",
        "0 tests collected",
        "no test files found",
        "0 passing",
        "ran 0 tests",
    ];
    if lower
        .lines()
        .any(|l| empty.iter().any(|p| l.trim_start().starts_with(p)))
    {
        return "Inconclusive";
    }
    if !success {
        return "Failed";
    }
    // Cargo often emits an empty doctest suite alongside passing unit tests.
    let mut total = None;
    for line in lower.lines().map(str::trim) {
        if let Some(n) = line
            .strip_prefix("running ")
            .and_then(|l| l.strip_suffix(" tests").or_else(|| l.strip_suffix(" test")))
            .or_else(|| line.strip_prefix("# tests "))
            .and_then(|n| n.parse::<u64>().ok())
        {
            total = Some(total.unwrap_or(0u64).saturating_add(n));
        }
    }
    if total == Some(0) || lower.lines().any(|l| l.trim() == "# pass 0") {
        "Inconclusive"
    } else {
        "Passed"
    }
}

async fn execute(
    session: &Session<'_>,
    dir: &Path,
    script: &str,
    rx: &mut UnboundedReceiver<Input>,
) -> Result<(&'static str, String)> {
    // No inherited account tokens, alternate shell configs or project-local PATH entries.
    let mut cmd = Command::new("/bin/bash");
    cmd.args(["--noprofile", "--norc", "-e", "-o", "pipefail", "-s"])
        .current_dir(dir.join("project"))
        .env_clear()
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .env("CI", "true")
        .env(
            "PATH",
            "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    cmd.as_std_mut().process_group(0);
    let mut child = cmd.spawn().map_err(err)?;
    let pid = child.id().ok_or("Missing process ID.")?;
    let result = async {
        recovery::register(&session.db.lock().unwrap(), session.id, pid)?;
        let mut input = child.stdin.take().ok_or("Missing check input.")?;
        let output = child.stdout.take().ok_or("Missing check output.")?;
        let work = async {
            input
                .write_all(format!("exec 2>&1\n{script}\n").as_bytes())
                .await
                .map_err(err)?;
            drop(input);
            let raw = tail(output).await?;
            let exit = child.wait().await.map_err(err)?;
            let diag = diagnostic(&raw);
            let status = classify(exit.success(), &diag);
            Ok((status, format!("{exit}\n{diag}")))
        };
        tokio::select! {
            biased;
            _ = rx.recv() => Ok(("Cancelled", String::new())),
            res = tokio::time::timeout(Duration::from_secs(300), work) =>
                res.unwrap_or_else(|_| Ok(("Timed out", "Five-minute limit reached.".into()))),
        }
    }
    .await;
    if child.id().is_some() {
        // Only signal the private group while we own the unreaped leader.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
        child.wait().await.map_err(err)?;
    }
    recovery::wait_for_helpers(pid).await;
    if !recovery::group_gone(pid) {
        return Err("A check process is still running.".into());
    }
    result
}

pub async fn run(
    session: &Session<'_>,
    task: &Task,
    path: &Path,
    op: &Operation,
    action: &str,
    rx: &mut UnboundedReceiver<Input>,
) -> Result<&'static str> {
    let Operation::Check { key, script, .. } = op else {
        return Err("Missing check.".into());
    };
    let start = Instant::now();
    let outcome = async {
        let preview = integration::checked(session.db, task, path, key)?;
        let tmp = tempfile::tempdir().map_err(err)?;
        checkout(Path::new(&task.repo), &preview.result, tmp.path())?;
        if rx.try_recv().is_ok() {
            return Ok(("Cancelled", String::new()));
        }
        session.state("Running")?;
        let result = execute(session, tmp.path(), script, rx).await?;
        if integration::checked(session.db, task, path, key).is_err() {
            return Ok((
                "Stale",
                "The task or target changed during verification.".into(),
            ));
        }
        Ok::<_, String>(result)
    }
    .await;
    let (status, detail) = outcome.unwrap_or_else(|e| ("Blocked", redact(&e)));
    let check = Check {
        key: key.clone(),
        ticket: action.into(),
        script: script.clone(),
        status: status.into(),
        detail,
        elapsed_ms: start.elapsed().as_millis() as u64,
        repair: None,
    };
    persist(&session.db.lock().unwrap(), session.id, &check)?;
    session.message(
        "receipt",
        &format!(
            "Local checks · {status} · {} ms · patch {}",
            check.elapsed_ms,
            &key[..key.len().min(10)]
        ),
    )?;
    Ok(match status {
        "Passed" => "Finished",
        "Cancelled" => "Stopped",
        _ => "Failed",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{prepare_task, register, submit_run, NewTask, RunOptions};
    use std::{fs, sync::Arc};
    use uuid::Uuid;

    fn fixture() -> (tempfile::TempDir, Shared, String) {
        let dir = tempfile::tempdir().unwrap();
        let s = Arc::new(Desktop::open(dir.path().join("data")).unwrap());
        let repo = crate::projects::test_repository(dir.path());
        register(&s, &repo).unwrap();
        let id = prepare_task(
            &s,
            NewTask {
                repo,
                id: Uuid::new_v4().to_string(),
                title: "Run checks".into(),
                budget: 1,
                provider: "claude".into(),
                mode: None,
            },
        )
        .unwrap();
        fs::write(s.trees.join(&id).join("input"), "expected").unwrap();
        (dir, s, id)
    }

    fn start(s: &Shared, id: &str, key: &str, script: &str, approved: bool) -> Result<()> {
        submit_run(
            s,
            |_| {},
            id.into(),
            Uuid::new_v4().to_string(),
            "Local checks".into(),
            None,
            Some(RunOptions {
                operation: Some(Operation::Check {
                    key: key.into(),
                    script: script.into(),
                    approved,
                }),
                ..Default::default()
            }),
        )
        .map(|_| ())
    }

    async fn settled(s: &Shared, id: &str) -> Check {
        tokio::time::timeout(Duration::from_secs(15), async {
            while s.live.lock().unwrap().contains_key(id) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let data =
            s.db.lock()
                .unwrap()
                .setting(&format!("check:{id}"))
                .unwrap()
                .unwrap();
        serde_json::from_str(&data).unwrap()
    }

    #[tokio::test]
    async fn local_receipts_are_isolated_bound_to_tree_and_cancellable() {
        let (_dir, s, id) = fixture();
        let tree = s.trees.join(&id);
        let key = integration::preview(&s.db, &s.task(&id).unwrap(), &tree)
            .unwrap()
            .key;
        s.db.lock()
            .unwrap()
            .0
            .execute(
                "UPDATE tasks SET tokens=1,draft='draft',review_key=?",
                [&key],
            )
            .unwrap();
        assert!(start(&s, &id, &key, "echo unsafe", false).is_err());
        assert!(start(&s, &id, &key, "echo token=secret123", true).is_err());
        start(
            &s,
            &id,
            &key,
            "test \"$(cat input)\" = expected; echo local > input; echo done",
            true,
        )
        .unwrap();
        let result = settled(&s, &id).await;
        assert_eq!(result.status, "Passed", "{}", result.detail);
        let manifest = tree.join("apps/web/package.json");
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(&manifest, "do not read this").unwrap();
        git(&tree, &["add", "apps/web/package.json"]).unwrap();
        let data = load_guide(
            &s,
            &id,
            Some(Guide {
                notes: "[apps/web] a rule".into(),
                recipe: "npm test".into(),
            }),
        )
        .unwrap();
        assert_eq!(data["packages"], json!(["apps/web/package.json"]));
        assert_eq!(
            load_guide(&s, &id, None).unwrap()["guide"]["recipe"],
            "npm test"
        );
        assert_eq!(settled(&s, &id).await.status, "Stale");
        git(&tree, &["rm", "-f", "apps/web/package.json"]).unwrap();
        assert_eq!(fs::read_to_string(tree.join("input")).unwrap(), "expected");
        assert_eq!(s.task(&id).unwrap().draft, "draft");
        assert!(
            integration::checked(&s.db, &s.task(&id).unwrap(), &tree, &key)
                .unwrap()
                .reviewed
        );
        start(
            &s,
            &id,
            &key,
            "echo 'tok''en=hidden-value' >&2; false | cat",
            true,
        )
        .unwrap();
        let result = settled(&s, &id).await;
        assert_eq!(result.status, "Failed");
        assert!(!result.detail.contains("hidden-value"));
        let op = Operation::Repair {
            key: key.clone(),
            ticket: result.ticket,
        };
        {
            let db = s.db.lock().unwrap();
            reserve(&db, &id, &op, "once").unwrap();
            assert!(reserve(&db, &id, &op, "twice").is_err());
        }
        start(&s, &id, &key, "echo 'No tests found'", true).unwrap();
        assert_eq!(settled(&s, &id).await.status, "Inconclusive");
        start(&s, &id, &key, "sleep 20", true).unwrap();
        tokio::time::timeout(Duration::from_secs(6), async {
            while s.task(&id).unwrap().status != "Running" {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        s.live.lock().unwrap()[&id].tx.send(Input::Stop).unwrap();
        assert_eq!(settled(&s, &id).await.status, "Cancelled");
        fs::write(tree.join("input"), "other").unwrap();
        start(&s, &id, &key, "exit 1", true).unwrap();
        assert_eq!(settled(&s, &id).await.status, "Blocked");
    }
    #[tokio::test]
    async fn queued_stop_and_mid_check_edits_never_authorize_repair() {
        let (_dir, s, id) = fixture();
        let tree = s.trees.join(&id);
        let task = s.task(&id).unwrap();
        let key = integration::preview(&s.db, &task, &tree).unwrap().key;
        {
            let db = s.db.lock().unwrap();
            db.save("concurrency", "1").unwrap();
            db.prepare("busy", &task.repo, "sha", "busy", 0).unwrap();
            db.status("busy", "Running").unwrap();
            db.0.execute("UPDATE tasks SET provider='codex' WHERE id=?", [&id])
                .unwrap();
        }
        start(&s, &id, &key, "exit 0", true).unwrap();
        assert_eq!(s.task(&id).unwrap().status, "Queued");
        s.live.lock().unwrap()[&id].tx.send(Input::Stop).unwrap();
        let stop = settled(&s, &id).await;
        assert_eq!(stop.status, "Cancelled");
        s.db.lock().unwrap().status("busy", "Finished").unwrap();
        start(&s, &id, &key, "sleep 1", true).unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            while s.task(&id).unwrap().status != "Running" {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        fs::write(tree.join("input"), "changed while the command ran").unwrap();
        let changed = settled(&s, &id).await;
        assert_eq!(changed.status, "Stale");
        let db = s.db.lock().unwrap();
        let timing: Value =
            serde_json::from_str(&db.setting(&format!("timing:{id}")).unwrap().unwrap()).unwrap();
        assert_eq!(timing[1]["id"], stop.ticket);
        assert_eq!(timing[1]["status"], "Stopped");
        assert_eq!(timing[0]["id"], changed.ticket);
        assert!(reserve(
            &db,
            &id,
            &Operation::Repair {
                key,
                ticket: changed.ticket
            },
            "repair"
        )
        .is_err());
    }

    #[test]
    fn zero_tests_are_inconclusive() {
        for output in [
            "running 0 tests",
            "# tests 0",
            "Ran 0 tests in 0.2s",
            "no tests ran",
        ] {
            assert_eq!(classify(true, output), "Inconclusive")
        }
        assert_eq!(classify(true, "running 2 tests\nrunning 0 tests"), "Passed");
        assert_eq!(classify(false, "failed"), "Failed");
    }
    #[test]
    fn list_matches_lookup_in_order() {
        let (_dir, s, id) = fixture();
        let db = s.db.lock().unwrap();
        let repo = db.task(&id).unwrap().repo;
        db.prepare("second", &repo, "sha", "next", 32).unwrap();
        db.0.execute("UPDATE tasks SET local=1 WHERE id='second'", [])
            .unwrap();
        db.msg(&id, "assistant", "reply").unwrap();
        let tasks = db.for_list().unwrap();
        assert_eq!(tasks[0].id, "second");
        for t in tasks {
            assert_eq!(format!("{t:?}"), format!("{:?}", db.task(&t.id).unwrap()))
        }
    }
}
