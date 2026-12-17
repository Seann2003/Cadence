//! Claude Code stream-JSON. The builder owns the only resumable session.
//! Review receives a fresh UUID, no tools and no persisted conversation.
use crate::{
    err,
    provider::{frame, write, Approval, Input, Session},
    store::redact,
    Result,
};
use rusqlite::params;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::BufReader,
    process::{ChildStdin, ChildStdout, Command},
    sync::mpsc::UnboundedReceiver,
    time::timeout,
};
use uuid::Uuid;

// macOS arm64. Re-run qa/claude_privacy.py before accepting another build.
pub const VERSION: &str = "2.1.346";
const SHA: &str = "65f4f3b6c732e4207d2aec33a56242f7d56174de531c76ac7ac5af402dc62136";

fn verified(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).is_ok() && format!("{:x}", hasher.finalize()) == SHA
}

pub fn discover() -> Result<PathBuf> {
    let mut paths = vec![];
    if let Some(home) = env::var_os("HOME") {
        paths.push(PathBuf::from(home).join(".local/bin/claude"));
    }
    if let Some(path) = env::var_os("PATH") {
        paths.extend(
            env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("claude")),
        );
    }
    paths.extend([
        "/opt/homebrew/bin/claude".into(),
        "/usr/local/bin/claude".into(),
    ]);
    let mut tried = HashSet::new();
    for path in paths.into_iter().filter_map(|p| p.canonicalize().ok()) {
        if tried.insert(path.clone()) && verified(&path) {
            return Ok(path);
        }
    }
    Err(if tried.is_empty() {
        "Claude Code was not found. Install the native Claude Code CLI to use Claude."
    } else {
        "This Claude Code executable has not passed Cadence’s privacy check."
    }
    .into())
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Supervised,
    ReadOnly,
    Review,
}

impl Mode {
    fn permission(self) -> &'static str {
        if self == Self::Supervised {
            "default"
        } else {
            "dontAsk"
        }
    }

    fn tools(self) -> &'static [&'static str] {
        match self {
            Self::Supervised => &["Edit", "Glob", "Grep", "Read", "Write"],
            Self::ReadOnly => &["Glob", "Grep", "Read"],
            Self::Review => &[],
        }
    }

    fn command(self, binary: &Path, path: &Path, id: &str, resume: bool) -> Command {
        // Do not inherit custom endpoints, API keys, exporters or policy overrides.
        // --restricted also ignores user/project/local settings. Managed policy still applies.
        let mut cmd = Command::new(binary);
        cmd.env_clear();
        for key in ["HOME", "USER", "TMPDIR", "LANG", "SHELL"] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("DISABLE_TELEMETRY", "1")
            .env("DISABLE_ERROR_REPORTING", "1")
            .env("DISABLE_AUTOUPDATER", "1")
            .env("CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL", "1")
            .env("CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY", "1")
            .env("CLAUDE_CODE_ENABLE_TELEMETRY", "0")
            .env("CLAUDE_CODE_ENHANCED_TELEMETRY_BETA", "0")
            .env("OTEL_SDK_DISABLED", "true")
            .env("OTEL_LOGS_EXPORTER", "none")
            .env("OTEL_METRICS_EXPORTER", "none")
            .env("OTEL_TRACES_EXPORTER", "none")
            .args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--disable-slash-commands",
                "--safe-mode",
                "--restricted",
                "--no-chrome",
                "--strict-mcp-config",
                "--settings",
                r#"{"permissions":{"ask":["Edit","Write"]},"disableAllHooks":true}"#,
                "--tools",
                &self.tools().join(","),
            ]);
        if self == Self::Supervised {
            cmd.args([
                "--permission-mode",
                "manual",
                "--permission-prompt-tool",
                "stdio",
            ]);
        } else {
            cmd.args([
                "--permission-mode",
                "dontAsk",
                "--permission-prompts",
                "none",
            ]);
        }
        if self == Self::Review {
            cmd.arg("--no-session-persistence");
        }
        cmd.args([if resume { "--resume" } else { "--session-id" }, id])
            .current_dir(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .kill_on_drop(true);
        cmd
    }

    async fn initialize(
        self,
        pid: u32,
        pipe: &mut ChildStdin,
        reader: &mut BufReader<ChildStdout>,
    ) -> Result<String> {
        write(pipe,json!({"type":"control_request","request_id":"hello","request":{"subtype":"initialize"}})).await?;
        let mut bytes = vec![];
        loop {
            bytes.clear();
            let v = frame(reader, &mut bytes).await?;
            if v["type"] == "system" && v["subtype"] == "ui_invalidate" {
                continue;
            }
            let res = &v["response"];
            let data = &res["response"];
            if v["type"] != "control_response"
                || res["request_id"] != "hello"
                || res["subtype"] != "success"
                || data["pid"] != pid
                || data["claude_code_version"] != VERSION
                || data["analytics_disabled"] != true
                || data["remote_control_auto_enable"] != false
                || data["commands"] != json!([])
                || data["account"]["apiProvider"] != "firstParty"
                || data["current_permission_mode"] != self.permission()
            {
                return Err(
                    "Claude Code could not confirm privacy and permissions. No prompt sent.".into(),
                );
            }
            return Ok(owner(&data["account"]));
        }
    }

    fn check_init(self, v: &Value, path: &Path) -> Result<()> {
        if v["cwd"].as_str() != path.to_str()
            || v["claude_code_version"] != VERSION
            || v["tools"] != json!(self.tools())
            || v["mcp_servers"] != json!([])
            || v["additional_directories"] != json!([])
            || v["slash_commands"] != json!([])
            || v["analytics_disabled"] != true
            || v["permissionMode"] != self.permission()
        {
            return Err(
                "Claude Code did not enforce the requested workspace or tool restrictions.".into(),
            );
        }
        Ok(())
    }
}

