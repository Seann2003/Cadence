//! Cursor Agent Client Protocol v1. Session load replays prior notifications
//! before its response. Only consume public text after the new prompt.
use super::{
    rpc::{self, Launch, Rpc},
    Bundle, Harness, Install, Turn,
};
use crate::{
    models::Model,
    provider::{safe_target, Input},
    Result,
};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

static PACKAGE: Bundle = Bundle {
    version: "2026.12.15-99da7c2",
    url:
        "https://downloads.cursor.com/lab/2026.12.15-99da7c2/darwin/arm64/agent-cli-package.tar.gz",
    archive_hash: "d2b3a158776ff32817672cce28e516bf9a0d0e589c7ee37e93ff5c7cf6f1a9dd",
    tree_hash: "be9fa6c7299ba835ed02ff09ee52facddb16ed33d66be05d86b9f45ed4f2a0c6",
    directory: "dist-package",
    executable: "node",
    recheck: tokio::sync::Notify::const_new(),
};
const ID: &str = "cursor";
const SIGN_IN: &str = "Sign in by launching Cadence with CURSOR_API_KEY set. Saved Cursor logins are unavailable in the sandbox.";
pub const HARNESS:Harness=Harness{
    id:ID,name:"Cursor",install:Install::Pinned(&PACKAGE),
    run:|t|Box::pin(run(t)),catalog:|b|Box::pin(catalog(b)),quota:None,
    modes:&["read-only","auto"],helpers:false,summaries:false,metered:false,file_approvals:false,needs_grant:false,
    notice:"Cursor Agent requires CURSOR_API_KEY. Shell disabled. Cursor account privacy settings and network traffic apply. No usage limits.",
};

static API_KEY: std::sync::OnceLock<std::ffi::OsString> = std::sync::OnceLock::new();

pub(super) fn isolate_credentials() {
    if let Some(key) = std::env::var_os("CURSOR_API_KEY") {
        // Called at the beginning of main, before starting any threads.
        std::env::remove_var("CURSOR_API_KEY");
        if !key.is_empty() {
            let _ = API_KEY.set(key);
        }
    }
}

