//! Kimi Wire 1.10. Keep built-in tools empty. All file operations go
//! through the host, including on resume, so CLI defaults cannot widen access.
use super::{
    rpc::{self, Launch, Rpc},
    Bundle, Harness, Install, Turn,
};
use crate::{
    err,
    models::{identifier, Model},
    provider::{safe_target, Approval, Input},
    store::redact,
    Result,
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

static PACKAGE:Bundle=Bundle{
    version:"1.52.0",url:"https://github.com/MoonshotAI/kimi-cli/releases/download/1.52.0/kimi-1.52.0-aarch64-apple-darwin-onedir.tar.gz",
    archive_hash:"1d87d0c6d39e30593e44571ce6f78b20345735e6e836c1b175283ddabf5b9028",
    tree_hash:"c1c09471bfc6b80e5aae372196a810080de183e94311cb2c5dc3e8b5addba5d3",
    directory:"kimi",executable:"kimi",recheck:tokio::sync::Notify::const_new(),
};
const ID: &str = "kimi";
pub const HARNESS:Harness=Harness{
    setup: super::setup::Setup {
        terminal: |dir| super::setup::executable(&dir.join("kimi")),
        credentials: || Box::pin(async {Ok(if configuration().is_ok() {super::setup::Account::Login} else {super::setup::Account::NeedsModels})}),
        login: super::setup::Login::Terminal("login"),
    },
    id:ID,name:"Kimi",install:Install::Pinned(&PACKAGE),
    run:|t|Box::pin(run(t)),catalog:|_|Box::pin(async{Ok(configuration()?.1)}),quota:None,
    modes:&["read-only","supervised","auto"],helpers:false,summaries:false,metered:true,file_approvals:true,needs_grant:false,
    notice:"Kimi Code uses your kimi login and the Kimi Code endpoint. Telemetry disabled. File tools only.",
};
const LOGIN: &str = "Run kimi login in Terminal to configure Kimi Code, then refresh models.";
fn share() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("HOME").ok_or(LOGIN)?).join(".kimi"))
}
fn configuration() -> Result<(Value, Vec<Model>)> {
    let dir = share()?;
    let file = dir.join("config.toml");
    if !dir.join("credentials/kimi-code.json").is_file()
        || !file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024)
    {
        return Err(LOGIN.into());
    }
    let text = fs::read_to_string(file).map_err(|_| LOGIN)?;
    let config: Value = toml::from_str(&text).map_err(|_| LOGIN)?;
    sanitized(&config)
}
pub(super) fn sanitized(config: &Value) -> Result<(Value, Vec<Model>)> {
    let mut models = vec![];
    let mut out = json!({"telemetry":false,"default_yolo":false,"models":{},
        "providers":{"cadence":{"type":"kimi","base_url":"https://api.kimi.com/coding/v1","api_key":"","oauth":{"storage":"file","key":"oauth/kimi-code"}}}});
    for (key, m) in config["models"].as_object().ok_or(LOGIN)? {
        let Some(id) = m["model"].as_str().filter(|s| identifier(s)) else {
            continue;
        };
        if m["provider"] != "managed:kimi-code" || key != &format!("kimi-code/{id}") {
            continue;
        }
        let Some(size) = m["max_context_size"]
            .as_u64()
            .filter(|n| (1..=10_000_000).contains(n))
        else {
            continue;
        };
        let preferred = config["default_model"] == *key;
        if preferred {
            out["default_model"] = json!(id)
        }
        out["models"][id] = json!({"provider":"cadence","model":id,"max_context_size":size});
        models.push(Model::new(id, id, preferred));
    }
    if models.is_empty() {
        return Err(LOGIN.into());
    }
    if out["default_model"].is_null() {
        out["default_model"] = json!(models[0].id())
    }
    Ok((out, models))
}

