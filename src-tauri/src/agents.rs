// A bounded view of the latest turn. Provider identifiers are used only to
// route events inside this session and never go to SQLite or the WebView.
use crate::{provider::Session, store::redact, Result, Shared};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use tauri::State;

#[tauri::command]
pub fn agent_activity(state: State<Shared>, id: String) -> Result<Option<Value>> {
    read(&state.db.lock().unwrap(), &id)
}

pub fn read(db: &crate::store::Db, id: &str) -> Result<Option<Value>> {
    db.0.query_row("SELECT body FROM agent_activity WHERE task=?", [id], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .map_err(crate::err)?
    .map(|body| serde_json::from_str(&body).map_err(crate::err))
    .transpose()
}

#[derive(Serialize)]
struct Agent {
    #[serde(skip)]
    id: String,
    #[serde(skip)]
    tool_id: Option<String>,
    #[serde(skip)]
    codex_tokens: Option<i64>,
    name: String,
    model: String,
    status: &'static str,
    events: Vec<String>,
    result: String,
}

fn text(s: &str, limit: usize) -> String {
    let clean = redact(s.trim());
    let mut chars = clean.chars();
    let mut short: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}

fn key(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty() && s.len() <= 256)
}

impl Agent {
    fn new(id: &str, name: String) -> Self {
        Self {
            id: id.into(),
            name,
            model: String::new(),
            tool_id: None,
            codex_tokens: None,
            status: "Running",
            events: Vec::new(),
            result: String::new(),
        }
    }

    fn event(&mut self, line: &str) {
        let line = text(line, 160);
        if line.is_empty() || self.events.last() == Some(&line) {
            return;
        }
        if self.events.len() == 20 {
            self.events.remove(0);
        }
        self.events.push(line);
    }

    fn update(&mut self, status: &Value, summary: &Value) {
        self.status = match status.as_str() {
            Some("completed") => "Completed",
            Some("errored" | "failed") => "Failed",
            Some("interrupted" | "stopped" | "killed" | "cancelled") => "Stopped",
            Some("shutdown" | "notFound") if self.status == "Running" => "Closed",
            Some("started" | "running" | "pendingInit") => "Running",
            _ => self.status,
        };
        if matches!(status.as_str(), Some("running" | "started" | "pendingInit")) {
            self.result.clear();
        }
        if let Some(msg) = summary.as_str().filter(|s| !s.trim().is_empty()) {
            self.result = text(msg, 1600);
        }
    }

    fn model(&mut self, value: &Value) {
        if let Some(s) = key(value) {
            self.model = text(s, 64);
        }
    }

    fn file(&mut self, tool: &str, path: &Value) {
        let file = path
            .as_str()
            .and_then(|p| Path::new(p).file_name()?.to_str());
        if let Some(name) = file {
            self.event(&format!("{tool} · {name}"));
        } else {
            self.event(tool);
        }
    }
}

#[derive(Serialize)]
pub struct Activity {
    provider: &'static str,
    agents: Vec<Agent>,
    #[serde(skip)]
    pub metadata_requests: Vec<String>,
}

impl Activity {
    pub fn start(session: &Session<'_>, provider: &'static str, model: &Value) -> Result<Self> {
        let mut lead = Agent::new("", if session.review { "Reviewer" } else { "Lead" }.into());
        lead.model(model);
        let log = Self {
            provider,
            agents: vec![lead],
            metadata_requests: Vec::new(),
        };
        log.save(session)?;
        Ok(log)
    }

    fn save(&self, session: &Session<'_>) -> Result<()> {
        let body = serde_json::to_string(self).map_err(crate::err)?;
        let changed = session.db(|db| {
            db.0.execute(
                "INSERT INTO agent_activity(task,revision,agents,body) VALUES(?,1,?,?)
             ON CONFLICT(task) DO UPDATE SET revision=revision+1,agents=excluded.agents,body=excluded.body
             WHERE body<>excluded.body",
                params![session.id, self.agents.len(), body],
            )
        })?;
        if changed > 0 {
            (session.notify)();
        }
        Ok(())
    }

    fn child(&mut self, id: &str) -> Option<&mut Agent> {
        let n = self.agents.len();
        let index = self.agents.iter().position(|a| a.id == id).unwrap_or(n);
        if index == n {
            if n > 32 {
                return None;
            }
            self.agents.push(Agent::new(id, format!("Agent {n}")));
        }
        self.agents.get_mut(index)
    }

