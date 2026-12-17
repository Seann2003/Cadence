use crate::{
    store::{redact, Db},
    Result,
};
use rusqlite::params;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout, Command},
    sync::mpsc,
    time::timeout,
};
use uuid::Uuid;

// Cleared with qa/privacy.py on macOS arm64. Changes require a fresh control.
const SHA: &str = "6d04966587a2a8e4673cb93d1e2ea42c750b272b30abfa03c69e70a32012dd53";
pub const VERSION: &str = "0.177.4";

pub(crate) static GATE: crate::verification::Gate =
    crate::verification::Gate::new("codex", SHA, VERSION);

#[cfg(test)]
fn fixture(path: &Path) -> bool {
    path == PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../qa/codex_fixture.py")
}

pub fn version(path: &Path) -> Option<String> {
    #[cfg(test)]
    if fixture(path) {
        return Some(VERSION.into());
    }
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
    let mut candidates = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let nvm = PathBuf::from(home).join(".nvm/versions/node");
        for entry in fs::read_dir(nvm).into_iter().flatten().flatten() {
            candidates.push(entry.path().join("bin/codex"))
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        candidates.extend(
            std::env::split_paths(&paths)
                .filter(|p| p.is_absolute())
                .map(|p| p.join("codex")),
        )
    }
    candidates.extend([
        "/opt/homebrew/bin/codex".into(),
        "/usr/local/bin/codex".into(),
    ]);
    let mut paths = vec![];
    for path in candidates.into_iter().filter_map(|p| p.canonicalize().ok()) {
        // npm's JS launcher is never itself a provider.
        if let Some(root) = path.parent().and_then(Path::parent) {
            paths.push(root.join(
                "node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex",
            ));
        }
        if path.extension().is_none_or(|ext| ext != "js") {
            paths.push(path);
        }
    }
    GATE.discover(
        paths,
        check_updates,
        "Codex was not found. Install Codex to run tasks.",
    )
}

fn checked_version(path: &Path) -> Result<String> {
    #[cfg(test)]
    if fixture(path) {
        return Ok(VERSION.into());
    }
    GATE.checked_version(path)
}

pub(crate) fn safe_target(root: &Path, value: &Value) -> bool {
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
                | ".cursor"
                | ".kimi"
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

#[derive(Serialize, Clone, Debug)]
pub struct Approval {
    pub agent: Option<String>,
    pub key: String,
    pub command: String,
    pub reason: String,
    pub cwd: String,
}
pub enum Input {
    Stop,
    Reply(String, bool),
    Steer(String, String),
}
pub struct Live {
    pub tx: mpsc::UnboundedSender<Input>,
    pub requests: Vec<Approval>,
    pub steer_key: Option<String>,
    pub progress: crate::progress::Progress,
}
impl Live {
    pub fn new(tx: mpsc::UnboundedSender<Input>) -> Self {
        Self {
            tx,
            requests: vec![],
            steer_key: None,
            progress: Default::default(),
        }
    }
    pub fn answer(&mut self, key: &str, allow: bool) -> Result<()> {
        let i = self
            .requests
            .iter()
            .position(|r| r.key == key)
            .ok_or("This request is no longer active.")?;
        self.requests.remove(i);
        self.tx
            .send(Input::Reply(key.to_owned(), allow))
            .map_err(|_| "Session closed.".into())
    }
}
pub struct Session<'a> {
    pub limits: Option<crate::agents::Limits>,
    pub db: &'a Mutex<Db>,
    pub live: &'a Mutex<HashMap<String, Live>>,
    pub review: bool,
    pub id: &'a str,
    pub notify: &'a (dyn Fn() + Sync),
}
fn error(e: impl ToString) -> String {
    e.to_string()
}
pub(crate) async fn write(pipe: &mut ChildStdin, msg: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&msg).map_err(error)?;
    bytes.push(b'\n');
    timeout(Duration::from_secs(10), pipe.write_all(&bytes))
        .await
        .map_err(|_| "Provider input timed out.")?
        .map_err(error)
}
const LIMIT: u64 = 8 * 1024 * 1024;
// The caller retains partial bytes if a reply wins the select during a read.
pub(crate) async fn frame(
    reader: &mut BufReader<ChildStdout>,
    bytes: &mut Vec<u8>,
) -> Result<Value> {
    let size = reader
        .take(LIMIT + 1 - bytes.len() as u64)
        .read_until(b'\n', bytes)
        .await
        .map_err(error)?;
    if size == 0 {
        return Err(
            "Provider closed the session before completion. Check your provider login and configuration."
                .into(),
        );
    }
    if bytes.len() as u64 > LIMIT || bytes.last() != Some(&b'\n') {
        return Err("Incomplete or oversized provider message.".into());
    }
    serde_json::from_slice(bytes).map_err(|_| "Malformed provider response.".into())
}
fn private(c: &Value) -> bool {
    c["analytics"]["enabled"] == false
        && ["exporter", "trace_exporter", "metrics_exporter"]
            .iter()
            .all(|key| c["otel"][key] == "none")
}
fn permissions_match(v: &Value, path: &Path, mode: &str) -> bool {
    if v["cwd"].as_str() != path.to_str() || v["modelProvider"] != "openai" {
        return false;
    }
    let policy = if mode == "supervised" {
        "on-request"
    } else {
        "never"
    };
    if v["approvalPolicy"] != policy {
        return false;
    }
    let sandbox = &v["sandbox"];
    match mode {
        "read-only" => sandbox["type"] == "readOnly" && sandbox["networkAccess"] == false,
        "dangerous" => sandbox["type"] == "dangerFullAccess",
        "supervised" | "auto" => {
            v["approvalsReviewer"] == "user"
                && sandbox["type"] == "workspaceWrite"
                && sandbox["networkAccess"] == false
                && sandbox["writableRoots"] == json!([])
        }
        _ => false,
    }
}
fn request(v: &Value) -> Option<Approval> {
    let p = &v["params"];
    if v["method"] != "item/commandExecution/requestApproval"
        || !matches!(p["kind"].as_str(), None | Some("command"))
    {
        return None;
    }
    let command = p["command"].as_str()?;
    if command.is_empty()
        || command.len() > 8192
        || redact(command) != command
        || command
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return None;
    }
    Some(Approval {
        agent: None,
        key: Uuid::new_v4().to_string(),
        command: command.into(),
        reason: redact(
            p["reason"]
                .as_str()
                .unwrap_or("Additional shell access requested."),
        ),
        cwd: p["cwd"].as_str()?.to_owned(),
    })
}
// The Codex read-only sandbox governs model commands, but hooks, plugins and
// MCP helpers can start outside it and write project files even before a turn.
const EXTENSIONS: [&str; 3] = ["hooks", "plugins", "apps"];

