//! Bounded JSON-RPC over a private process group. Approval and lifecycle
//! decisions stay with the supervisor, independent of the transport dialect.
use super::{Bundle, Turn};
use crate::{
    err,
    provider::{self, Input, Session},
    recovery, Result,
};
use serde_json::{json, Value};
use std::future::Future;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::BufReader,
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

pub struct Launch {
    pub command: Command,
    pub home: PathBuf,
    _temp: tempfile::TempDir,
}
impl Launch {
    pub async fn new(
        pkg: &'static Bundle,
        bin: &Path,
        cwd: &Path,
        home: Option<PathBuf>,
        write: bool,
        extra: &[&Path],
    ) -> Result<Self> {
        let binary = bin.to_owned();
        let checked = tauri::async_runtime::spawn_blocking(move || pkg.check(&binary))
            .await
            .map_err(err)?;
        if checked.is_err() {
            pkg.recheck.notify_one()
        }
        checked?;
        let temp = tempfile::tempdir().map_err(err)?;
        let tmp = temp.path().canonicalize().map_err(err)?;
        let home = home.unwrap_or_else(|| tmp.clone());
        fs::create_dir_all(&home).map_err(err)?;
        if home.canonicalize().map_err(err)? != home {
            return Err("Invalid agent data directory.".into());
        }
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).map_err(err)?;
        // A macOS kernel policy also applies to operations for which a CLI
        // never requests approval. No shell, updater, MCP server or hook child.
        let profile = profile(bin, cwd, &home, write, extra, &tmp)?;
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command
            .env_clear()
            .current_dir(cwd)
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("TMPDIR", &tmp)
            .env("LANG", "en_US.UTF-8")
            .args(["-p", &profile])
            .arg(bin);
        Ok(Self {
            command,
            home,
            _temp: temp,
        })
    }
    pub fn temp(&self) -> &Path {
        self._temp.path()
    }
}

pub struct Rpc {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    bytes: Vec<u8>,
}
impl Rpc {
    pub fn spawn(cmd: &mut Command) -> Result<Self> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(err)?;
        Ok(Self {
            stdin: child.stdin.take().unwrap(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            bytes: vec![],
            child,
        })
    }
    pub fn register(&self, s: &Session<'_>) -> Result<()> {
        recovery::register(
            &s.db.lock().unwrap(),
            s.id,
            self.child.id().ok_or("Agent exited.")?,
        )
    }
    pub async fn send(&mut self, msg: Value) -> Result<()> {
        provider::write(&mut self.stdin, msg).await
    }
    pub async fn next(&mut self) -> Result<Value> {
        let v = provider::frame(&mut self.stdout, &mut self.bytes).await?;
        self.bytes.clear();
        if v["jsonrpc"] != "2.0" {
            return Err("Invalid agent protocol.".into());
        }
        Ok(v)
    }
    pub async fn request(&mut self, id: Value, method: &str, params: Value) -> Result<()> {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await
    }
    pub async fn reply(&mut self, id: &Value, result: Value) -> Result<()> {
        self.send(json!({"jsonrpc":"2.0","id":id,"result":result}))
            .await
    }
    pub async fn close(mut self) {
        drop(self.stdin);
        if timeout(Duration::from_millis(350), self.child.wait())
            .await
            .is_err()
        {
            if let Some(pid) = self.child.id() {
                unsafe {
                    libc::kill(-(pid as i32), libc::SIGTERM);
                }
            }
            if timeout(Duration::from_secs(2), self.child.wait())
                .await
                .is_err()
            {
                let _ = self.child.kill().await;
            }
        }
    }
}
pub fn ready(turn: &Turn<'_>, session_id: &str, steering: bool) -> Result<()> {
    let s = turn.session;
    if !s.review {
        let changed = s.db(|db| {
            db.0.execute(
                "UPDATE tasks SET thread=?1 WHERE id=?2 AND (thread IS NULL OR thread=?1)",
                [session_id, s.id],
            )
        })?;
        if changed != 1 {
            return Err("Agent session changed.".into());
        }
    }
    s.turn_ready(steering)
}
pub fn append(s: &Session<'_>, answer: &mut String, text: &str) -> Result<()> {
    if answer.len() + text.len() > 1024 * 1024 {
        return Err("Agent answer exceeded 1 MiB.".into());
    }
    answer.push_str(text);
    s.delta(text);
    Ok(())
}
pub fn finish(s: &Session<'_>, answer: &str) -> Result<&'static str> {
    if answer.trim().is_empty() {
        return Err("The agent returned no final text.".into());
    }
    s.message(if s.review { "reviewer" } else { "assistant" }, answer)?;
    s.finish_updates(answer);
    Ok("Finished")
}
pub async fn startup<T>(
    turn: &mut Turn<'_>,
    init: impl Future<Output = Result<T>>,
) -> Result<Option<T>> {
    tokio::select! {
        biased;
        _=turn.input.recv()=>Ok(None),
        result=timeout(Duration::from_secs(60),init)=>result.map_err(|_|"Agent startup timed out.")?.map(Some)
    }
}
pub fn validate(t: &Turn<'_>, id: &str) -> Result<crate::store::Task> {
    let task = t.session.db(|d| d.task(t.session.id))?;
    if t.prompt.trim_start().starts_with('/') {
        return Err("Start with a message. Native slash commands are disabled.".into());
    }
    if !t.session.review && (task.source_session.is_some() || task.provider != id) {
        return Err("Unsupported session source.".into());
    }
    if task.provider == id && (task.fast || task.effort.is_some()) {
        return Err("Refresh the model selection.".into());
    }
    Ok(task)
}
pub fn stopped(input: Option<Input>) -> Result<&'static str> {
    match input {
        None | Some(Input::Stop) => Ok("Stopped"),
        _ => Err("Unexpected agent input.".into()),
    }
}