fn owner(account: &Value) -> String {
    let Some(email) = account["email"].as_str().filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let identity = json!([email, account["organization"], account["subscriptionType"]]);
    format!("claude:{:x}", Sha256::digest(identity.to_string()))
}

fn quota(info: &Value) -> Option<Value> {
    let used = info["utilization"]
        .as_f64()
        .filter(|p| (0.0..=1.0).contains(p))?;
    let reset = info["resetsAt"].as_i64()?;
    let (name, kind, minutes) = match info["rateLimitType"].as_str()? {
        "five_hour" => ("Claude", "primary", 300),
        "seven_day" => ("Claude", "secondary", 10080),
        "seven_day_opus" => ("Claude Opus", "secondary", 10080),
        "seven_day_sonnet" => ("Claude Sonnet", "secondary", 10080),
        _ => return None,
    };
    Some(
        json!({"limitId":name,kind:{"windowDurationMins":minutes,"usedPercent":(used*100.0).floor() as i64,"resetsAt":reset}}),
    )
}

// The SDK reports turn usage in "usage". "modelUsage" may include resumed turns.
fn tokens(usage: &Value) -> Option<i64> {
    let mut total = 0i64;
    for key in [
        "input_tokens",
        "output_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ] {
        if key.starts_with("cache_") && usage.get(key).is_none() {
            continue;
        }
        total = total.checked_add(usage[key].as_i64().filter(|n| *n >= 0)?)?;
    }
    Some(total)
}

fn safe_target(root: &Path, value: &Value) -> bool {
    let Some(file) = value["file_path"].as_str() else {
        return false;
    };
    let Ok(relative) = Path::new(file).strip_prefix(root) else {
        return false;
    };
    if relative.as_os_str().is_empty() || file.chars().any(char::is_control) {
        return false;
    }
    let mut path = root.to_owned();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return false;
        };
        let name = part.to_string_lossy().to_lowercase();
        if matches!(
            name.as_str(),
            ".git"
                | ".claude"
                | ".codex"
                | ".ssh"
                | ".npmrc"
                | ".netrc"
                | ".aws"
                | "id_rsa"
                | "id_ed25519"
        ) || name.starts_with(".env")
            || name.ends_with(".pem")
            || name.ends_with(".key")
        {
            return false;
        }
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() || (meta.is_file() && meta.nlink() == 1) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return false,
        }
    }
    true
}

fn approval(root: &Path, req: &Value) -> Option<Approval> {
    let name = req["tool_name"].as_str()?;
    let input = &req["input"];
    if req["subtype"] != "can_use_tool"
        || !match name {
            "Write" => input["content"].is_string(),
            "Edit" => input["old_string"].is_string() && input["new_string"].is_string(),
            _ => false,
        }
        || !safe_target(root, input)
    {
        return None;
    }
    let command = format!("{} {}", name, serde_json::to_string_pretty(input).ok()?);
    if command.len() > 32768
        || redact(&command) != command
        || command
            .chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    Some(Approval {
        key: Uuid::new_v4().to_string(),
        command,
        reason: "Claude requests a one-time file change.".into(),
        cwd: root.to_str()?.into(),
    })
}