fn tools(review: bool, writable: bool) -> Vec<Value> {
    if review {
        return vec![];
    }
    let mut tools = vec![];
    for (name,desc) in [("List","List entries in a relative directory. Use . for the root."),("Read","Read a relative UTF-8 text file."),("Write","Replace or create a relative text file. Supply the entire new content. Parent directory must exist.")]{
        if name=="Write" && !writable{continue}
        let mut args=json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false});
        if name=="Write"{args["properties"]["content"]=json!({"type":"string"});args["required"]=json!(["path","content"])}
        tools.push(json!({"name":name,"description":desc,"parameters":args}));
    }
    tools
}
fn check_resume(home: &Path, sid: &str, cwd: &Path) -> Result<()> {
    let missing =
        "Kimi session missing or workspace changed. Clear the session or start a new chat.";
    let meta: Value =
        serde_json::from_slice(&fs::read(home.join("kimi.json")).map_err(|_| missing)?)
            .map_err(|_| missing)?;
    if !meta["work_dirs"]
        .as_array()
        .is_some_and(|rows| rows.len() == 1 && rows[0]["path"] == json!(cwd))
    {
        return Err(missing.into());
    }
    let found = fs::read_dir(home.join("sessions"))
        .map_err(|_| missing)?
        .take(32)
        .flatten()
        .any(|d| {
            d.path()
                .join(sid)
                .join("context.jsonl")
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
        });
    if !found {
        return Err(missing.into());
    }
    Ok(())
}
async fn run(mut t: Turn<'_>) -> Result<&'static str> {
    let task = rpc::validate(&t, ID)?;
    let (mut config, models) = configuration()?;
    if let Some(id) = task.model.as_ref().filter(|_| task.provider == ID) {
        if !models.iter().any(|m| m.id() == id) {
            return Err("Kimi model unavailable. Refresh models.".into());
        }
        config["default_model"] = json!(id);
    }
    let prior = task.thread.filter(|_| !t.session.review);
    let sid = prior.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    Uuid::parse_str(&sid).map_err(|_| "Invalid Kimi session.")?;
    let credentials = share()?
        .join("credentials")
        .canonicalize()
        .map_err(|_| LOGIN)?;
    let mut env = Launch::new(
        &PACKAGE,
        t.binary,
        t.cwd,
        rpc::session_home(&t)?,
        false,
        &[&credentials],
    )
    .await?;
    if prior.is_some() {
        check_resume(&env.home, &sid, t.cwd)?
    }
    let link = env.home.join("credentials");
    if !link.exists() {
        std::os::unix::fs::symlink(&credentials, &link).map_err(err)?
    }
    if link.canonicalize().map_err(err)? != credentials {
        return Err("Kimi credentials changed.".into());
    }
    let cfg = env.temp().join("config.json");
    let agent = env.temp().join("agent.yaml");
    fs::write(&cfg, config.to_string()).map_err(err)?;
    fs::write(
        &agent,
        "version: 1\nagent:\n  name: Cadence\n  system_prompt_path: ./system.md\n  tools: []\n",
    )
    .map_err(err)?;
    fs::write(env.temp().join("system.md"),"You are a coding assistant in Cadence. Use only the supplied tools. Report unsupported actions honestly.").map_err(err)?;
    env.command
        .env("KIMI_SHARE_DIR", &env.home)
        .env("KIMI_DISABLE_TELEMETRY", "1")
        .args(["--wire", "--session", &sid, "--config-file"])
        .arg(cfg)
        .arg("--agent-file")
        .arg(agent);
    let mut io = Rpc::spawn(&mut env.command)?;
    let result = async {
        io.register(t.session)?;
        protocol(&mut io, &mut t, &sid, &task.mode).await
    }
    .await;
    io.close().await;
    result
}

pub(super) async fn initialize(io: &mut Rpc, tools: Vec<Value>) -> Result<()> {
    io.request(
        json!("start"),
        "initialize",
        json!({"protocol_version":"1.10","client":{"name":"Cadence"},"external_tools":tools}),
    )
    .await?;
    let msg = io.next().await?;
    let data = &msg["result"];
    let accepted = data["external_tools"]["accepted"].as_array();
    if msg["id"] != "start"
        || msg.get("error").is_some()
        || data["protocol_version"] != "1.10"
        || data["server"]["version"] != PACKAGE.version
        || data["hooks"]["configured"] != json!({})
        || tools
            .iter()
            .any(|tool| !accepted.is_some_and(|names| names.contains(&tool["name"])))
    {
        return Err("Kimi did not confirm its version and tools.".into());
    }
    Ok(())
}
pub(super) async fn protocol(
    io: &mut Rpc,
    t: &mut Turn<'_>,
    sid: &str,
    mode: &str,
) -> Result<&'static str> {
    let writable = !t.session.review && matches!(mode, "auto" | "supervised");
    let allowed = tools(t.session.review, writable);
    if rpc::startup(t, initialize(io, allowed.clone()))
        .await?
        .is_none()
    {
        return Ok("Stopped");
    }
    rpc::ready(t, sid, true)?;
    io.request(json!("turn"), "prompt", json!({"user_input":t.prompt}))
        .await?;
    let mut answer = String::new();
    let mut seen = HashSet::new();
    let mut steering = None::<String>;
    let mut step = false;
    loop {
        let v = tokio::select! {
            biased;
            input=t.input.recv()=>match input{
                Some(Input::Steer(ticket,text)) if steering.is_none() && !t.session.review=>{
                    io.request(json!(ticket),"steer",json!({"user_input":text})).await?;
                    steering=Some(ticket);
                    continue
                }
                other=>{let _=io.request(json!("cancel"),"cancel",json!({})).await;return rpc::stopped(other)}
            },
            msg=io.next()=>msg?,
        };
        let params = &v["params"];
        let payload = &params["payload"];
        match v["method"].as_str() {
            Some("event") => match params["type"].as_str() {
                Some("StepBegin") => step = true,
                Some("ContentPart") if payload["type"] == "text" => rpc::append(
                    t.session,
                    &mut answer,
                    payload["text"].as_str().ok_or("Invalid Kimi text.")?,
                )?,
                Some("StatusUpdate") if !payload["token_usage"].is_null() => {
                    if !step {
                        return Err("Unexpected Kimi step usage.".into());
                    }
                    usage(t, payload)?;
                    step = false;
                }
                Some("CompactionEnd") if !t.session.review => t.session.compacted()?,
                Some("SubagentEvent") => {
                    return Err("Kimi attempted unsupported delegation.".into())
                }
                _ => {}
            },
            Some("request") => {
                let id = v["id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 256)
                    .ok_or("Invalid Kimi request.")?;
                if !seen.insert(id.to_owned())
                    || params["type"] != "ToolCallRequest"
                    || !allowed.iter().any(|a| a["name"] == payload["name"])
                {
                    return Err("Unsupported or duplicate Kimi request.".into());
                }
                if payload["id"] != id {
                    return Err("Mismatched Kimi tool call.".into());
                }
                let Some(mut result) = tool(t, payload, mode == "auto").await? else {
                    return Ok("Stopped");
                };
                result["display"] = json!([]);
                result["extras"] = Value::Null;
                io.reply(
                    &v["id"],
                    json!({"tool_call_id":payload["id"],"return_value":result}),
                )
                .await?;
            }
            None if steering.as_ref().is_some_and(|key| v["id"] == *key) => {
                t.session.receipt(
                    &steering.take().unwrap(),
                    if v["result"]["status"] == "steered" {
                        "accepted"
                    } else {
                        "rejected"
                    },
                )?;
            }
            None if v["id"] == "turn"
                && v["result"]["status"] == "finished"
                && v.get("error").is_none() =>
            {
                return rpc::finish(t.session, &answer)
            }
            _ => {
                return Err("Kimi could not complete the turn. Check your login and usage.".into())
            }
        }
    }
}

fn usage(t: &Turn<'_>, p: &Value) -> Result<()> {
    let tokens = [
        "input_other",
        "output",
        "input_cache_read",
        "input_cache_creation",
    ]
    .iter()
    .try_fold(0i64, |total, k| {
        let n = p["token_usage"][k].as_i64().filter(|n| *n >= 0)?;
        total.checked_add(n)
    })
    .ok_or("Invalid Kimi usage.")?;
    let s = t.session;
    s.db(|db| {
        let tx = db.0.unchecked_transaction()?;
        tx.execute(
            "UPDATE tasks SET tokens=coalesce(tokens,0)+? WHERE id=?",
            rusqlite::params![tokens, s.id],
        )?;
        if !s.review {
            crate::meter::context(
                &tx,
                s.id,
                p["context_tokens"].as_i64(),
                &p["max_context_tokens"],
            )?;
        }
        tx.commit()
    })?;
    (s.notify)();
    Ok(())
}

async fn tool(t: &mut Turn<'_>, payload: &Value, auto: bool) -> Result<Option<Value>> {
    let name = payload["name"].as_str().ok_or("Missing tool name.")?;
    let args: Value = serde_json::from_str(
        payload["arguments"]
            .as_str()
            .ok_or("Missing tool arguments.")?,
    )
    .map_err(|_| "Invalid tool arguments.")?;
    let rel = args["path"].as_str().ok_or("Missing file path.")?;
    if Path::new(rel).is_absolute() {
        return Ok(Some(
            json!({"is_error":true,"output":"","message":"Relative paths only."}),
        ));
    }
    let path = t.cwd.join(rel);
    let safe = || safe_target(t.cwd, &json!({"file_path":path}));
    let denied =
        || Some(json!({"is_error":true,"output":"","message":"Operation denied or unavailable."}));
    if !((name == "List" && rel == ".") || safe()) {
        return Ok(denied());
    }
    let s = t.session;
    s.message("activity", &format!("Kimi · {name}"))?;
    let result = match name {
        "List" => fs::read_dir(&path).ok().map(|d| {
            d.take(500)
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect::<Vec<_>>()
                .join("\n")
        }),
        "Read" => path
            .metadata()
            .ok()
            .filter(|m| m.is_file() && m.len() <= 100_000)
            .and_then(|_| fs::read_to_string(&path).ok()),
        "Write" => {
            let content = args["content"].as_str().ok_or("Missing file contents.")?;
            let command = format!("Write {rel}\n{content}");
            if command.len() > 32768
                || redact(&command) != command
                || command
                    .chars()
                    .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
            {
                return Ok(denied());
            }
            let before = match fs::metadata(&path) {
                Ok(m) if m.is_file() && m.len() <= 100_000 => Some(fs::read(&path).map_err(err)?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                _ => return Ok(denied()),
            };
            if !auto {
                let key = Uuid::new_v4().to_string();
                let approval = Approval {
                    agent: None,
                    key: key.clone(),
                    command,
                    reason: "Replace the entire file with these contents.".into(),
                    cwd: t.cwd.display().to_string(),
                };
                s.live
                    .lock()
                    .unwrap()
                    .get_mut(s.id)
                    .ok_or("Task closed.")?
                    .requests
                    .push(approval);
                s.state("Approval")?;
                let allow = match t.input.recv().await {
                    Some(Input::Reply(k, v)) if k == key => v,
                    Some(Input::Stop) | None => return Ok(None),
                    _ => return Err("Unexpected Kimi approval.".into()),
                };
                s.state("Running")?;
                if !allow {
                    s.message("activity", "Kimi · File change denied")?;
                    return Ok(denied());
                }
            }
            if !safe()
                || before.as_ref().is_some_and(|old| {
                    path.metadata()
                        .map_or(true, |m| m.len() != old.len() as u64)
                        || fs::read(&path).as_ref().ok() != Some(old)
                })
            {
                return Ok(denied());
            }
            let mut tmp =
                tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing directory.")?)
                    .map_err(err)?;
            if let Ok(m) = path.metadata() {
                tmp.as_file()
                    .set_permissions(m.permissions())
                    .map_err(err)?
            }
            tmp.write_all(content.as_bytes()).map_err(err)?;
            if before.is_none() {
                tmp.persist_noclobber(&path).map_err(err)?;
            } else {
                tmp.persist(&path).map_err(err)?;
            }
            s.message("activity", "Kimi · File written")?;
            Some("File written.".to_owned())
        }
        _ => None,
    };
    Ok(match result {
        Some(text) => Some(json!({"is_error":false,"output":redact(&text),"message":""})),
        None => denied(),
    })
}
