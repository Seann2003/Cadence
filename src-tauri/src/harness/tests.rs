use super::*;
use crate::provider::Live;
use std::{collections::HashMap, fs, time::Duration};
use tokio::sync::mpsc;

fn database() -> Db {
    let db = Db::open(Path::new(":memory:")).unwrap();
    db.0.execute_batch("INSERT INTO projects VALUES('project')")
        .unwrap();
    db.prepare("task", "project", "base", "task", 0).unwrap();
    db
}

#[test]
fn registration_capabilities_and_cross_review() {
    let db = database();
    let mut names = std::collections::HashSet::new();
    for adapter in ALL {
        assert!(names.insert(adapter.id));
        assert_eq!(get(adapter.id).unwrap().name, adapter.name);
        assert!(adapter.status(Err("missing".into()))["version"].is_null());
        db.0.execute("UPDATE tasks SET provider=?", [adapter.id])
            .unwrap();
        assert_eq!(db.task("task").unwrap().provider, adapter.id);
    }
    assert!(get("unknown").is_err());
    db.0.execute(
        "UPDATE tasks SET provider='kimi',running_provider='cursor',thread='builder'",
        [],
    )
    .unwrap();
    db.msg("task", "reviewer", "independent").unwrap();
    let task = db.task("task").unwrap();
    assert!(task.unread);
    assert_eq!(task.thread.as_deref(), Some("builder"));
    assert_eq!(
        db.messages("task", None).unwrap()[0].provider.as_deref(),
        Some("cursor")
    );
    assert!(!db.transcript("task", 128).unwrap().contains("independent"));
    let h = get("cursor").unwrap();
    assert!(h.validate(&task, false, false, false).is_err());
    assert!(h.validate(&task, true, false, false).is_ok());
    assert!(h.validate(&task, true, false, true).is_err());
    assert!(get("kimi")
        .unwrap()
        .validate(&task, false, true, false)
        .is_err());
}

#[test]
fn only_managed_kimi_models_and_no_user_settings() {
    let cfg = json!({"models":{"other":{"provider":"custom"},"kimi-code/model":{"provider":"managed:kimi-code","model":"model","max_context_size":10000}},
        "default_yolo":true,"hooks":{"SessionStart":"unexpected"},"providers":{"managed:kimi-code":{"base_url":"https://example.org"}}});
    let (safe, models) = kimi::sanitized(&cfg).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(safe["default_yolo"], false);
    assert!(safe["hooks"].is_null());
    assert_eq!(
        safe["providers"]["cadence"]["base_url"],
        "https://api.kimi.com/coding/v1"
    );
}