async fn respond(pipe: &mut ChildStdin, id: &str, input: Option<&Value>) -> Result<()> {
    let decision = match input {
        Some(input) => json!({"behavior":"allow","updatedInput":input}),
        None => json!({"behavior":"deny","message":"Denied by Cadence."}),
    };
    write(pipe,json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":decision}})).await
}

pub async fn run(
    session: &Session<'_>,
    binary: &Path,
    path: &Path,
    goal: &str,
    rx: UnboundedReceiver<Input>,
) -> Result<&'static str> {
    if !verified(binary) {
        return Err("Claude Code changed. A fresh privacy check is required.".into());
    }
    run_verified(session, binary, path, goal, rx).await
}

async fn run_verified(
    session: &Session<'_>,
    binary: &Path,
    path: &Path,
    goal: &str,
    rx: UnboundedReceiver<Input>,
) -> Result<&'static str> {
    let task = session.db(|d| d.task(session.id))?;
    let mode = match (session.review, task.mode.as_str()) {
        (true, _) => Mode::Review,
        (false, "supervised") => Mode::Supervised,
        (false, "read-only") => Mode::ReadOnly,
        _ => return Err("Unsupported Claude permission mode.".into()),
    };
    let previous = if session.review { None } else { task.thread };
    let resume = previous.is_some();
    let id = previous.unwrap_or_else(|| Uuid::new_v4().to_string());
    Uuid::parse_str(&id).map_err(|_| "Invalid Claude session ID.")?;
    let path = path.canonicalize().map_err(err)?;
    let mut child = mode
        .command(binary, &path, &id, resume)
        .spawn()
        .map_err(err)?;
    let pid = child.id().ok_or("Missing Claude process identity.")?;
    let registered = crate::recovery::register(&session.db.lock().unwrap(), session.id, pid);
    let result = match registered {
        Ok(()) => {
            let pipe = child.stdin.take().unwrap();
            let reader = BufReader::new(child.stdout.take().unwrap());
            Turn {
                mode,
                session,
                id: &id,
                path: &path,
                pid,
            }
            .protocol(pipe, reader, goal, rx)
            .await
        }
        Err(e) => Err(e),
    };
    // Signal only the private group while we own the unreaped leader.
    if !matches!(result, Ok("Finished")) {
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
    }
    if timeout(Duration::from_secs(3), child.wait()).await.is_err() {
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
        child.wait().await.map_err(err)?;
    }
    result
}

struct Turn<'a> {
    mode: Mode,
    session: &'a Session<'a>,
    id: &'a str,
    path: &'a Path,
    pid: u32,
}