async fn launch(bin: &Path, cwd: &Path, home: Option<PathBuf>, write: bool) -> Result<Launch> {
    let key = API_KEY.get().ok_or(SIGN_IN)?;
    let mut env = Launch::new(&PACKAGE, bin, cwd, home, write, &[]).await?;
    env.command
        .arg("--disable-sigusr1")
        .arg(bin.with_file_name("index.js"))
        .arg("acp")
        // Saved macOS logins require a security subprocess, blocked by the sandbox.
        .env("AGENT_CLI_CREDENTIAL_STORE", "memory")
        .env("CURSOR_API_KEY", key)
        .env("CURSOR_CONFIG_DIR", env.home.join("config"))
        .env("CURSOR_AGENT_DISABLE_DEBUG_LOG", "1")
        .env("DO_NOT_TRACK", "1");
    Ok(env)
}
fn parse_models(v: &Value) -> Result<Vec<Model>> {
    let mut models: Vec<Model> = vec![];
    for m in v["availableModels"]
        .as_array()
        .ok_or("Cursor returned no model catalog.")?
        .iter()
        .take(500)
    {
        let Some(id) = m["modelId"].as_str().filter(|s| {
            !s.is_empty()
                && s.len() <= 256
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-./:[],=".contains(&c))
        }) else {
            continue;
        };
        if models.iter().any(|m| m.id() == id) {
            continue;
        }
        let label = m["name"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 160 && !s.chars().any(char::is_control))
            .unwrap_or(id);
        models.push(Model::new(id, label, v["currentModelId"] == id))
    }
    if models.is_empty() {
        return Err("No Cursor models available. Check CURSOR_API_KEY.".into());
    }
    Ok(models)
}
async fn response(io: &mut Rpc, id: u32, session: Option<&str>) -> Result<Value> {
    loop {
        let v = io.next().await?;
        if v["method"] == "session/update" && v.get("id").is_none() {
            if session.is_some_and(|s| v["params"]["sessionId"] != s) {
                return Err("Unexpected Cursor session.".into());
            }
            continue;
        }
        if v["id"] != id || v.get("method").is_some() {
            return Err("Unexpected Cursor startup response.".into());
        }
        if v["error"]["code"] == -32000 {
            return Err(SIGN_IN.into());
        }
        if !v["result"].is_object() || v.get("error").is_some() {
            return Err(
                "Cursor rejected the session or selected model. Check CURSOR_API_KEY and refresh models."
                    .into(),
            );
        }
        return Ok(v["result"].clone());
    }
}
pub(super) async fn open(io: &mut Rpc, cwd: &Path, prior: Option<&str>) -> Result<(String, Value)> {
    io.request(json!(1),"initialize",json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"Cadence","version":env!("CARGO_PKG_VERSION")}})).await?;
    let v = response(io, 1, None).await?;
    if v["protocolVersion"] != 1 || v["agentCapabilities"]["loadSession"] != true {
        return Err("Unsupported Cursor ACP version.".into());
    }
    let mut params = json!({"cwd":cwd,"mcpServers":[]});
    let method = if let Some(id) = prior {
        params["sessionId"] = json!(id);
        "session/load"
    } else {
        "session/new"
    };
    io.request(json!(2), method, params).await?;
    let data = response(io, 2, prior).await?;
    let sid = prior
        .or_else(|| data["sessionId"].as_str())
        .ok_or("Missing Cursor session.")?;
    if Uuid::parse_str(sid).is_err() || data.get("sessionId").is_some_and(|v| v != sid) {
        return Err("Mismatched Cursor session.".into());
    }
    Ok((sid.to_owned(), data))
}
async fn catalog(bin: &Path) -> Result<Vec<Model>> {
    let dir = tempfile::tempdir().map_err(crate::err)?;
    let cwd = dir.path().canonicalize().map_err(crate::err)?;
    let mut env = launch(bin, &cwd, None, false).await?;
    let mut io = Rpc::spawn(&mut env.command)?;
    let result = tokio::time::timeout(Duration::from_secs(45), open(&mut io, &cwd, None)).await;
    io.close().await;
    let (_, data) = result.map_err(|_| "Cursor model discovery timed out.")??;
    parse_models(&data["models"])
}
async fn run(mut t: Turn<'_>) -> Result<&'static str> {
    let task = rpc::validate(&t, ID)?;
    let write = !t.session.review && task.mode == "auto";
    let home = rpc::session_home(&t)?;
    let mut env = launch(t.binary, t.cwd, home, write).await?;
    let mut io = Rpc::spawn(&mut env.command)?;
    let result = async {
        io.register(t.session)?;
        let cwd = t.cwd;
        let prior = if t.session.review {
            None
        } else {
            task.thread.as_deref()
        };
        let model = task.model.as_deref().filter(|_| task.provider == ID);
        let Some(sid) = rpc::startup(&mut t, prepare(&mut io, cwd, prior, model, write)).await?
        else {
            return Ok("Stopped");
        };
        prompt(&mut io, &mut t, &sid, write).await
    }
    .await;
    io.close().await;
    result
}
pub(super) async fn prepare(
    io: &mut Rpc,
    cwd: &Path,
    prior: Option<&str>,
    model: Option<&str>,
    write: bool,
) -> Result<String> {
    let (sid, data) = open(io, cwd, prior).await?;
    let mode = if write { "agent" } else { "ask" };
    if !data["modes"]["availableModes"]
        .as_array()
        .is_some_and(|m| m.iter().any(|v| v["id"] == mode))
    {
        return Err("Cursor does not offer the requested mode.".into());
    }
    io.request(
        json!(3),
        "session/set_mode",
        json!({"sessionId":sid,"modeId":mode}),
    )
    .await?;
    response(io, 3, Some(&sid)).await?;
    if let Some(model) = model {
        if !parse_models(&data["models"])?
            .iter()
            .any(|m| m.id() == model)
        {
            return Err("Cursor model unavailable. Refresh the model list.".into());
        }
        io.request(
            json!(4),
            "session/set_config_option",
            json!({"sessionId":sid,"configId":"model","value":model}),
        )
        .await?;
        let result = response(io, 4, Some(&sid)).await?;
        if !result["configOptions"].as_array().is_some_and(|rows| {
            rows.iter()
                .any(|v| v["id"] == "model" && v["currentValue"] == model)
        }) {
            return Err("Cursor did not confirm the selected model.".into());
        }
    }
    Ok(sid)
}
pub(super) async fn prompt(
    io: &mut Rpc,
    t: &mut Turn<'_>,
    sid: &str,
    write: bool,
) -> Result<&'static str> {
    rpc::ready(t, sid, false)?;
    io.request(
        json!(5),
        "session/prompt",
        json!({"sessionId":sid,"prompt":[{"type":"text","text":t.prompt}]}),
    )
    .await?;
    let mut answer = String::new();
    let mut seen = std::collections::HashSet::new();
    loop {
        let v = tokio::select! {
            biased;
            input=t.input.recv()=>{
                if matches!(input,None|Some(Input::Stop)){let _=io.send(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":sid}})).await;}
                return rpc::stopped(input)
            }
            msg=io.next()=>msg?,
        };
        if v.get("method").is_none() {
            if v["id"] != 5 || v["result"]["stopReason"] != "end_turn" || v.get("error").is_some() {
                return Err("Cursor did not complete the requested turn.".into());
            }
            return rpc::finish(t.session, &answer);
        }
        let params = &v["params"];
        if params["sessionId"] != sid {
            return Err("Mismatched Cursor session.".into());
        }
        match v["method"].as_str() {
            Some("session/update") if v.get("id").is_none() => {
                let u = &params["update"];
                match u["sessionUpdate"].as_str() {
                    Some("agent_message_chunk") if u["content"]["type"] == "text" => rpc::append(
                        t.session,
                        &mut answer,
                        u["content"]["text"]
                            .as_str()
                            .ok_or("Malformed Cursor text.")?,
                    )?,
                    Some("tool_call") => {
                        t.session.message("activity", "Cursor · Tool requested")?
                    }
                    Some("current_mode_update") if !write && u["currentModeId"] != "ask" => {
                        return Err("Cursor changed its permission mode.".into())
                    }
                    _ => {}
                }
            }
            Some("session/request_permission") => {
                let id = &v["id"];
                if !(id.is_string() || id.is_number()) || !seen.insert(id.to_string()) {
                    return Err("Invalid Cursor permission request.".into());
                }
                let edit = write && permitted_edit(t.cwd, params);
                let outcome = if edit {
                    json!({"outcome":"selected","optionId":"allow-once"})
                } else {
                    json!({"outcome":"cancelled"})
                };
                io.reply(id, json!({"outcome":outcome})).await?;
                t.session.message(
                    "activity",
                    if edit {
                        "Cursor · Allowed workspace edit"
                    } else {
                        "Cursor · Denied additional access"
                    },
                )?;
            }
            _ => return Err("Unsupported Cursor request.".into()),
        }
    }
}

fn permitted_edit(cwd: &Path, params: &Value) -> bool {
    let call = &params["toolCall"];
    call["kind"] == "edit"
        && params["options"].as_array().is_some_and(|opts| {
            opts.iter()
                .any(|o| o["kind"] == "allow_once" && o["optionId"] == "allow-once")
        })
        && call["content"].as_array().is_some_and(|changes| {
            !changes.is_empty()
                && changes.iter().all(|change| {
                    change["type"] == "diff"
                        && change["newText"].is_string()
                        && change["path"].as_str().is_some_and(|path| {
                            safe_target(cwd, &json!({"file_path":cwd.join(path)}))
                        })
                })
        })
}