pub fn session_home(t: &Turn<'_>) -> Result<Option<PathBuf>> {
    if t.session.review {
        return Ok(None);
    }
    let id = uuid::Uuid::parse_str(t.session.id).map_err(|_| "Invalid task ID.")?;
    Ok(Some(
        t.binary
            .parent()
            .and_then(Path::parent)
            .ok_or("Invalid package.")?
            .join("sessions")
            .join(id.to_string()),
    ))
}

fn profile(
    bin: &Path,
    cwd: &Path,
    home: &Path,
    write: bool,
    extra: &[&Path],
    tmp: &Path,
) -> Result<String> {
    let mut profile=String::from("(version 1)(allow default)(deny process-fork)(deny file-write*)(deny file-read-data (subpath \"/Users\") (subpath \"/private/tmp\") (subpath \"/Volumes\"))");
    let mut allow = |path: &Path, writable: bool| -> Result<()> {
        let value = serde_json::to_string(path.to_str().ok_or("Unsupported workspace path.")?)
            .map_err(err)?;
        profile.push_str(&format!(
            "(allow file-read-data {} (subpath {value}))",
            if writable { "file-write*" } else { "" }
        ));
        Ok(())
    };
    allow(bin.parent().ok_or("Invalid package.")?, false)?;
    allow(home, true)?;
    allow(tmp, true)?;
    for path in extra {
        allow(path, true)?;
    }
    allow(cwd, write)?;
    // Project configuration cannot supply hooks, servers or credentials.
    for dir in [".cursor", ".kimi", ".claude", ".codex"] {
        let target = serde_json::to_string(&cwd.join(dir)).map_err(err)?;
        profile.push_str(&format!(
            "(deny file-read-data file-write* (subpath {target}))"
        ));
    }
    profile.push_str("(allow file-write* (literal \"/dev/null\"))(deny file-write* (regex #\"/[.]([Gg][Ii][Tt]|[Ss][Ss][Hh])(/|$)\"))");
    Ok(profile)
}
#[test]
fn workspace_policy_blocks_ungranted_writes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = root.join("home");
    let cwd = root.join("project");
    fs::create_dir(&home).unwrap();
    fs::create_dir(&cwd).unwrap();
    fs::create_dir(cwd.join(".git")).unwrap();
    for (write, path, expected) in [
        (false, cwd.join("file"), false),
        (true, cwd.join("file"), true),
        (true, root.join("other"), false),
        (true, cwd.join(".git/config"), false),
    ] {
        let policy = profile(Path::new("/usr/bin/touch"), &cwd, &home, write, &[], &home).unwrap();
        let status = std::process::Command::new("/usr/bin/sandbox-exec")
            .args(["-p", &policy, "/usr/bin/touch"])
            .arg(path)
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.success(), expected)
    }
}