impl Turn<'_> {
    async fn protocol(
        &self,
        mut pipe: ChildStdin,
        mut reader: BufReader<ChildStdout>,
        goal: &str,
        mut rx: UnboundedReceiver<Input>,
    ) -> Result<&'static str> {
        let session = self.session;
        let owner = tokio::select! {
            _=rx.recv()=>return Ok("Stopped"),
            res=timeout(Duration::from_secs(60),self.mode.initialize(self.pid,&mut pipe,&mut reader))=>res.map_err(|_|"Claude startup timed out.")??,
        };
        session.db(|d| d.claude_account(&owner))?;
        write(&mut pipe,json!({"type":"user","message":{"role":"user","content":goal},"parent_tool_use_id":null,"session_id":self.id})).await?;
        let mut bytes = vec![];
        let mut ready = false;
        let mut pending = HashMap::<String, (String, Value)>::new();
        let mut seen = HashSet::new();
        // Claude emits one assistant event per content block. Count each model
        // message once, then replace the estimate with authoritative turn usage.
        let mut counted = HashSet::new();
        let mut estimate = 0i64;
        let prior = session.db(|d| d.task(session.id))?.tokens.unwrap_or(0);
        let update_tokens = |n: i64| -> Result<()> {
            let total = prior.checked_add(n).ok_or("Invalid Claude usage.")?;
            session.db(|d| {
                d.0.execute(
                    "UPDATE tasks SET tokens=? WHERE id=?",
                    params![total, session.id],
                )
            })?;
            (session.notify)();
            Ok(())
        };
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let v = tokio::select! {
                biased;
                input=rx.recv()=>match input {
                    Some(Input::Reply(key,allow))=>{
                        let Some((id,input))=pending.remove(&key) else {continue};
                        let allow=allow && safe_target(self.path,&input);
                        respond(&mut pipe,&id,allow.then_some(&input)).await?;
                        session.message("system",if allow {"File change allowed once."} else {"File change denied."})?;
                        if pending.is_empty(){ session.state("Running")? }
                        continue
                    }
                    _=>return Ok("Stopped")
                },
                _=tokio::time::sleep_until(deadline),if !ready=>return Err("Claude did not finish starting.".into()),
                msg=frame(&mut reader,&mut bytes)=>msg?,
            };
            bytes.clear();
            if v.get("session_id").is_some() && v["session_id"] != self.id {
                return Err("Mismatched Claude session.".into());
            }
            match v["type"].as_str() {
                Some("system") if v["subtype"] == "init" => {
                    if ready || v["session_id"] != self.id {
                        return Err("Unexpected Claude session.".into());
                    }
                    self.mode.check_init(&v, self.path)?;
                    if !session.review {
                        session.db(|d| {
                            d.0.execute(
                                "UPDATE tasks SET thread=? WHERE id=?",
                                params![self.id, session.id],
                            )
                        })?;
                    }
                    ready = true;
                    session.state("Running")?;
                }
                Some("control_request") => {
                    let id = v["request_id"]
                        .as_str()
                        .ok_or("Missing Claude request ID.")?;
                    if !seen.insert(id.to_owned()) {
                        return Err("Duplicate Claude request.".into());
                    }
                    if ready && self.mode == Mode::Supervised {
                        if let Some(req) = approval(self.path, &v["request"]) {
                            pending.insert(
                                req.key.clone(),
                                (id.to_owned(), v["request"]["input"].clone()),
                            );
                            session
                                .live
                                .lock()
                                .unwrap()
                                .get_mut(session.id)
                                .ok_or("Task closed.")?
                                .requests
                                .push(req);
                            session.state("Approval")?;
                            continue;
                        }
                    }
                    respond(&mut pipe, id, None).await?;
                    session.message(
                        "system",
                        "Denied an unsupported or sensitive Claude request.",
                    )?;
                }
                Some("control_cancel_request") => {
                    pending.retain(|_, (id, _)| v["request_id"] != *id);
                    session
                        .live
                        .lock()
                        .unwrap()
                        .get_mut(session.id)
                        .ok_or("Task closed.")?
                        .requests
                        .retain(|r| pending.contains_key(&r.key));
                    if ready && pending.is_empty() {
                        session.state("Running")?
                    }
                }
                Some("rate_limit_event") if !owner.is_empty() => {
                    if let Some(data) = quota(&v["rate_limit_info"]) {
                        session.db(|d| d.observe_quota(&owner, &data))?;
                        (session.notify)();
                    }
                }
                Some("assistant") if ready => {
                    let msg = &v["message"];
                    if let (Some(id), Some(n)) = (msg["id"].as_str(), tokens(&msg["usage"])) {
                        if counted.insert(id.to_owned()) {
                            estimate = estimate.checked_add(n).ok_or("Invalid Claude usage.")?;
                            update_tokens(estimate)?;
                        }
                    }
                    for block in v["message"]["content"].as_array().into_iter().flatten() {
                        if block["type"] == "tool_use" {
                            if let Some(tool) = block["name"]
                                .as_str()
                                .filter(|name| self.mode.tools().contains(name))
                            {
                                session.message("activity", &format!("Claude · {tool}"))?;
                            }
                        }
                    }
                }
                Some("result") => {
                    if !ready || v["session_id"] != self.id || !pending.is_empty() {
                        return Err("Unexpected Claude result.".into());
                    }
                    if let Some(n) = tokens(&v["usage"]) {
                        update_tokens(n)?;
                    }
                    if v["subtype"] != "success" || v["is_error"] != false {
                        return Err(
                            "Claude could not finish. Check Claude Code login and usage limits."
                                .into(),
                        );
                    }
                    let text = v["result"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .ok_or("Claude returned no final answer.")?;
                    session.message(
                        if session.review {
                            "claude_reviewer"
                        } else {
                            "claude"
                        },
                        text,
                    )?;
                    return Ok("Finished");
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{provider::Live, store::Db};
    use std::sync::Mutex;
    use tokio::sync::mpsc;

    #[test]
    fn denied_targets_and_sensitive_previews() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::os::unix::fs::symlink("/tmp", root.join("link")).unwrap();
        let preview = |name: &str, content: &str| {
            approval(
                root,
                &json!({
                    "subtype":"can_use_tool","tool_name":"Write",
                    "input":{"file_path":root.join(name),"content":content}
                }),
            )
        };
        assert!(preview("src/a.rs", "hello").is_some());
        assert!(preview("src/a.rs", "password=secret").is_none());
        for name in [
            ".git/config",
            ".env.local",
            "../file",
            "link/file",
            "/tmp/file",
            ".ClAuDe/settings.json",
        ] {
            assert!(preview(name, "hello").is_none());
        }
    }

    #[test]
    fn account_is_opaque_and_unknown_usage_is_not_zero() {
        let digest = owner(&json!({"email":"private@example.invalid"}));
        assert!(digest.starts_with("claude:") && digest.len() == 71 && !digest.contains('@'));
        assert!(owner(&json!({})).is_empty());
        assert_eq!(tokens(&json!({})), None);
        assert_eq!(
            tokens(&json!({"input_tokens":i64::MAX,"output_tokens":1})),
            None
        );
        assert_eq!(
            quota(&json!({"rateLimitType":"five_hour","resetsAt":42})),
            None
        );
        assert_eq!(
            quota(&json!({"rateLimitType":"seven_day","resetsAt":42,"utilization":0.93})).unwrap()
                ["secondary"]["usedPercent"],
            93
        );
    }

    #[tokio::test]
    async fn supervised_resume_and_independent_reviewer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let db = Mutex::new(Db::open(Path::new(":memory:")).unwrap());
        let live = Mutex::new(HashMap::new());
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qa/claude_fixture.py");
        assert!(!verified(&fixture));
        {
            let d = db.lock().unwrap();
            d.0.execute("INSERT INTO projects VALUES('repo')", [])
                .unwrap();
            for id in ["a", "b", "c"] {
                d.prepare(id, "repo", "abc", id, 1000).unwrap();
                d.0.execute("UPDATE tasks SET provider='claude' WHERE id=?", [id])
                    .unwrap();
            }
        }
        let turn = |id: &'static str, goal: &'static str| {
            let (tx, rx) = mpsc::unbounded_channel();
            live.lock().unwrap().insert(
                id.into(),
                Live {
                    tx,
                    requests: vec![],
                },
            );
            let s = Session {
                db: &db,
                live: &live,
                id,
                notify: &|| {},
                review: goal == "review",
            };
            let binary = &fixture;
            async move {
                let answer = async {
                    if matches!(goal, "accept" | "decline" | "wrong-session") {
                        loop {
                            // The fixture cancels its first request before sending the second.
                            {
                                let mut sessions = s.live.lock().unwrap();
                                let active = sessions.get_mut(id).unwrap();
                                if active
                                    .requests
                                    .iter()
                                    .any(|r| r.command.contains("do not persist"))
                                {
                                    assert_eq!(active.requests.len(), 1);
                                    assert_eq!(s.db(|d| d.task(id)).unwrap().tokens, Some(8));
                                    let key = active.requests[0].key.clone();
                                    active.answer(&key, goal == "accept").unwrap();
                                    assert!(active.answer(&key, true).is_err());
                                    break;
                                }
                            }
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                    }
                };
                let result = timeout(Duration::from_secs(10), async {
                    tokio::join!(run_verified(&s, binary, path, goal, rx), answer)
                })
                .await
                .unwrap();
                result.0
            }
        };
        fs::write(path.join("analytics"), "1").unwrap();
        assert!(turn("c", "analytics")
            .await
            .unwrap_err()
            .contains("No prompt sent"));
        fs::remove_file(path.join("analytics")).unwrap();
        assert!(turn("c", "unsafe")
            .await
            .unwrap_err()
            .contains("restrictions"));
        assert!(turn("c", "malformed")
            .await
            .unwrap_err()
            .contains("Malformed"));
        assert!(turn("c", "wrong-session")
            .await
            .unwrap_err()
            .contains("Mismatched"));
        let (a, b) = tokio::join!(turn("a", "accept"), turn("b", "decline"));
        assert_eq!(a.unwrap(), "Finished");
        assert_eq!(b.unwrap(), "Finished");
        let task = |id: &str| db.lock().unwrap().task(id).unwrap();
        let first = task("a").thread.unwrap();
        assert_ne!(task("b").thread.unwrap(), first);
        db.lock()
            .unwrap()
            .0
            .execute(
                "UPDATE tasks SET mode_override='read-only' WHERE id='a'",
                [],
            )
            .unwrap();
        assert_eq!(turn("a", "resume").await.unwrap(), "Finished");
        assert_eq!(turn("a", "review").await.unwrap(), "Finished");
        assert_eq!(task("a").thread.unwrap(), first);
        assert_eq!(task("a").tokens, Some(57));
        assert_eq!(task("b").tokens, Some(19));
        let d = db.lock().unwrap();
        let messages = d.messages("a", None).unwrap();
        assert_eq!(messages[0].role, "claude_reviewer");
        assert!(!messages
            .iter()
            .any(|m| m.body.contains("do not persist") || m.body.contains('@')));
        let windows = d.quotas().unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0]["provider"], "claude");
        assert_eq!(windows[0]["used"], 96);
    }
}