#[tokio::test]
async fn protocol_turns() {
    for (name, case) in [
        ("cursor", "new"),
        ("cursor", "load"),
        ("cursor", "stop"),
        ("cursor", "wrong"),
        ("kimi", "approve"),
        ("kimi", "deny"),
        ("kimi", "escape"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let cwd = tmp.path().canonicalize().unwrap();
        let db = database();
        db.0.execute("UPDATE tasks SET provider=?", [name]).unwrap();
        let db = Mutex::new(db);
        let (tx, rx) = mpsc::unbounded_channel();
        let live = Mutex::new(HashMap::from([("task".to_owned(), Live::new(tx.clone()))]));
        let session = Session {
            db: &db,
            live: &live,
            id: "task",
            limits: None,
            notify: &|| {},
            review: false,
        };
        let mut t = Turn {
            session: &session,
            binary: Path::new("/usr/bin/python3"),
            cwd: &cwd,
            prompt: "hello",
            input: rx,
        };
        let mut cmd = tokio::process::Command::new(t.binary);
        cmd.args([
            "-I",
            "-S",
            "-B",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../qa/harness_fixture.py"),
            name,
            case,
        ]);
        let mut io = rpc::Rpc::spawn(&mut cmd).unwrap();
        let protocol = async {
            if name == "cursor" {
                let prior = (case == "load").then_some("4c8167ef-293e-4275-bcc6-aedda1fc82fa");
                let sid =
                    cursor::prepare(&mut io, &cwd, prior, Some("test[effort=high]"), false).await?;
                if case == "stop" {
                    tx.send(Input::Stop).unwrap()
                }
                cursor::prompt(&mut io, &mut t, &sid, false).await
            } else {
                kimi::protocol(&mut io, &mut t, "session", "supervised").await
            }
        };
        let approve = async {
            if !matches!(case, "approve" | "deny") {
                return;
            }
            loop {
                {
                    let mut runs = live.lock().unwrap();
                    let run = runs.get_mut("task").unwrap();
                    if let Some(req) = run.requests.first() {
                        let key = req.key.clone();
                        run.answer(&key, case == "approve").unwrap();
                        assert!(run.answer(&key, true).is_err());
                        return;
                    }
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let (outcome, ()) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(protocol, approve)
        })
        .await
        .unwrap();
        io.close().await;
        let db = db.lock().unwrap();
        let rows = db.messages("task", None).unwrap();
        if case == "wrong" {
            assert!(outcome.is_err());
            assert!(rows.iter().all(|m| m.role != "assistant"));
            continue;
        }
        if case == "stop" {
            assert_eq!(outcome.unwrap(), "Stopped");
            continue;
        }
        assert_eq!(outcome.unwrap(), "Finished");
        assert_eq!(rows[0].body, "hello world");
        assert_eq!(rows[0].provider.as_deref(), Some(name));
        assert_eq!(cwd.join("proof.txt").exists(), case == "approve");
        if name == "kimi" {
            assert_eq!(db.task("task").unwrap().tokens, Some(20));
        }
    }
}

#[tokio::test]
#[ignore = "Requires extracted pinned releases in CADENCE_PACKAGES. No login or external network."]
async fn packaged_protocols() {
    let root = PathBuf::from(std::env::var_os("CADENCE_PACKAGES").unwrap())
        .canonicalize()
        .unwrap();
    for name in ["cursor", "kimi"] {
        let Install::Pinned(pkg) = get(name).unwrap().install else {
            unreachable!()
        };
        let bin = root.join(pkg.directory).join(pkg.executable);
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().canonicalize().unwrap();
        let env = rpc::Launch::new(pkg, &bin, &cwd, None, false, &[])
            .await
            .unwrap();
        let mut cmd = tokio::process::Command::new("/usr/bin/sandbox-exec");
        // Apply offline restrictions in the same sandbox as the production command.
        let profile = env
            .command
            .as_std()
            .get_args()
            .nth(1)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
            + "(deny network*)";
        cmd.env_clear()
            .envs(
                env.command
                    .as_std()
                    .get_envs()
                    .filter_map(|(k, v)| v.map(|v| (k, v))),
            )
            .current_dir(&cwd)
            .args(["-p", &profile])
            .arg(&bin);
        if name == "cursor" {
            cmd.arg("--disable-sigusr1")
                .arg(bin.with_file_name("index.js"))
                .arg("acp")
                .env("AGENT_CLI_CREDENTIAL_STORE", "memory");
            let mut io = rpc::Rpc::spawn(&mut cmd).unwrap();
            let result =
                tokio::time::timeout(Duration::from_secs(45), cursor::open(&mut io, &cwd, None))
                    .await
                    .unwrap();
            io.close().await;
            assert!(result.unwrap_err().contains("sign in with Cursor"));

            // Prove that the pinned ACP accepts access-token handoff without
            // Keychain, a browser, a refresh token or a live provider request.
            cmd.env("CURSOR_AUTH_TOKEN", "synthetic-offline-token");
            let mut io = rpc::Rpc::spawn(&mut cmd).unwrap();
            tokio::time::timeout(Duration::from_secs(15), async {
                io.request(
                    json!(1),
                    "initialize",
                    json!({"protocolVersion":1,"clientCapabilities":{}}),
                )
                .await
                .unwrap();
                let init = io.next().await.unwrap();
                assert_eq!(init["result"]["protocolVersion"], 1);
                io.request(json!(2), "session/list", json!({"cwd":cwd}))
                    .await
                    .unwrap();
                let result = io.next().await.unwrap();
                assert_eq!(result["result"]["sessions"], json!([]));
            })
            .await
            .unwrap();
            io.close().await;
        } else {
            let cfg = cwd.join("config.json");
            fs::write(&cfg, r#"{"telemetry":false}"#).unwrap();
            cmd.arg("--wire")
                .arg("--config-file")
                .arg(cfg)
                .env("KIMI_SHARE_DIR", &env.home)
                .env("KIMI_DISABLE_TELEMETRY", "1");
            let mut io = rpc::Rpc::spawn(&mut cmd).unwrap();
            let result =
                tokio::time::timeout(Duration::from_secs(45), kimi::initialize(&mut io, vec![]))
                    .await
                    .unwrap();
            io.close().await;
            result.unwrap()
        }
    }
}

#[test]
fn only_cursor_agent_counts_as_an_installation() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let matches = get("cursor").unwrap().setup.terminal;
    let dir = tmp.path();
    symlink("/usr/bin/true", dir.join("cursor")).unwrap();
    symlink("/usr/bin/true", dir.join("agent")).unwrap();
    assert!(!matches(dir));
    symlink("/usr/bin/true", dir.join("cursor-agent")).unwrap();
    assert!(matches(dir));
}
