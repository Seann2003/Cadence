//! Claude Code stream-JSON. The builder owns the only resumable session.
//! Review receives a fresh UUID, no tools and no persisted conversation.
use crate::{
    err,
    provider::{frame, write, Approval, Input, Session},
    store::{redact, Db},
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
    sync::Mutex,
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

pub(crate) static GATE: crate::verification::Gate =
    crate::verification::Gate::new("claude", SHA, VERSION);

pub fn version(path: &Path) -> Option<String> {
    GATE.version(path)
}

#[cfg(test)]
pub fn discover() -> Result<PathBuf> {
    search(false)
}

pub fn discover_checked() -> Result<PathBuf> {
    search(true)
}

fn search(check_updates: bool) -> Result<PathBuf> {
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
    GATE.discover(
        paths,
        check_updates,
        "Claude Code was not found. Install the native Claude Code CLI to use Claude.",
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Supervised,
    Auto,
    Dangerous,
    ReadOnly,
    Review,
}

impl Mode {
    fn permission(self) -> &'static str {
        match self {
            Self::Supervised | Self::Auto => "default",
            Self::Dangerous => "bypassPermissions",
            Self::Review | Self::ReadOnly => "dontAsk",
        }
    }

    fn tools(self) -> &'static [&'static str] {
        match self {
            Self::Dangerous => &["Bash", "Edit", "Glob", "Grep", "Read", "Write"],
            Self::Supervised | Self::Auto => &["Edit", "Glob", "Grep", "Read", "Write"],
            Self::ReadOnly => &["Glob", "Grep", "Read"],
            Self::Review => &[],
        }
    }

    fn enabled_tools(self, agents: bool) -> Vec<&'static str> {
        let mut tools = self.tools().to_vec();
        if agents && self != Self::Review {
            tools.insert(0, "Task");
        }
        tools
    }

    fn command(
        self,
        binary: &Path,
        path: &Path,
        id: &str,
        resume: bool,
        fast: bool,
        agents: bool,
    ) -> Command {
        // Do not inherit custom endpoints, API keys, exporters or policy overrides.
        // --restricted also ignores user/project/local settings. Managed policy still applies.
        let mut settings = json!({"disableAllHooks":true,"fastMode":fast});
        let mut cmd = Command::new(binary);
        if self == Self::Dangerous {
            // --restricted forbids bypass. Keep all settings sources and hooks disabled.
            cmd.args([
                "--setting-sources",
                "",
                "--dangerously-skip-permissions",
                "--permission-prompts",
                "none",
            ]);
        } else {
            cmd.arg("--restricted");
            settings["permissions"] = json!({"ask":["Edit","Write"]});
        }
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
                "--replay-user-messages",
                "--include-partial-messages",
                "--disable-slash-commands",
                "--safe-mode",
                "--no-chrome",
                "--strict-mcp-config",
                "--settings",
                &settings.to_string(),
                "--tools",
                &self.enabled_tools(agents).join(","),
            ]);
        if matches!(self, Self::Supervised | Self::Auto) {
            cmd.args([
                "--permission-mode",
                "manual",
                "--permission-prompt-tool",
                "stdio",
            ]);
        } else if self != Self::Dangerous {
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
        expected: &str,
        pid: u32,
        fast: bool,
        pipe: &mut ChildStdin,
        reader: &mut BufReader<ChildStdout>,
    ) -> Result<(String, Value)> {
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
                || data["claude_code_version"] != expected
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
            if fast && data["fast_mode_state"] != "on" {
                return Err("Claude Fast mode is unavailable. Select Standard to continue.".into());
            }
            return Ok((owner(&data["account"]), data["models"].clone()));
        }
    }

    fn check_init(self, v: &Value, path: &Path, expected: &str, agents: bool) -> Result<()> {
        if v["cwd"].as_str() != path.to_str()
            || v["claude_code_version"] != expected
            || v["tools"] != json!(self.enabled_tools(agents))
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

// No project, conversation, tool or model request is needed for either probe.
async fn probe(binary: &Path, limits: Option<&Mutex<Db>>) -> Result<Value> {
    let expected = GATE.checked_version(binary)?;
    let dir = tempfile::tempdir().map_err(err)?;
    let cwd = dir.path().canonicalize().map_err(err)?;
    let mut child = Mode::Review
        .command(
            binary,
            &cwd,
            &Uuid::new_v4().to_string(),
            false,
            false,
            false,
        )
        .spawn()
        .map_err(err)?;
    let pid = child.id().ok_or("Missing Claude process identity.")?;
    let mut pipe = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let request = async {
        let (owner, models) = Mode::Review
            .initialize(&expected, pid, false, &mut pipe, &mut reader)
            .await?;
        let Some(db) = limits else { return Ok(models) };
        db.lock().unwrap().claude_account(&owner).map_err(err)?;
        if owner.is_empty() {
            return Err("Sign in to Claude Code to see account usage.".into());
        }
        // The pinned CLI's experimental /usage API scans recent local transcripts
        // by default. Only request the account's current plan limits.
        write(
            &mut pipe,
            json!({"type":"control_request","request_id":"usage",
            "request":{"subtype":"get_usage","skip_behaviors":true}}),
        )
        .await?;
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let v = frame(&mut reader, &mut bytes).await?;
            if v["type"] == "system" && v["subtype"] == "ui_invalidate" {
                continue;
            }
            let res = &v["response"];
            if v["type"] != "control_response"
                || res["request_id"] != "usage"
                || res["subtype"] != "success"
            {
                return Err("Unexpected Claude usage response.".into());
            }
            let windows = plan_windows(&res["response"]);
            if windows.is_empty() {
                return Err("Claude did not report current plan windows.".into());
            }
            let db = db.lock().unwrap();
            let tx = db.0.unchecked_transaction().map_err(err)?;
            for window in windows {
                db.observe_quota(&owner, &window).map_err(err)?;
            }
            tx.commit().map_err(err)?;
            return Ok(models);
        }
    };
    let result = timeout(Duration::from_secs(20), request).await;
    drop(pipe);
    drop(reader);
    if timeout(Duration::from_secs(2), child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
    result.map_err(|_| "Claude account request timed out.")?
}

pub async fn models(binary: &Path) -> Result<Value> {
    probe(binary, None).await
}
pub async fn refresh_limits(binary: &Path, db: &Mutex<Db>) -> Result<()> {
    probe(binary, Some(db)).await.map(drop)
}

// get_usage reports percentages and ISO times. In-turn rate_limit_event
// messages instead carry a fraction and a Unix timestamp.
fn plan_windows(response: &Value) -> Vec<Value> {
    if response["rate_limits_available"] != true {
        return vec![];
    }
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    [
        "five_hour",
        "seven_day",
        "seven_day_opus",
        "seven_day_sonnet",
    ]
    .iter()
    .filter_map(|key| {
        let window = &response["rate_limits"][*key];
        let used = window["utilization"]
            .as_f64()
            .filter(|n| (0.0..=100.0).contains(n))?;
        let reset = time::OffsetDateTime::parse(
            window["resets_at"].as_str()?,
            &time::format_description::well_known::Rfc3339,
        )
        .ok()?
        .unix_timestamp();
        if reset <= now {
            return None;
        }
        quota_window(key, used.floor() as i64, reset)
    })
    .collect()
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
    quota_window(
        info["rateLimitType"].as_str()?,
        (used * 100.0).floor() as i64,
        reset,
    )
}

fn quota_window(key: &str, percent: i64, reset: i64) -> Option<Value> {
    let (name, kind, minutes) = match key {
        "five_hour" => ("Claude", "primary", 300),
        "seven_day" => ("Claude", "secondary", 10080),
        "seven_day_opus" => ("Claude Opus", "secondary", 10080),
        "seven_day_sonnet" => ("Claude Sonnet", "secondary", 10080),
        _ => return None,
    };
    Some(
        json!({"limitId":name,kind:{"windowDurationMins":minutes,"usedPercent":percent,"resetsAt":reset}}),
    )
}

// The SDK reports turn usage in "usage". "modelUsage" may include resumed turns.
fn tokens(usage: &Value) -> Option<i64> {
    sum_tokens(
        usage,
        [
            "input_tokens",
            "output_tokens",
            "cache_creation_input_tokens",
            "cache_read_input_tokens",
        ],
    )
}

fn sum_tokens(usage: &Value, fields: [&str; 4]) -> Option<i64> {
    let mut total = 0i64;
    for field in fields {
        if field.starts_with("cache") && usage.get(field).is_none() {
            continue;
        }
        total = total.checked_add(usage[field].as_i64().filter(|n| *n >= 0)?)?;
    }
    Some(total)
}

// With subagents, usage can cover just the lead. The per-result model
// breakdown includes the lead and its helpers, even on a resumed session.
fn turn_tokens(result: &Value, agents: bool) -> Option<i64> {
    let lead = tokens(&result["usage"]);
    if !agents {
        return lead;
    }
    let combined = result["model_usage_since_last_result"]
        .as_object()
        .filter(|models| !models.is_empty())
        .and_then(|models| {
            models.values().try_fold(0i64, |sum, model| {
                sum.checked_add(sum_tokens(
                    model,
                    [
                        "inputTokens",
                        "outputTokens",
                        "cacheCreationInputTokens",
                        "cacheReadInputTokens",
                    ],
                )?)
            })
        });
    combined.max(lead)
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
        agent: None,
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
    let expected = GATE.checked_version(binary)?;
    run_verified(session, binary, path, goal, rx, &expected).await
}

async fn run_verified(
    session: &Session<'_>,
    binary: &Path,
    path: &Path,
    goal: &str,
    rx: UnboundedReceiver<Input>,
    expected: &str,
) -> Result<&'static str> {
    let task = session.db(|d| d.task(session.id))?;
    let mode = match (session.review, task.mode.as_str()) {
        (true, _) => Mode::Review,
        (false, "supervised") => Mode::Supervised,
        (false, "auto") => Mode::Auto,
        (false, "dangerous") => Mode::Dangerous,
        (false, "read-only") => Mode::ReadOnly,
        _ => return Err("Unsupported Claude permission mode.".into()),
    };
    let previous = if session.review { None } else { task.thread };
    let resume = previous.is_some();
    let id = previous.unwrap_or_else(|| Uuid::new_v4().to_string());
    Uuid::parse_str(&id).map_err(|_| "Invalid Claude session ID.")?;
    let path = path.canonicalize().map_err(err)?;
    let fast = task.provider == "claude" && task.fast;
    let agents = session.limits.is_some();
    let mut cmd = mode.command(binary, &path, &id, resume, fast, agents);
    if let Some(source) = task.source_session.filter(|_| !session.review && !resume) {
        let source = Uuid::parse_str(&source).map_err(|_| "Invalid Claude source session.")?;
        cmd.arg("--resume")
            .arg(source.to_string())
            .arg("--fork-session");
    }
    if task.provider == "claude" {
        if let Some(model) = task.model.as_ref() {
            if model != "default" {
                cmd.arg("--model").arg(model);
            }
            if let Some(effort) = task.effort.as_ref() {
                cmd.arg("--effort").arg(effort);
            }
        }
    }
    let mut child = cmd.spawn().map_err(err)?;
    let pid = child.id().ok_or("Missing Claude process identity.")?;
    let registered = crate::recovery::register(&session.db.lock().unwrap(), session.id, pid);
    let result = match registered {
        Ok(()) => {
            let pipe = child.stdin.take().unwrap();
            let reader = BufReader::new(child.stdout.take().unwrap());
            Turn {
                expected,
                agents,
                mode,
                session,
                id: &id,
                path: &path,
                pid,
                fast,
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
    agents: bool,
    expected: &'a str,
    mode: Mode,
    session: &'a Session<'a>,
    id: &'a str,
    path: &'a Path,
    pid: u32,
    fast: bool,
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
        let (owner, _models) = tokio::select! {
            _=rx.recv()=>return Ok("Stopped"),
            res=timeout(Duration::from_secs(60),self.mode.initialize(self.expected,self.pid,self.fast,&mut pipe,&mut reader))=>res.map_err(|_|"Claude startup timed out.")??,
        };
        session.db(|d| d.claude_account(&owner))?;
        write(&mut pipe,json!({"type":"user","message":{"role":"user","content":goal},"parent_tool_use_id":null,"session_id":self.id})).await?;
        let mut bytes = vec![];
        let mut activity = None::<crate::agents::Activity>;
        let mut ready = false;
        let mut pending = HashMap::<String, (String, Value)>::new();
        let mut seen = HashSet::new();
        // Claude emits one assistant event per content block. Count each model
        // message once, then replace the estimate with authoritative turn usage.
        let mut counted = HashSet::new();
        let mut last_request: Option<(String, i64)> = None;
        let mut estimate = 0i64;
        let mut prior = session.db(|d| d.task(session.id))?.tokens.unwrap_or(0);
        let update_tokens =
            |prior: i64, n: i64, completed: Option<(&Value, Option<(&str, i64)>)>| -> Result<()> {
                let total = prior.checked_add(n).ok_or("Invalid Claude usage.")?;
                session.db(|d| {
                    let tx = d.0.unchecked_transaction()?;
                    if let Some((result, last)) = completed {
                        crate::meter::claude(&tx, session.id, session.review, last, result, n)?;
                    }
                    tx.execute(
                        "UPDATE tasks SET tokens=? WHERE id=?",
                        params![total, session.id],
                    )?;
                    tx.commit()
                })?;
                (session.notify)();
                Ok(())
            };
        let mut steering = None::<String>;
        let mut followup = false;
        let mut deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let v = tokio::select! {
                biased;
                input=rx.recv()=>match input {
                    Some(Input::Steer(ticket,text))=>{
                        write(&mut pipe,json!({"type":"user","uuid":ticket,"message":{"role":"user","content":text},
                            "parent_tool_use_id":null,"session_id":self.id})).await?;
                        steering=Some(ticket);
                        continue
                    }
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
                _=tokio::time::sleep_until(deadline),if !ready || followup=>return Err("Claude did not confirm the next turn.".into()),
                msg=frame(&mut reader,&mut bytes)=>msg?,
            };
            bytes.clear();
            if v.get("session_id").is_some() && v["session_id"] != self.id {
                return Err("Mismatched Claude session.".into());
            }
            if let Some(log) = &mut activity {
                log.claude(session, &v)?;
            }
            match v["type"].as_str() {
                Some("stream_event")
                    if ready
                        && v["session_id"] == self.id
                        && v["parent_tool_use_id"].is_null()
                        && v["agent_id"].is_null() =>
                {
                    let event = &v["event"];
                    if event["type"] == "content_block_delta"
                        && event["delta"]["type"] == "text_delta"
                    {
                        if let Some(text) = event["delta"]["text"].as_str() {
                            session.delta(text);
                        }
                    }
                }
                Some("system") if v["subtype"] == "init" => {
                    if ready || v["session_id"] != self.id {
                        return Err("Unexpected Claude session.".into());
                    }
                    self.mode
                        .check_init(&v, self.path, self.expected, self.agents)?;
                    if activity.is_none() {
                        activity = Some(crate::agents::Activity::start(
                            session,
                            "Claude",
                            &v["model"],
                        )?);
                    }
                    if !session.review {
                        session.db(|d| {
                            d.0.execute(
                                "UPDATE tasks SET thread=? WHERE id=?",
                                params![self.id, session.id],
                            )
                        })?;
                    }
                    ready = true;
                    session.builder_ready()?;
                }
                Some("user")
                    if ready
                        && v["isReplay"] == true
                        && v["session_id"] == self.id
                        && v["parent_tool_use_id"].is_null()
                        && v["agent_id"].is_null() =>
                {
                    if let Some(ticket) = steering.as_deref().filter(|id| v["uuid"] == **id) {
                        session.receipt(ticket, "accepted")?;
                        steering = None;
                        followup = false;
                    }
                }
                Some("control_request") => {
                    let id = v["request_id"]
                        .as_str()
                        .ok_or("Missing Claude request ID.")?;
                    if !seen.insert(id.to_owned()) {
                        return Err("Duplicate Claude request.".into());
                    }
                    if ready && matches!(self.mode, Mode::Supervised | Mode::Auto) {
                        if let Some(req) = approval(self.path, &v["request"]) {
                            if self.mode == Mode::Auto {
                                respond(&mut pipe, id, Some(&v["request"]["input"])).await?;
                                session.message(
                                    "activity",
                                    "Claude · Automatically allowed a validated workspace edit",
                                )?;
                                continue;
                            }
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
                Some("system")
                    if ready
                        && !session.review
                        && v["subtype"] == "compact_boundary"
                        && v["session_id"] == self.id
                        && v["parent_tool_use_id"].is_null()
                        && v["agent_id"].is_null() =>
                {
                    session.compacted()?;
                    last_request = None;
                }
                Some("assistant") if ready => {
                    let msg = &v["message"];
                    let child = !v["parent_tool_use_id"].is_null() || !v["agent_id"].is_null();
                    if let (Some(id), Some(n)) = (msg["id"].as_str(), tokens(&msg["usage"])) {
                        if counted.insert(id.to_owned()) {
                            estimate = estimate.checked_add(n).ok_or("Invalid Claude usage.")?;
                            if !child {
                                last_request =
                                    msg["model"].as_str().map(|model| (model.to_owned(), n));
                            }
                            update_tokens(prior, estimate, None)?;
                            if let Some(log) = &activity {
                                log.check_spend(session)?;
                            }
                        }
                    }
                    // Count helper usage without duplicating its tools in the lead transcript.
                    if child {
                        continue;
                    }
                    for block in msg["content"].as_array().into_iter().flatten() {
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
                    if let Some(n) = turn_tokens(&v, self.agents) {
                        let last = last_request.as_ref().map(|(model, last)| {
                            (
                                model.as_str(),
                                if counted.len() == 1 && !self.agents {
                                    n
                                } else {
                                    *last
                                },
                            )
                        });
                        update_tokens(prior, n, Some((&v, last)))?;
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
                    // A steer at the final response boundary is queued by Claude
                    // as another command in this same process. Never resubmit it.
                    if steering.is_some() && !followup {
                        if let Some(log) = &activity {
                            log.check_spend(session)?;
                        }
                        followup = true;
                        ready = false;
                        prior = session.db(|d| d.task(session.id))?.tokens.unwrap_or(0);
                        estimate = 0;
                        counted.clear();
                        last_request = None;
                        deadline = tokio::time::Instant::now() + Duration::from_secs(60);
                        continue;
                    }
                    session.finish_updates(text);
                    return Ok("Finished");
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
pub async fn steer_fixture(
    session: &Session<'_>,
    path: &Path,
    goal: &str,
    rx: UnboundedReceiver<Input>,
) -> Result<&'static str> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qa/claude_fixture.py");
    run_verified(session, &fixture, path, goal, rx, VERSION).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_bypass_enables_shell() {
        let path = Path::new("/task");
        for mode in [
            Mode::Review,
            Mode::ReadOnly,
            Mode::Supervised,
            Mode::Auto,
            Mode::Dangerous,
        ] {
            let cmd = mode.command(path, path, "abc", false, false, false);
            let has = |flag: &str| cmd.as_std().get_args().any(|v| v == flag);
            let danger = mode == Mode::Dangerous;
            assert_eq!(mode.tools().contains(&"Bash"), danger);
            assert_eq!(has("--dangerously-skip-permissions"), danger);
            assert_eq!(has("--restricted"), !danger);
            assert_eq!(
                has("--permission-prompt-tool"),
                matches!(mode, Mode::Auto | Mode::Supervised)
            );
            assert_eq!(mode.permission() == "bypassPermissions", danger);
        }
        assert!(Mode::Review.tools().is_empty());
    }

    use crate::provider::Live;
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
    fn plan_windows_keep_percentages_separate_from_event_fractions() {
        let response = json!({"rate_limits_available":true,"rate_limits":{
            "five_hour":{"utilization":1,"resets_at":"2099-01-01T00:00:00.000000+00:00"},
            "seven_day":{"utilization":91,"resets_at":"2099-01-04T00:00:00Z"},
            "seven_day_sonnet":{"utilization":90,"resets_at":null},
            "seven_day_opus":{"utilization":101,"resets_at":"2099-01-04T00:00:00Z"},
        }});
        let windows = plan_windows(&response);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0]["primary"]["usedPercent"], 1);
        assert_eq!(windows[1]["secondary"]["usedPercent"], 91);
        assert!(plan_windows(&json!({"rate_limits_available":false})).is_empty());
        assert!(
            plan_windows(&json!({"rate_limits_available":true,"rate_limits":{
                "five_hour":{"utilization":90,"resets_at":"2000-01-01T00:00:00Z"}
            }}))
            .is_empty()
        );
    }

    #[tokio::test]
    #[ignore = "Explicit account-only test with the signed-in native Claude Code CLI"]
    async fn live_claude_limits() {
        let binary = discover().unwrap();
        let db = Mutex::new(Db::open(Path::new(":memory:")).unwrap());
        refresh_limits(&binary, &db).await.unwrap();
        let windows = db.lock().unwrap().quotas().unwrap();
        assert!(!windows.is_empty());
        for w in &windows {
            assert_eq!(w["provider"], "claude");
            assert!((0..=100).contains(&w["used"].as_i64().unwrap()));
            assert!(
                w["reset"].as_i64().unwrap() > time::OffsetDateTime::now_utc().unix_timestamp()
            );
        }
        println!(
            "Confirmed {} live Claude windows with usage and future resets",
            windows.len()
        );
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
        assert!(GATE.checked_version(&fixture).is_err());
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
        db.lock()
            .unwrap()
            .0
            .execute(
                "UPDATE tasks SET source_session=? WHERE id='a'",
                [Uuid::new_v4().to_string()],
            )
            .unwrap();
        let turn = |id: &'static str, goal: &'static str| {
            let (tx, rx) = mpsc::unbounded_channel();
            live.lock().unwrap().insert(id.into(), Live::new(tx));
            let s = Session {
                db: &db,
                live: &live,
                id,
                limits: (goal == "accept").then(crate::agents::Limits::default),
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
                                    assert_eq!(
                                        s.db(|d| d.task(id)).unwrap().tokens,
                                        Some(if goal == "accept" { 105 } else { 8 })
                                    );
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
                    tokio::join!(run_verified(&s, binary, path, goal, rx, VERSION), answer)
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
        assert_eq!(task("a").agent_count, 2);
        assert_eq!(task("b").agent_count, 1);
        let report = crate::agents::read(&db.lock().unwrap(), "a")
            .unwrap()
            .unwrap();
        let child = &report["agents"][1];
        assert_eq!(child["name"], "Check the parser");
        assert_eq!(child["status"], "Completed");
        assert_eq!(
            child["events"],
            json!(["Explore", "Read · parser.rs", "Checking input"])
        );
        assert_eq!(child["result"], "Checks passed. [redacted]");
        assert!(
            !report.to_string().contains("private")
                && !report.to_string().contains("do not persist")
        );
        let first = task("a").thread.unwrap();
        assert_ne!(task("b").thread.unwrap(), first);
        db.lock()
            .unwrap()
            .0
            .execute(
                "UPDATE tasks SET mode_override='read-only', model='sonnet',effort='high' WHERE id='a'",
                [],
            )
            .unwrap();
        assert_eq!(turn("a", "resume").await.unwrap(), "Finished");
        db.lock()
            .unwrap()
            .0
            .execute(
                "UPDATE tasks SET mode_override='dangerous' WHERE id='a'",
                [],
            )
            .unwrap();
        assert_eq!(turn("a", "review").await.unwrap(), "Finished");
        db.lock()
            .unwrap()
            .0
            .execute("UPDATE tasks SET mode_override='auto' WHERE id='c'", [])
            .unwrap();
        assert_eq!(turn("c", "auto").await.unwrap(), "Finished");
        assert!(live.lock().unwrap()["c"].requests.is_empty());
        assert_eq!(task("a").thread.unwrap(), first);
        assert_eq!(task("a").tokens, Some(57 + 97));
        assert_eq!(task("b").tokens, Some(19));
        let d = db.lock().unwrap();
        let messages = d.messages("a", None).unwrap();
        assert_eq!(messages[0].role, "claude_reviewer");
        assert!(!messages.iter().any(|m| m.body == "Claude · Read"));
        assert!(!messages
            .iter()
            .any(|m| m.body.contains("do not persist") || m.body.contains('@')));
        let windows = d.quotas().unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0]["provider"], "claude");
        assert_eq!(windows[0]["used"], 96);
    }
}