fn restricted_config(config: &Value) -> Result<Value> {
    if EXTENSIONS.iter().any(|k| config["features"][k] != false) {
        return Err("Codex did not disable extensions. No prompt sent.".into());
    }
    // Codex merges nested settings. An empty table would keep existing servers.
    let mut overrides = json!({"mcp_servers":{}});
    if let Some(servers) = config.get("mcp_servers").filter(|v| !v.is_null()) {
        for key in servers
            .as_object()
            .ok_or("Invalid MCP configuration.")?
            .keys()
        {
            overrides["mcp_servers"][key] = json!({"enabled":false});
        }
    }
    Ok(overrides)
}

fn isolated_servers(status: &Value) -> bool {
    status["nextCursor"].is_null()
        && status["data"]
            .as_array()
            .is_some_and(|items| items.iter().all(|item| item["runtimeStatus"] == "disabled"))
}

fn spawn(
    binary: &Path,
    path: &Path,
    restricted: bool,
    helpers: usize,
) -> Result<(tokio::process::Child, String)> {
    let expected = checked_version(binary)?;
    let mut cmd = Command::new(binary);
    cmd.arg("app-server");
    if helpers == 0 {
        cmd.args(["--disable", "multi_agent", "-c", "agents.enabled=false"]);
    } else {
        cmd.args([
            "--enable",
            "multi_agent",
            "-c",
            "agents.enabled=true",
            "-c",
            &format!("agents.max_threads={helpers}"),
        ]);
    }
    if restricted {
        for feature in EXTENSIONS {
            cmd.args(["--disable", feature]);
        }
    }
    cmd.env_remove("CODEX_INTERNAL_ORIGINATOR_OVERRIDE")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("CODEX_SESSION_ID")
        .env_remove("CODEX_TOOL_CALL_ID")
        .args([
            "-c",
            "analytics.enabled=false",
            "-c",
            "otel.exporter=\"none\"",
            "-c",
            "otel.trace_exporter=\"none\"",
            "-c",
            "otel.metrics_exporter=\"none\"",
        ])
        .current_dir(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map(|child| (child, expected))
        .map_err(error)
}
// Startup and account reads never authorize tools or start a model turn.
async fn reply(reader: &mut BufReader<ChildStdout>, id: i32) -> Result<Value> {
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        let msg = frame(reader, &mut bytes).await?;
        if msg.get("id").is_none() {
            continue;
        }
        if msg.get("method").is_some() || msg["id"] != id {
            return Err("Unexpected request during Codex startup.".into());
        }
        if msg.get("error").is_some() {
            return Err(
                "Codex could not complete the request. Check your sign-in and connection.".into(),
            );
        }
        return Ok(msg["result"].clone());
    }
}
async fn handshake(
    expected: &str,
    path: &Path,
    pipe: &mut ChildStdin,
    reader: &mut BufReader<ChildStdout>,
    restricted: bool,
    helpers: usize,
) -> Result<(String, Option<Value>)> {
    write(pipe,json!({"method":"initialize","id":1,"params":{"clientInfo":{"name":"cadence","version":env!("CARGO_PKG_VERSION")}}})).await?;
    let version = reply(reader, 1).await?;
    if !version["userAgent"]
        .as_str()
        .is_some_and(|s| s.starts_with(&format!("cadence/{expected} ")))
    {
        return Err("Unexpected Codex version.".into());
    }
    write(pipe, json!({"method":"initialized","params":{}})).await?;
    write(
        pipe,
        json!({"method":"config/read","id":2,"params":{"cwd":path}}),
    )
    .await?;
    let settings = reply(reader, 2).await?;
    let config = &settings["config"];
    let enabled = helpers > 0;
    if config["features"]["multi_agent"] != enabled
        || config["agents"]["enabled"] != enabled
        || enabled && config["agents"]["max_concurrent_threads_per_session"] != helpers
    {
        return Err("Codex did not confirm the requested subagent limits. No prompt sent.".into());
    }
    if !private(config) {
        return Err("Analytics or exporter opt-outs could not be confirmed.".into());
    }
    let overrides = restricted.then(|| restricted_config(config)).transpose()?;
    write(
        pipe,
        json!({"method":"account/read","id":5,"params":{"refreshToken":false}}),
    )
    .await?;
    let res = reply(reader, 5).await?;
    let Some(user) = res["userId"].as_str().filter(|s| !s.is_empty()) else {
        return Ok((String::new(), overrides));
    };
    let identity = json!([
        user,
        res["account"]["workspaceName"],
        res["account"]["planType"]
    ]);
    Ok((
        format!("{:x}", Sha256::digest(identity.to_string())),
        overrides,
    ))
}