    pub fn codex_metadata(
        &mut self,
        session: &Session<'_>,
        root: &str,
        thread: &Value,
    ) -> Result<()> {
        let source = &thread["source"]["subAgent"]["thread_spawn"];
        let Some(parent) = key(&source["parent_thread_id"]) else {
            return Ok(());
        };
        if parent != root && !self.agents.iter().any(|a| a.id == parent) {
            return Ok(());
        }
        if let Some(agent) = key(&thread["id"])
            .filter(|id| *id != root)
            .and_then(|id| self.child(id))
        {
            if let Some(name) = key(&thread["agentNickname"]).or_else(|| key(&thread["agentRole"]))
            {
                agent.name = text(name, 80);
            }
            agent.model(&thread["model"]);
            if let Some(role) = key(&thread["agentRole"]) {
                agent.event(role);
            }
        }
        self.save(session)
    }

    // Requests and approval decisions stay in the adapter. Observe only
    // notifications whose parent or target belongs to this turn.
    pub fn codex(
        &mut self,
        session: &Session<'_>,
        root: &str,
        turn: &str,
        method: &str,
        p: &Value,
    ) -> Result<()> {
        if method == "thread/started" {
            return self.codex_metadata(session, root, &p["thread"]);
        }
        let Some(id) = key(&p["threadId"]) else {
            return Ok(());
        };
        let index = if id == root {
            if p["turnId"] != turn {
                return Ok(());
            }
            0
        } else if let Some(i) = self.agents.iter().position(|a| a.id == id) {
            i
        } else {
            return Ok(());
        };
        if index != 0 {
            let agent = &mut self.agents[index];
            match method {
                "turn/started" => {
                    agent.status = "Running";
                    agent.result.clear();
                    return self.save(session);
                }
                "turn/completed" => {
                    agent.update(&p["turn"]["status"], &Value::Null);
                    return self.save(session);
                }
                "thread/tokenUsage/updated" => {
                    // Only fresh spawns start at zero. Older threads may report
                    // cumulative history. Never change the lead's context meter.
                    if let (Some(previous), Some(total)) = (
                        agent.codex_tokens,
                        p["tokenUsage"]["total"]["totalTokens"].as_i64(),
                    ) {
                        if total > previous {
                            session.db(|db| {
                                db.0.execute(
                                    "UPDATE tasks SET tokens=coalesce(tokens,0)+? WHERE id=?",
                                    params![total - previous, session.id],
                                )
                            })?;
                            agent.codex_tokens = Some(total);
                            (session.notify)();
                        }
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
        if !matches!(method, "item/started" | "item/completed") {
            return Ok(());
        }
        let item = &p["item"];
        let done = method == "item/completed";
        match item["type"].as_str() {
            Some("subAgentActivity") => {
                let Some(a) = key(&item["agentThreadId"])
                    .filter(|id| *id != root)
                    .and_then(|id| self.child(id))
                else {
                    return Ok(());
                };
                if let Some(name) = key(&item["agentPath"])
                    .and_then(|path| path.rsplit('/').next())
                    .filter(|name| !name.is_empty() && *name != a.id)
                {
                    a.name = text(name, 80);
                }
                a.model(&item["model"]);
                a.update(&item["kind"], &Value::Null);
            }
            Some("collabAgentToolCall") => {
                if item["senderThreadId"] != id {
                    return Ok(());
                }
                let states = item["agentsStates"].as_object();
                let receivers = item["receiverThreadIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(key)
                    .filter(|id| !states.is_some_and(|s| s.contains_key(*id)));
                for child in receivers
                    .chain(
                        states
                            .into_iter()
                            .flat_map(|s| s.keys().map(String::as_str)),
                    )
                    .take(64)
                {
                    if child == root || child == id || child.is_empty() || child.len() > 256 {
                        continue;
                    }
                    if let Some(a) = self.child(child) {
                        a.model(&item["model"]);
                        let state = &item["agentsStates"][child];
                        a.update(&state["status"], &state["message"]);
                        if item["tool"] == "spawnAgent" && done {
                            if item["status"] == "failed" {
                                a.status = "Failed";
                            } else if a.codex_tokens.is_none() {
                                a.codex_tokens = Some(0);
                                self.metadata_requests.push(child.to_owned());
                            }
                        }
                    }
                }
                if !done {
                    self.agents[index].event(match item["tool"].as_str() {
                        Some("spawnAgent") => "Starting a subagent",
                        Some("wait") => "Waiting for subagents",
                        _ => "Coordinating subagents",
                    });
                }
            }
            Some("commandExecution") => {
                let action = &item["commandActions"][0];
                let label = if item["status"] == "failed" {
                    "Command failed"
                } else {
                    match (action["type"].as_str(), done) {
                        (Some("read"), false) => "Reading",
                        (Some("read"), true) => "Read",
                        (Some("listFiles"), false) => "Listing files",
                        (Some("listFiles"), true) => "Listed files",
                        (Some("search"), false) => "Searching files",
                        (Some("search"), true) => "Searched files",
                        (_, false) => "Running command",
                        (_, true) => "Command finished",
                    }
                };
                self.agents[index].file(label, &action["path"]);
            }
            Some("fileChange") => self.agents[index].file(
                if done { "File update" } else { "Editing" },
                &item["changes"][0]["path"],
            ),
            Some("webSearch") => self.agents[index].event(if done {
                "Search finished"
            } else {
                "Searching the web"
            }),
            Some("mcpToolCall") => self.agents[index].event(if done {
                "Tool finished"
            } else {
                "Calling a tool"
            }),
            Some("agentMessage") if done => {
                if let Some(s) = item["text"].as_str() {
                    if item["phase"] == "commentary" {
                        self.agents[index].event(s);
                    } else if index > 0 {
                        self.agents[index].result = text(s, 1600);
                    } else {
                        self.agents[index].event("Response sent");
                    }
                }
            }
            Some("agentMessage") if !done => self.agents[index].event("Writing a response"),
            _ => return Ok(()),
        }
        self.save(session)
    }

    pub fn claude(&mut self, session: &Session<'_>, v: &Value) -> Result<()> {
        match v["type"].as_str() {
            Some("system") => {
                let Some(id) = key(&v["task_id"]) else {
                    return Ok(());
                };
                if v["subtype"] == "task_started" {
                    if v["task_type"] != "local_agent" && !v["task_type"].is_null() {
                        return Ok(());
                    }
                    let Some(a) = self.child(id) else {
                        return Ok(());
                    };
                    a.tool_id = key(&v["tool_use_id"]).map(str::to_owned);
                    if let Some(title) = v["description"].as_str().filter(|s| !s.trim().is_empty())
                    {
                        a.name = text(title, 100);
                    }
                    if let Some(role) = key(&v["subagent_type"]) {
                        a.event(role);
                    }
                } else {
                    let Some(a) = self.agents.iter_mut().find(|a| a.id == id) else {
                        return Ok(());
                    };
                    match v["subtype"].as_str() {
                        Some("task_progress") => {
                            if let Some(s) = v["description"].as_str() {
                                a.event(s);
                            }
                        }
                        Some("task_updated") => a.update(&v["patch"]["status"], &Value::Null),
                        Some("task_notification") => a.update(&v["status"], &v["summary"]),
                        _ => return Ok(()),
                    }
                }
            }
            Some("assistant") => {
                let agent = if v["parent_tool_use_id"].is_null() && v["agent_id"].is_null() {
                    &mut self.agents[0]
                } else {
                    let Some(a) = self.agents.iter_mut().skip(1).find(|a| {
                        Some(a.id.as_str()) == key(&v["agent_id"])
                            || a.tool_id.is_some()
                                && a.tool_id.as_deref() == key(&v["parent_tool_use_id"])
                    }) else {
                        return Ok(());
                    };
                    a
                };
                agent.model(&v["message"]["model"]);
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_use" {
                        continue;
                    }
                    match block["name"].as_str() {
                        Some(name @ ("Read" | "Write" | "Edit")) => {
                            agent.file(name, &block["input"]["file_path"])
                        }
                        Some("Agent" | "Task") => agent.event("Starting a subagent"),
                        Some("Glob") => agent.event("Finding files"),
                        Some("Grep") => agent.event("Searching files"),
                        Some("Bash") => agent.event("Running command"),
                        _ => {}
                    }
                }
            }
            _ => return Ok(()),
        }
        self.save(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Db;
    use std::sync::Mutex;

    #[test]
    fn bounded_report_survives_restart_until_the_next_accepted_turn() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("activity.sqlite");
        {
            let db = Db::open(&path).unwrap();
            db.0.execute("INSERT INTO projects VALUES('repo')", [])
                .unwrap();
            db.prepare("a", "repo", "base", "Task", 0).unwrap();
            db.status("a", "Finished").unwrap();
            let session = Session {
                db: &Mutex::new(db),
                live: &Mutex::default(),
                id: "a",
                review: false,
                notify: &|| {},
            };
            let mut log = Activity::start(&session, "Codex", &Value::Null).unwrap();
            for n in 1..=32 {
                let child = log.child(&format!("child-{n}")).unwrap();
                for i in 0..21 {
                    child.event(&format!("Step {i}"));
                }
            }
            assert!(log.child("overflow").is_none());
            log.save(&session).unwrap();
            log.save(&session).unwrap();
        }
        let mut db = Db::open(&path).unwrap();
        assert_eq!(db.task("a").unwrap().agent_revision, Some(2));
        let report = read(&db, "a").unwrap().unwrap();
        assert_eq!(report["agents"].as_array().unwrap().len(), 33);
        assert_eq!(report["agents"][1]["events"][0], "Step 1");
        assert!(db.queue("a", "next", "hello", false).unwrap());
        assert_eq!(db.task("a").unwrap().agent_count, 0);
        assert!(read(&db, "a").unwrap().is_none());
    }
}