pub async fn models(binary: &Path) -> Result<Value> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let path = tmp.path().canonicalize().map_err(error)?;
    let (mut child, expected) = spawn(binary, &path, true, 0)?;
    let mut pipe = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let result=timeout(Duration::from_secs(20),async {
        handshake(&expected,&path,&mut pipe,&mut reader,true,0).await?;
        let mut models=vec![];
        let mut cursor=Value::Null;
        for id in 6..16 {
            write(&mut pipe,json!({"method":"model/list","id":id,"params":{"modelProvider":"openai","limit":100,"cursor":cursor}})).await?;
            let data=reply(&mut reader,id).await?;
            models.extend(data["data"].as_array().ok_or("Invalid Codex catalog.")?.iter().cloned());
            cursor=data["nextCursor"].clone();
            if cursor.is_null(){return Ok(Value::Array(models))}
        }
        Err("Codex returned an incomplete catalog.".into())
    }).await;
    drop(pipe);
    drop(reader);
    if timeout(Duration::from_secs(2), child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
    result.map_err(|_| "Model discovery timed out.")?
}

pub async fn refresh_limits(binary: &Path, db: &Mutex<Db>) -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let path = tmp.path().canonicalize().map_err(error)?;
    let (mut child, expected) = spawn(binary, &path, true, 0)?;
    let mut pipe = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let result=timeout(Duration::from_secs(20),async {
        let (owner,_)=handshake(&expected,&path,&mut pipe,&mut reader,true,0).await?;
        db.lock().unwrap().account(&owner).map_err(error)?;
        if owner.is_empty(){return Err("Sign in to Codex with a supported account to see usage.".to_string())}
        write(&mut pipe,json!({"method":"account/rateLimits/read","id":6,"params":{"excludeResetCreditDetails":true}})).await?;
        let data=reply(&mut reader,6).await?;
        let db=db.lock().unwrap();
        let tx=db.0.unchecked_transaction().map_err(error)?;
        if let Some(buckets)=data["rateLimitsByLimitId"].as_object().filter(|b|!b.is_empty()){
            for (name,bucket) in buckets{
                if !bucket.is_object(){continue}
                let mut bucket=bucket.clone();
                bucket["limitId"]=json!(name);
                db.observe_quota(&owner,&bucket).map_err(error)?;
            }
        }else{
            db.observe_quota(&owner,&data["rateLimits"]).map_err(error)?;
        }
        let resets=data["rateLimitResetCredits"]["availableCount"].as_u64();
        db.0.execute("UPDATE current_account SET resets=? WHERE id=1 AND owner=?",params![resets,owner]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(())
    }).await;
    drop(pipe);
    drop(reader);
    if timeout(Duration::from_secs(2), child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
    result.map_err(|_| "Usage request timed out.")?
}

impl Session<'_> {
    pub(crate) fn db<T>(&self, f: impl FnOnce(&Db) -> rusqlite::Result<T>) -> Result<T> {
        f(&self.db.lock().unwrap()).map_err(error)
    }
    pub(crate) fn state(&self, state: &str) -> Result<()> {
        self.db(|db| db.status(self.id, state))?;
        (self.notify)();
        Ok(())
    }
    pub fn message(&self, role: &str, s: &str) -> Result<()> {
        self.observe_message(role);
        self.db(|db| db.msg(self.id, role, s))?;
        (self.notify)();
        Ok(())
    }
    pub async fn run(
        &self,
        binary: &Path,
        path: &Path,
        goal: &str,
        rx: mpsc::UnboundedReceiver<Input>,
    ) -> Result<&'static str> {
        let task = self.db(|d| d.task(self.id))?;
        let restricted = self.review || matches!(task.mode.as_str(), "read-only" | "auto");
        let (mut child, expected) = spawn(
            binary,
            path,
            restricted,
            self.limits.map_or(0, |l| l.helpers),
        )?;
        let pid = child.id().ok_or("No process identity")?;
        let pipe = child.stdin.take().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        let result = self
            .protocol((pid, &expected), path, goal, rx, task, (pipe, reader))
            .await;
        // Only signal the process group while we still hold its unreaped leader.
        if !matches!(result, Ok("Finished")) {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGTERM);
            }
        }
        if timeout(Duration::from_secs(3), child.wait()).await.is_err() {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
            child.wait().await.map_err(error)?;
        }
        result
    }

    async fn protocol(
        &self,
        (pid, expected): (u32, &str),
        path: &Path,
        goal: &str,
        mut rx: mpsc::UnboundedReceiver<Input>,
        task: crate::store::Task,
        (mut pipe, mut reader): (ChildStdin, BufReader<ChildStdout>),
    ) -> Result<&'static str> {
        let mut bytes = Vec::new();

        crate::recovery::register(&self.db.lock().unwrap(), self.id, pid)?;
        let restricted = self.review || matches!(task.mode.as_str(), "read-only" | "auto");
        let previous = if self.review { None } else { task.thread };
        let source = task
            .source_session
            .filter(|_| !self.review && previous.is_none());
        let mut reviewer_tokens = 0;
        let mut answer = String::new();
        let mut steering = None::<String>;

        let mut thread = None::<String>;
        let mut turn = None::<String>;
        let mut pending = HashMap::<String, (Value, String, String)>::new();
        let mut approval_ids = std::collections::HashSet::new();
        let mut seen = std::collections::HashSet::new();
        let (mut owner, overrides) = tokio::select! {
            _=rx.recv()=>return Ok("Stopped"),
            res=timeout(Duration::from_secs(60),handshake(expected,path,&mut pipe,&mut reader,restricted, self.limits.map_or(0, |l| l.helpers)))=>res.map_err(|_|"Codex startup timed out.")??,
        };
        self.db(|d| d.account(&owner))?;
        let mode = if self.review {
            "read-only"
        } else {
            task.mode.as_str()
        };
        let sandbox = match mode {
            "read-only" => "read-only",
            "auto" | "supervised" => "workspace-write",
            "dangerous" => "danger-full-access",
            _ => return Err("Unknown Codex permission mode.".into()),
        };
        let mut opts = json!({"cwd":path,"approvalPolicy":if mode=="supervised" {"on-request"} else {"never"},"approvalsReviewer":"user","sandbox":sandbox,"modelProvider":"openai"});
        let chosen = task.model.as_ref().filter(|_| task.provider == "codex");
        if let Some(model) = chosen {
            opts["model"] = json!(model);
            opts["serviceTier"] = if task.fast {
                json!("priority")
            } else {
                Value::Null
            };
        }
        if let Some(config) = overrides {
            opts["config"] = config;
        }
        if self.review {
            opts["ephemeral"] = json!(true);
        }
        let method = if let Some(prev) = &previous {
            opts["threadId"] = json!(prev);
            "thread/resume"
        } else if let Some(source) = &source {
            opts["threadId"] = json!(source);
            opts["excludeTurns"] = json!(true);
            "thread/fork"
        } else {
            "thread/start"
        };
        write(&mut pipe, json!({"method":method,"id":3,"params":opts})).await?;
        let mut activity = None::<crate::agents::Activity>;
        let mut agent_reads = HashMap::<String, String>::new();
        let mut expected = 3;
        loop {
            let value = tokio::select! {
            biased;
            input=rx.recv()=>match input{
            Some(Input::Steer(ticket,text))=>{
                write(&mut pipe,json!({"method":"turn/steer","id":ticket,"params":{
                    "threadId":thread,"expectedTurnId":turn,
                    "input":[{"type":"text","text":text,"text_elements":[]}]
                }})).await?;
                steering=Some(ticket);
                continue
            }
            Some(Input::Reply(key,allow))=>{
            let Some((id,_,_))=pending.remove(&key) else{continue};
            write(&mut pipe,json!({"id":id,"result":{"decision":if allow{"accept"}else{"decline"}}})).await?;
            self.message("system",if allow{"Command allowed once."}else{"Command denied."})?;
            if pending.is_empty(){self.state("Running")?}
            continue
            }
            _=>return Ok("Stopped")
            },
            msg=frame(&mut reader,&mut bytes)=>msg?,
            _=tokio::time::sleep(Duration::from_secs(60)),if expected>0=>return Err("Codex did not finish starting.".into()),
            };
            bytes.clear();
            let p = &value["params"];
            if value.get("method").is_none() {
                if let Some(ticket) = steering.as_deref().filter(|id| value["id"] == **id) {
                    let status = if value.get("error").is_some() {
                        "rejected"
                    } else if value["result"]["turnId"].as_str() == turn.as_deref() {
                        "accepted"
                    } else {
                        "unconfirmed"
                    };
                    self.receipt(ticket, status)?;
                    steering = None;
                    continue;
                }
                // A spawn normally carries only the child ID. Read its name
                // and role without resuming it or requesting its history.
                if let Some(child) = value["id"].as_str().and_then(|id| agent_reads.remove(id)) {
                    let metadata = &value["result"]["thread"];
                    if let (Some(log), Some(root)) = (&mut activity, thread.as_deref()) {
                        if metadata["id"] == child {
                            log.codex_metadata(self, root, metadata)?;
                        }
                    }
                    continue;
                }
                if expected == 0 || value["id"] != expected {
                    return Err("Unexpected response from Codex.".into());
                }
                if let Some(err) = value.get("error") {
                    return Err(redact(
                        err["message"]
                            .as_str()
                            .unwrap_or("Codex rejected this request."),
                    ));
                }
                let res = &value["result"];
                match expected {
                    3 | 6 => {
                        if expected == 3 {
                            if !permissions_match(res, path, mode) {
                                return Err("Codex could not enforce the requested workspace and permissions.".into());
                            }
                            if chosen.is_some_and(|m| res["model"].as_str() != Some(m.as_str())) {
                                return Err(
                                "Codex did not confirm the selected model. Refresh the model list."
                                    .into(),
                            );
                            }
                            if chosen.is_some() && task.fast && res["serviceTier"] != "priority" {
                                return Err(
                                    "Codex did not confirm Fast mode. Choose Standard to continue."
                                        .into(),
                                );
                            }
                            let id = res["thread"]["id"].as_str().ok_or("Missing thread ID")?;
                            if previous.as_ref().is_some_and(|s| s != id)
                                || source
                                    .as_ref()
                                    .is_some_and(|s| s == id || res["thread"]["forkedFromId"] != *s)
                            {
                                return Err("Mismatched Codex session.".into());
                            }
                            thread = Some(id.to_owned());
                            activity = Some(crate::agents::Activity::start(
                                self,
                                "Codex",
                                &res["model"],
                            )?);
                            if restricted {
                                write(
                                    &mut pipe,
                                    json!({"method":"mcpServerStatus/list","id":6,
                                "params":{"threadId":id,"limit":100,"detail":"toolsAndAuthOnly"}}),
                                )
                                .await?;
                                expected = 6;
                                continue;
                            }
                        } else if !isolated_servers(res) {
                            return Err(
                                "Codex could not disable external MCP servers. No prompt sent."
                                    .into(),
                            );
                        }
                        let id = thread.as_deref().ok_or("Missing thread ID")?;
                        if !self.review {
                            self.db(|d| {
                                d.0.execute(
                                    "UPDATE tasks SET thread=? WHERE id=?",
                                    params![id, self.id],
                                )
                            })?;
                        }
                        let mut turn_params = json!({"threadId":id,"input":[{"type":"text","text":goal,"text_elements":[]}]});
                        if let Some(model) = chosen {
                            turn_params["model"] = json!(model);
                            turn_params["effort"] = json!(task.effort);
                            turn_params["serviceTier"] = opts["serviceTier"].clone();
                        }
                        write(
                            &mut pipe,
                            json!({"method":"turn/start","id":4,"params":turn_params}),
                        )
                        .await?;
                    }
                    4 => {
                        turn = Some(
                            res["turn"]["id"]
                                .as_str()
                                .ok_or("Missing turn ID")?
                                .to_owned(),
                        );
                        self.builder_ready()?;
                    }
                    _ => unreachable!(),
                }
                expected = if expected == 4 { 0 } else { 4 };
                continue;
            }
            let method = value["method"].as_str().unwrap_or("");
            let ours = thread.is_some() && p["threadId"].as_str() == thread.as_deref();
            if value.get("id").is_some() {
                let target = p["threadId"].as_str().unwrap_or("");
                let turn_id = p["turnId"].as_str().unwrap_or("");
                let helper = activity
                    .as_ref()
                    .and_then(|log| log.requester(target, turn_id));
                let lead = ours && turn.as_deref() == Some(turn_id);
                if !approval_ids.insert(value["id"].to_string()) {
                    return Err("Duplicate provider request id.".into());
                }
                if mode == "supervised" && (lead || helper.is_some()) {
                    if let Some(mut req) = request(&value) {
                        req.agent = helper.map(str::to_owned);
                        pending.insert(
                            req.key.clone(),
                            (value["id"].clone(), target.into(), turn_id.into()),
                        );
                        self.live
                            .lock()
                            .unwrap()
                            .get_mut(self.id)
                            .ok_or("Task closed")?
                            .requests
                            .push(req);
                        self.state("Approval")?;
                        continue;
                    }
                }
                let id = &value["id"];
                let reply = match method {
                    "item/fileChange/requestApproval" | "item/commandExecution/requestApproval" => {
                        json!({"id":id,"result":{"decision":"decline"}})
                    }
                    "item/permissions/requestApproval" => {
                        json!({"id":id,"result":{"permissions":{},"scope":"turn"}})
                    }
                    _ => json!({"id":id,"error":{"code":-32601,"message":"Unsupported request"}}),
                };
                write(&mut pipe, reply).await?;
                self.message(
                    "system",
                    "Declined a request that Cadence cannot safely present.",
                )?;
                continue;
            }
            if method == "account/rateLimits/updated" && !owner.is_empty() {
                self.db(|d| d.observe_quota(&owner, &p["rateLimits"]))?;
                (self.notify)();
                continue;
            }
            if method == "account/updated"
                && p["reason"] != "workspaceRoutingReady"
                && !owner.is_empty()
            {
                owner.clear();
                self.db(|d| d.account(""))?;
                (self.notify)();
            }
            if let (Some(log), Some(root), Some(turn_id)) =
                (&mut activity, thread.as_deref(), turn.as_deref())
            {
                log.codex(self, root, turn_id, method, p)?;
                for child in std::mem::take(&mut log.metadata_requests) {
                    let id = format!("agent-{child}");
                    write(
                        &mut pipe,
                        json!({"method":"thread/read","id":id,
                        "params":{"threadId":child,"includeTurns":false}}),
                    )
                    .await?;
                    agent_reads.insert(id, child);
                }
            }
            // Resolve only the matching thread's callback. Retire all
            // outstanding child callbacks when that child finishes or moves
            // to a different turn, even if the provider omits resolved.
            if !pending.is_empty() {
                let old = pending.len();
                pending.retain(|_, (request_id, target, t)| {
                    if method == "serverRequest/resolved"
                        && p["threadId"] == *target
                        && p["requestId"] == *request_id
                    {
                        return false;
                    }
                    thread.as_ref() == Some(target)
                        || activity
                            .as_ref()
                            .is_some_and(|a| a.requester(target, t).is_some())
                });
                if pending.len() != old {
                    if let Some(live) = self.live.lock().unwrap().get_mut(self.id) {
                        live.requests.retain(|r| pending.contains_key(&r.key));
                    }
                    if pending.is_empty() {
                        self.state("Running")?;
                    } else {
                        (self.notify)();
                    }
                }
            }
            if !ours {
                continue;
            }
            if turn.is_none()
                || p["turnId"].as_str().or_else(|| p["turn"]["id"].as_str()) != turn.as_deref()
            {
                continue;
            }
            match method {
                "item/agentMessage/delta" => {
                    if let Some(text) = p["delta"].as_str() {
                        self.delta(text);
                    }
                }
                "item/completed" => {
                    let item = &p["item"];
                    if !seen.insert(item["id"].as_str().ok_or("Missing item id")?.to_owned()) {
                        continue;
                    }
                    match item["type"].as_str() {
                        Some("contextCompaction") if !self.review => {
                            self.compacted()?;
                        }
                        Some("agentMessage") => {
                            let body = item["text"].as_str().ok_or("Empty response")?;
                            if !body.trim().is_empty() && item["phase"] != "commentary" {
                                answer = body.to_owned();
                            }
                            self.message(if self.review { "reviewer" } else { "assistant" }, body)?
                        }
                        Some("commandExecution") => {
                            // Never persist raw shell arguments, environment variables or command output.
                            let status = item["status"].as_str().unwrap_or("finished");
                            let exit = item["exitCode"]
                                .as_i64()
                                .map(|n| format!(" · exit {n}"))
                                .unwrap_or_default();
                            let duration = item["durationMs"]
                                .as_u64()
                                .map(|n| format!(" · {n} ms"))
                                .unwrap_or_default();
                            self.message(
                                "activity",
                                &format!("Command · {status}{exit}{duration}"),
                            )?
                        }
                        Some("fileChange") => {
                            let names = item["changes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|change| {
                                    Path::new(change["path"].as_str()?).file_name()?.to_str()
                                })
                                .take(8)
                                .collect::<Vec<_>>()
                                .join(", ");
                            let status = item["status"].as_str().unwrap_or("finished");
                            self.message("activity", &format!("File update · {status}  {names}"))?
                        }
                        _ => {}
                    }
                }
                "thread/tokenUsage/updated" => {
                    let n = p["tokenUsage"]["total"]["totalTokens"]
                        .as_i64()
                        .filter(|n| *n >= 0)
                        .ok_or("Invalid usage")?;
                    self.db(|d| {
                        if self.review {
                            let delta=(n-reviewer_tokens).max(0);
                            reviewer_tokens=reviewer_tokens.max(n);
                            d.0.execute("UPDATE tasks SET tokens=coalesce(tokens,0)+? WHERE id=?",params![delta,self.id])
                        }else{
                            let tx=d.0.unchecked_transaction()?;
                            crate::meter::codex(&tx,self.id,&p["tokenUsage"])?;
                            let changed=tx.execute("UPDATE tasks SET tokens=coalesce(tokens,0)+max(0,?1-builder_tokens),builder_tokens=max(builder_tokens,?1) WHERE id=?2",params![n,self.id])?;
                            tx.commit()?;
                            Ok(changed)
                        }
                    })?;
                    (self.notify)();
                    if let Some(log) = &activity {
                        log.check_spend(self)?;
                    }
                }
                "turn/completed" => {
                    return match p["turn"]["status"].as_str() {
                        Some("completed") if self.review && answer.is_empty() => {
                            Err("Review inconclusive. No final answer received.".into())
                        }
                        Some("completed") => {
                            self.finish_updates(&answer);
                            Ok("Finished")
                        }
                        Some("interrupted") => Ok("Interrupted"),
                        _ => Err(redact(
                            p["turn"]["error"]["message"]
                                .as_str()
                                .unwrap_or("The turn failed."),
                        )),
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_the_selected_sandbox_before_sending() {
        let path = Path::new("/task");
        let mut opts = json!({"cwd":path,"modelProvider":"openai","approvalPolicy":"never","approvalsReviewer":"user","sandbox":{"type":"workspaceWrite","networkAccess":false,"writableRoots":[]}});
        assert!(permissions_match(&opts, path, "auto"));
        assert!(!permissions_match(&opts, path, "supervised"));
        opts["sandbox"]["networkAccess"] = json!(true);
        assert!(!permissions_match(&opts, path, "auto"));
        opts["sandbox"] = json!({"type":"dangerFullAccess"});
        assert!(permissions_match(&opts, path, "dangerous"));
        for mode in ["supervised", "auto", "read-only", "unknown"] {
            assert!(!permissions_match(&opts, path, mode));
        }
    }

    #[test]
    fn read_only_requires_verified_extension_and_mcp_isolation() {
        let mut settings = json!({"features":{"plugins":false,"hooks":false,"apps":false},
            "mcp_servers":{"sample":{"command":"helper","env":{"SECRET":"do not forward"}}}});
        assert_eq!(
            restricted_config(&settings).unwrap(),
            json!({"mcp_servers":{"sample":{"enabled":false}}})
        );
        settings["features"]["hooks"] = json!(true);
        assert!(restricted_config(&settings).is_err());
        assert!(isolated_servers(
            &json!({"data":[{"runtimeStatus":"disabled"}]})
        ));
        for failure in [
            json!({}),
            json!({"data":[{}]}),
            json!({"data":[],"nextCursor":"more"}),
            json!({"data":[{"runtimeStatus":"notStarted"}]}),
            json!({"data":[{"runtimeStatus":"connected"}]}),
        ] {
            assert!(!isolated_servers(&failure));
        }
    }

    #[tokio::test]
    #[ignore = "Explicit account-only verification using the signed-in Codex CLI"]
    async fn live_limits() {
        let db = Mutex::new(Db::open(Path::new(":memory:")).unwrap());
        let binary = discover().unwrap();
        refresh_limits(&binary, &db).await.unwrap();
        let windows = db.lock().unwrap().quotas().unwrap();
        assert!(
            !windows.is_empty(),
            "The provider returned no current allowance windows"
        );
        for window in &windows {
            assert!(window["used"].as_u64().is_some_and(|n| n <= 100));
            assert!(window["reset"].as_u64().is_some_and(|n| n > 0));
        }
        println!(
            "Confirmed {} live windows with usage and future resets",
            windows.len()
        );
    }

    #[tokio::test]
    async fn approvals_route_once_and_partial_frames_survive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let db = Mutex::new(Db::open(&path.join("test.sqlite")).unwrap());
        db.lock()
            .unwrap()
            .0
            .execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        let live = Mutex::new(HashMap::new());
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qa/codex_fixture.py");
        let test = |id: &'static str| {
            let (tx, rx) = mpsc::unbounded_channel();
            live.lock().unwrap().insert(id.into(), Live::new(tx));
            db.lock()
                .unwrap()
                .prepare(id, "repo", "abc", id, 100)
                .unwrap();
            if matches!(id, "auto" | "dangerous") {
                db.lock()
                    .unwrap()
                    .0
                    .execute("UPDATE tasks SET mode_override=?1 WHERE id=?1", [id])
                    .unwrap();
            }
            if id == "decline" {
                db.lock()
                    .unwrap()
                    .0
                    .execute(
                        "UPDATE tasks SET source_session='external' WHERE id='decline'",
                        [],
                    )
                    .unwrap();
            }
            if id == "accept" {
                db.lock().unwrap().0.execute("UPDATE tasks SET model='test-model',effort='high',fast=1 WHERE id='accept'",[]).unwrap();
            }
            let s = Session {
                db: &db,
                live: &live,
                id,
                limits: (id == "accept").then(crate::agents::Limits::default),
                notify: &|| {},
                review: false,
            };
            let binary = &fixture;
            let cwd = &path;
            async move { s.run(binary, cwd, id, rx).await }
        };
        let answer = async {
            loop {
                if live
                    .lock()
                    .unwrap()
                    .values()
                    .filter(|s| s.requests.iter().any(|r| r.command != "echo stale"))
                    .count()
                    == 2
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            {
                let mut tasks = live.lock().unwrap();
                let child = tasks.get_mut("accept").unwrap();
                assert_eq!(child.requests.len(), 1);
                let request = child.requests.last().unwrap();
                assert_eq!(request.agent.as_deref(), Some("Ada"));
                let key = request.key.clone();
                child.answer(&key, true).unwrap();
                assert!(child.answer(&key, false).is_err());
            }
            while live.lock().unwrap()["accept"].requests.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let mut tasks = live.lock().unwrap();
            let key = tasks["accept"].requests[0].key.clone();
            assert!(tasks
                .get_mut("decline")
                .unwrap()
                .answer(&key, true)
                .is_err());
            for (id, child) in tasks.iter_mut() {
                let key = child.requests[0].key.clone();
                child.answer(&key, *id == "accept").unwrap();
                assert!(child.answer(&key, true).is_err());
            }
        };
        let (a, b, _) = timeout(Duration::from_secs(8), async {
            tokio::join!(test("accept"), test("decline"), answer)
        })
        .await
        .unwrap();
        assert_eq!(a.unwrap(), "Finished");
        assert_eq!(b.unwrap(), "Finished");
        let report = crate::agents::read(&db.lock().unwrap(), "accept")
            .unwrap()
            .unwrap();
        assert_eq!(report["agents"].as_array().unwrap().len(), 2);
        let child = &report["agents"][1];
        assert_eq!(child["name"], "Ada");
        assert_eq!(child["model"], "gpt-test");
        assert_eq!(child["events"], json!(["explorer", "Read · parser.rs"]));
        assert_eq!(child["result"], "Code checked");
        assert_eq!(child["status"], "Completed");
        for hidden in ["private-child", "unrelated", "do not persist"] {
            assert!(!report.to_string().contains(hidden));
        }
        assert_eq!(db.lock().unwrap().task("decline").unwrap().agent_count, 1);
        for id in ["accept", "decline"] {
            let d = db.lock().unwrap();
            assert_eq!(
                d.task(id).unwrap().tokens,
                Some(if id == "accept" { 24 } else { 15 })
            );
            assert_eq!(d.messages(id, None).unwrap()[0].body, id);
        }
        for mode in ["auto", "dangerous"] {
            assert_eq!(
                timeout(Duration::from_secs(5), test(mode))
                    .await
                    .unwrap()
                    .unwrap(),
                "Finished"
            );
            assert!(live.lock().unwrap()[mode].requests.is_empty());
        }
        assert!(test("malformed").await.is_err());
        db.lock()
            .unwrap()
            .0
            .execute(
                "UPDATE tasks SET mode_override='dangerous' WHERE id='accept'",
                [],
            )
            .unwrap();
        refresh_limits(&fixture, &db).await.unwrap();
        assert_eq!(db.lock().unwrap().resets().unwrap(), Some(2));
        let (tx, rx) = mpsc::unbounded_channel();
        live.lock().unwrap().get_mut("accept").unwrap().tx = tx;
        let session = Session {
            db: &db,
            live: &live,
            id: "accept",
            review: true,
            limits: None,
            notify: &|| {},
        };
        let outcome = timeout(
            Duration::from_secs(5),
            session.run(&fixture, &path, "decline", rx),
        )
        .await
        .unwrap();
        assert_eq!(outcome.unwrap(), "Finished");
        let d = db.lock().unwrap();
        let t = d.task("accept").unwrap();
        assert_eq!(t.thread.as_deref(), Some("thread"));
        assert_eq!(t.tokens, Some(39));
        assert_eq!(d.messages("accept", None).unwrap()[0].role, "reviewer");
        assert_eq!(d.quotas().unwrap().len(), 2);
    }
}
