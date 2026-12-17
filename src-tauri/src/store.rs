use crate::Result;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{path::Path, sync::LazyLock};
pub fn redact(s: &str) -> String {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\b(?:sk-[\w-]{10,}|gh[pousr]_[\w-]{10,}|github_pat_[\w-]+|bearer\s+[^\s",]+|[\w-]*(?:password|api[_-]?key|secret|token)\s*["']?\s*[:=]\s*["']?[^"'\s,]+)"#).unwrap()
    });
    SECRET.replace_all(s, "[redacted]").into_owned()
}
#[derive(Debug, PartialEq, Eq)]
pub enum Enqueued {
    Duplicate,
    Queued,
    NeedsTitle,
}

pub const NEW_CHAT: &str = "New chat";
/// First line of a prompt, whitespace collapsed, up to 60 characters.
pub fn chat_title(prompt: &str) -> String {
    let line = prompt.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= 60 {
        return if words.is_empty() {
            NEW_CHAT.into()
        } else {
            words
        };
    }
    let cut: String = words.chars().take(59).collect();
    cut.trim_end().to_string() + "…"
}
#[derive(Serialize, Debug)]
pub struct Task {
    pub id: String,
    pub repo: String,
    pub base: String,
    pub title: String,
    pub status: String,
    pub budget: i64,
    pub tokens: Option<i64>,
    pub warned: bool,
    pub draft: String,
    pub provider: String,
    pub mode_override: Option<String>,
    pub mode: String,
    pub setup_pending: bool,
    pub cleaned: bool,
    pub last_message_id: Option<i64>,
    pub detached_run: Option<String>,
    pub agent_revision: Option<i64>,
    pub agent_count: usize,
    pub has_thread: bool,
    pub unread: bool,
    pub branch: Option<String>,
    #[serde(skip)]
    pub source_session: Option<String>,
    pub local: bool,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub fast: bool,
    #[serde(skip)]
    pub thread: Option<String>,
}
#[derive(Serialize)]
pub struct Message {
    pub id: i64,
    pub role: String,
    pub provider: Option<String>,
    pub body: String,
    pub peer: Option<String>,
    pub delivery: Option<String>,
}
pub struct Db(pub Connection);
type Sql<T> = rusqlite::Result<T>;
const INITIAL_SCHEMA:&str="CREATE TABLE IF NOT EXISTS projects(path TEXT PRIMARY KEY);
 CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY, repo TEXT NOT NULL REFERENCES projects(path), base TEXT NOT NULL,title TEXT NOT NULL,status TEXT NOT NULL,budget INTEGER NOT NULL,tokens INTEGER, warned INTEGER DEFAULT 0,draft TEXT DEFAULT '',thread TEXT,pid INTEGER);
 CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY,task TEXT REFERENCES tasks(id) ON DELETE CASCADE,role TEXT,body TEXT);
 CREATE INDEX IF NOT EXISTS by_task ON messages(task,id);
 CREATE TABLE IF NOT EXISTS runs(action TEXT PRIMARY KEY,task TEXT REFERENCES tasks(id) ON DELETE CASCADE);

";
impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let mut c = Connection::open(path).map_err(|e| e.to_string())?;
        let version: i32 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if version > 9 {
            return Err("This database needs a newer Cadence version.".into());
        }
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;",
        )
        .map_err(|e| e.to_string())?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        tx.execute_batch(INITIAL_SCHEMA)
            .map_err(|e| e.to_string())?;
        tx.execute_batch("
 UPDATE tasks SET status='Interrupted' WHERE status='Queued';
 UPDATE tasks SET status='Check workspace' WHERE status IN ('Preparing','Starting','Running','Approval','Stopping');
 ").map_err(|e|e.to_string())?;
        if version < 2 {
            tx.execute_batch("
            ALTER TABLE tasks ADD COLUMN review_key TEXT;
            ALTER TABLE tasks ADD COLUMN builder_tokens INTEGER NOT NULL DEFAULT 0;
            UPDATE tasks SET builder_tokens=coalesce(tokens,0) WHERE thread IS NOT NULL;
            CREATE TABLE integrations(task TEXT NOT NULL REFERENCES tasks(id), target TEXT NOT NULL, tip TEXT NOT NULL, source TEXT NOT NULL, candidate TEXT NOT NULL, result TEXT NOT NULL, squash TEXT PRIMARY KEY, done INTEGER NOT NULL DEFAULT 0);
            CREATE UNIQUE INDEX one_pending ON integrations(task,target) WHERE done=0;
            CREATE TABLE allowances(owner TEXT NOT NULL,name TEXT NOT NULL,kind TEXT NOT NULL,minutes INTEGER,used INTEGER NOT NULL,reset INTEGER NOT NULL,dismissed INTEGER NOT NULL DEFAULT 0,UNIQUE(owner,name,kind));
            CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
            CREATE VIRTUAL TABLE transcript USING fts5(body,content=messages,content_rowid=id);
            INSERT INTO transcript(transcript,rank) VALUES('secure-delete',1);
            INSERT INTO transcript(transcript) VALUES('rebuild');
            CREATE TRIGGER add_message AFTER INSERT ON messages BEGIN
            INSERT INTO transcript(rowid,body) VALUES(new.id,new.body); END;
            CREATE TRIGGER remove_message AFTER DELETE ON messages BEGIN
            INSERT INTO transcript(transcript,rowid,body) VALUES('delete',old.id,old.body); END;
            PRAGMA user_version=2;").map_err(|e|e.to_string())?;
        }
        if version < 3 {
            tx.execute_batch("
            CREATE TABLE local_projects(repo TEXT PRIMARY KEY REFERENCES projects(path),stamp TEXT NOT NULL);
            ALTER TABLE tasks ADD COLUMN local INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE tasks ADD COLUMN process_stamp TEXT;
            ALTER TABLE tasks ADD COLUMN workspace_stamp TEXT;
            ALTER TABLE tasks ADD COLUMN cleaned_source TEXT;
            ALTER TABLE tasks ADD COLUMN provider TEXT NOT NULL DEFAULT 'codex' CHECK(provider IN ('codex','claude'));
            ALTER TABLE tasks ADD COLUMN mode_override TEXT CHECK(mode_override IN ('supervised','read-only'));
            ALTER TABLE tasks ADD COLUMN setup_pending INTEGER NOT NULL DEFAULT 0;
            CREATE TABLE project_settings(repo TEXT PRIMARY KEY REFERENCES projects(path),
              identity TEXT NOT NULL, mode TEXT NOT NULL CHECK(mode IN ('supervised','read-only')),
              setup TEXT NOT NULL, claude_trusted INTEGER NOT NULL);
            PRAGMA user_version=3;").map_err(|e| e.to_string())?;
        }
        if version < 4 {
            crate::meter::migrate(&tx).map_err(|e| e.to_string())?;
            tx.execute_batch("
            ALTER TABLE tasks ADD COLUMN model TEXT;
            ALTER TABLE tasks ADD COLUMN effort TEXT;
            ALTER TABLE tasks ADD COLUMN fast INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE tasks ADD COLUMN running_provider TEXT;
            ALTER TABLE project_settings ADD COLUMN concurrency INTEGER CHECK(concurrency BETWEEN 1 AND 10);
            ALTER TABLE project_settings ADD COLUMN cross_review INTEGER NOT NULL DEFAULT 0;
            PRAGMA user_version=4;").map_err(|e|e.to_string())?;
        }
        if version < 5 {
            tx.execute_batch("
            ALTER TABLE tasks ADD COLUMN source_session TEXT;
            CREATE UNIQUE INDEX one_import ON tasks(provider,source_session) WHERE source_session IS NOT NULL;
            ALTER TABLE tasks ADD COLUMN unread INTEGER NOT NULL DEFAULT 0;
            CREATE TRIGGER unread_reply AFTER INSERT ON messages
              WHEN new.role IN ('assistant','claude','reviewer','claude_reviewer')
              BEGIN UPDATE tasks SET unread=1 WHERE id=new.task; END;
            PRAGMA user_version=5;").map_err(|e|e.to_string())?;
        }
        if version < 6 {
            // Widen only the per-task override. Projects cannot silently opt new tasks into bypass.
            tx.execute_batch("
                ALTER TABLE tasks RENAME COLUMN mode_override TO previous_mode;
                ALTER TABLE tasks ADD COLUMN mode_override TEXT CHECK(mode_override IN ('read-only','supervised','auto','dangerous'));
                UPDATE tasks SET mode_override=previous_mode;
                ALTER TABLE tasks DROP COLUMN previous_mode;
                PRAGMA user_version=6;").map_err(crate::err)?;
        }
        if version < 7 {
            tx.execute_batch(
                "CREATE TABLE agent_activity(
                task TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
                revision INTEGER NOT NULL, agents INTEGER NOT NULL, body TEXT NOT NULL
            );
            PRAGMA user_version=7;",
            )
            .map_err(crate::err)?;
        }
        if version < 8 {
            tx.execute_batch(
                "
              ALTER TABLE messages ADD COLUMN ticket TEXT;
              ALTER TABLE messages ADD COLUMN peer TEXT;
              ALTER TABLE messages ADD COLUMN delivery TEXT;
              CREATE UNIQUE INDEX receipts ON messages(ticket,role) WHERE ticket IS NOT NULL;
              CREATE INDEX pending_delivery ON messages(task) WHERE delivery='sending';
              CREATE TABLE task_links(
                source TEXT REFERENCES tasks(id) ON DELETE CASCADE,
                target TEXT REFERENCES tasks(id) ON DELETE CASCADE,
                PRIMARY KEY(source,target), CHECK(source<>target));
              CREATE TRIGGER unlink_provider AFTER UPDATE OF provider ON tasks
                WHEN new.provider<>old.provider BEGIN
                DELETE FROM task_links WHERE source=new.id OR target=new.id; END;
              PRAGMA user_version=8;",
            )
            .map_err(crate::err)?;
        }
        if version < 9 {
            // Keep the task table and its dependent foreign keys intact. The
            // registry validates IDs. A later harness requires no schema edit.
            tx.execute_batch("
                DROP INDEX one_import;
                DROP TRIGGER unlink_provider;
                ALTER TABLE tasks RENAME COLUMN provider TO old_provider;
                ALTER TABLE tasks ADD COLUMN provider TEXT NOT NULL DEFAULT 'codex'
                    CHECK(length(provider) BETWEEN 1 AND 48 AND provider NOT GLOB '*[^a-z0-9_-]*');
                UPDATE tasks SET provider=old_provider;
                ALTER TABLE tasks DROP COLUMN old_provider;
                CREATE UNIQUE INDEX one_import ON tasks(provider,source_session) WHERE source_session IS NOT NULL;
                CREATE TRIGGER unlink_provider AFTER UPDATE OF provider ON tasks
                    WHEN new.provider<>old.provider BEGIN
                    DELETE FROM task_links WHERE source=new.id OR target=new.id; END;
                ALTER TABLE messages ADD COLUMN provider TEXT;
                UPDATE messages SET provider=CASE WHEN role IN ('claude','claude_reviewer') THEN 'claude' ELSE 'codex' END
                    WHERE role IN ('assistant','reviewer','claude','claude_reviewer');
                PRAGMA user_version=9;").map_err(crate::err)?;
        }
        tx.execute_batch(
            "UPDATE messages SET delivery='unconfirmed' WHERE delivery='sending';
            UPDATE settings SET value=json_set(value,'$.status','Interrupted')
              WHERE key GLOB 'check:*' AND json_extract(value,'$.status')='Pending';
            CREATE TEMP TABLE current_account(id INTEGER PRIMARY KEY, owner TEXT NOT NULL,resets INTEGER);
            CREATE INDEX IF NOT EXISTS runs_by_task ON runs(task);
            CREATE TEMP VIEW occupied_slots AS SELECT repo,status FROM tasks
              WHERE status IN ('Starting','Running','Approval','Stopping','Detached')
                OR (status='Check workspace' AND (pid IS NOT NULL OR process_stamp IS NOT NULL));
            UPDATE tasks SET running_provider=NULL WHERE status='Interrupted' AND running_provider IS NOT NULL;
            DELETE FROM allowances WHERE reset<=unixepoch();",
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Self(c))
    }
    pub fn account(&self, owner: &str) -> Sql<()> {
        self.0.execute(
            "INSERT INTO current_account(id,owner) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET owner=excluded.owner,resets=NULL WHERE owner!=excluded.owner",
            [owner],
        )?;
        Ok(())
    }
    pub fn claude_account(&self, owner: &str) -> Sql<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO current_account(id,owner) VALUES(2,?)",
            [owner],
        )?;
        Ok(())
    }
    pub fn resets(&self) -> Sql<Option<u32>> {
        self.0
            .query_row("SELECT resets FROM current_account WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()
            .map(Option::flatten)
    }
    pub fn observe_quota(&self, owner: &str, limits: &serde_json::Value) -> Sql<()> {
        let name = limits["limitId"].as_str().unwrap_or("codex");
        if name.len() > 80 || owner.is_empty() {
            return Ok(());
        }
        for kind in ["primary", "secondary"] {
            let value = &limits[kind];
            let (Some(used), Some(reset)) = (
                value["usedPercent"]
                    .as_i64()
                    .filter(|p| (0..=100).contains(p)),
                value["resetsAt"].as_i64(),
            ) else {
                continue;
            };
            let minutes = value["windowDurationMins"].as_i64().filter(|n| *n > 0);
            self.0.execute("INSERT INTO allowances(owner,name,kind,minutes,used,reset)
              SELECT ?1,?2,?3,?4,?5,?6 WHERE ?6>unixepoch()
              ON CONFLICT(owner,name,kind) DO UPDATE SET
                minutes=coalesce(excluded.minutes,minutes),
                used=CASE WHEN excluded.reset=reset THEN max(used,excluded.used) ELSE excluded.used END,
                dismissed=CASE WHEN excluded.reset=reset THEN dismissed ELSE 0 END, reset=excluded.reset
              WHERE excluded.reset>=reset",params![owner,name,kind,minutes,used,reset])?;
        }
        Ok(())
    }
    pub fn quotas(&self) -> Sql<Vec<serde_json::Value>> {
        let mut stmt=self.0.prepare("SELECT allowances.rowid,name,kind,minutes,used,reset,dismissed,current_account.id
            FROM allowances JOIN current_account USING(owner) WHERE reset>unixepoch() ORDER BY used DESC,reset")?;
        let rows=stmt.query_map([],|r|Ok(serde_json::json!({
            "id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,
            "minutes":r.get::<_,Option<i64>>(3)?,"used":r.get::<_,i64>(4)?,"reset":r.get::<_,i64>(5)?,"dismissed":r.get::<_,bool>(6)?,"provider":if r.get::<_,i64>(7)?==2 {"claude"}else{"codex"}
        })))?;
        rows.collect()
    }
    pub fn dismiss_quota(&self, id: i64, reset: i64) -> Sql<()> {
        self.0.execute("UPDATE allowances SET dismissed=1 WHERE rowid=? AND reset=? AND used>=90 AND owner IN (SELECT owner FROM current_account)",params![id,reset])?;
        Ok(())
    }
    pub fn search(&self, text: &str) -> Sql<Vec<String>> {
        let terms = text
            .split_whitespace()
            .take(12)
            .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        if terms.is_empty() {
            return Ok(vec![]);
        }
        let mut stmt=self.0.prepare("SELECT DISTINCT task FROM transcript JOIN messages ON messages.id=transcript.rowid WHERE transcript MATCH ? LIMIT 200")?;
        let rows = stmt.query_map([terms], |r| r.get(0))?;
        rows.collect()
    }
    pub fn setting(&self, key: &str) -> Sql<Option<String>> {
        self.0
            .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                r.get(0)
            })
            .optional()
    }
    pub fn save(&self, key: &str, value: &str) -> Sql<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES(?,?)",
            params![key, value],
        )?;
        Ok(())
    }
    const TASK_COLUMNS:&'static str="SELECT id,tasks.repo,base,title,status,budget,tokens,warned,draft,thread,
            provider,mode_override,coalesce(mode_override,mode,'supervised'),setup_pending,
            cleaned_source IS NOT NULL,(SELECT max(id) FROM messages WHERE task=tasks.id),thread IS NOT NULL OR source_session IS NOT NULL,local,model,effort,fast,unread,source_session,aa.revision,coalesce(aa.agents,0),
            CASE WHEN status='Detached' THEN (SELECT action FROM runs WHERE task=tasks.id ORDER BY rowid DESC LIMIT 1) END
            FROM tasks LEFT JOIN project_settings USING(repo) LEFT JOIN agent_activity aa ON aa.task=tasks.id";
    fn task_row(r: &rusqlite::Row<'_>) -> Sql<Task> {
        let id: String = r.get(0)?;
        Ok(Task {
            repo: r.get(1)?,
            base: r.get(2)?,
            title: r.get(3)?,
            status: r.get(4)?,
            budget: r.get(5)?,
            tokens: r.get(6)?,
            warned: r.get(7)?,
            draft: r.get(8)?,
            thread: r.get(9)?,
            provider: r.get(10)?,
            mode_override: r.get(11)?,
            mode: r.get(12)?,
            setup_pending: r.get(13)?,
            cleaned: r.get(14)?,
            last_message_id: r.get(15)?,
            has_thread: r.get(16)?,
            local: r.get(17)?,
            model: r.get(18)?,
            effort: r.get(19)?,
            fast: r.get(20)?,
            unread: r.get(21)?,
            source_session: r.get(22)?,
            agent_revision: r.get(23)?,
            agent_count: r.get(24)?,
            detached_run: r.get(25)?,
            branch: (!r.get::<_, bool>(17)?).then(|| crate::workspace::branch(&id)),
            id,
        })
    }
    pub fn task(&self, id: &str) -> Sql<Task> {
        self.0.query_row(
            &format!("{} WHERE tasks.id=?", Self::TASK_COLUMNS),
            [id],
            Self::task_row,
        )
    }
    pub fn linked_tasks(&self, source: &str) -> Sql<Vec<Task>> {
        let mut stmt = self.0.prepare_cached(&format!(
            "{} JOIN task_links ON target=tasks.id WHERE source=?",
            Self::TASK_COLUMNS
        ))?;
        let rows = stmt.query_map([source], Self::task_row)?;
        rows.collect()
    }
    pub fn local_stamp(&self, repo: &str) -> Sql<Option<String>> {
        self.0
            .query_row(
                "SELECT stamp FROM local_projects WHERE repo=?",
                [repo],
                |r| r.get(0),
            )
            .optional()
    }
    pub fn for_list(&self) -> Sql<Vec<Task>> {
        let mut stmt = self
            .0
            .prepare(&format!("{} ORDER BY tasks.rowid DESC", Self::TASK_COLUMNS))?;
        let rows = stmt.query_map([], Self::task_row)?;
        rows.collect()
    }
    pub fn mark_read(&self, id: &str, latest: i64) -> Sql<()> {
        self.0.execute("UPDATE tasks SET unread=0 WHERE id=?1 AND ?2=(SELECT max(id) FROM messages WHERE task=?1)",params![id,latest])?;
        Ok(())
    }
    pub fn messages(&self, id: &str, before: Option<i64>) -> Sql<Vec<Message>> {
        let mut statement = self.0.prepare(
            "SELECT id,role,body,peer,delivery,provider FROM messages WHERE task=? AND id<? ORDER BY id DESC LIMIT 61",
        )?;
        let rows = statement.query_map(params![id, before.unwrap_or(i64::MAX)], |r| {
            Ok(Message {
                id: r.get(0)?,
                role: r.get(1)?,
                body: r.get(2)?,
                peer: r.get(3)?,
                delivery: r.get(4)?,
                provider: r.get(5)?,
            })
        })?;
        rows.collect()
    }
    /// The conversation as text, newest last, cut to its last `max` characters.
    pub fn transcript(&self, id: &str, max: usize) -> Sql<String> {
        let mut statement = self.0.prepare(
            "SELECT role,body FROM messages WHERE task=? AND role IN ('user','assistant','claude') ORDER BY id",
        )?;
        let rows = statement.query_map([id], |r| {
            let role: String = r.get(0)?;
            let body: String = r.get(1)?;
            Ok(format!(
                "{}: {body}\n\n",
                if role == "user" { "User" } else { "Agent" }
            ))
        })?;
        let text = rows.collect::<Sql<String>>()?;
        let skip = text.chars().count().saturating_sub(max);
        Ok(text.chars().skip(skip).collect())
    }
    pub fn msg(&self, id: &str, role: &str, body: &str) -> Sql<()> {
        self.0.execute(
            "INSERT INTO messages(task,role,body,provider) VALUES(?1,?2,?3,
                CASE WHEN ?2 IN ('claude','claude_reviewer') THEN 'claude'
                     WHEN ?2 IN ('assistant','reviewer') THEN
                        (SELECT coalesce(running_provider,provider) FROM tasks WHERE id=?1) END)",
            params![id, role, redact(body)],
        )?;
        Ok(())
    }
    pub fn status(&self, id: &str, state: &str) -> Sql<()> {
        self.0
            .execute("UPDATE tasks SET status=? WHERE id=?", params![state, id])?;
        Ok(())
    }
    pub fn prepare(&self, id: &str, repo: &str, base: &str, title: &str, budget: i64) -> Sql<()> {
        self.0.execute(
            "INSERT INTO tasks(id,repo,base,title,status,budget) VALUES(?,?,?,?,'Preparing',?)",
            params![id, repo, base, redact(title), budget],
        )?;
        Ok(())
    }
    #[cfg(test)]
    pub fn queue(&mut self, id: &str, action: &str, prompt: &str, review: bool) -> Result<bool> {
        Ok(self.enqueue(id, action, prompt, review, None, None)? != Enqueued::Duplicate)
    }
    pub fn enqueue(
        &mut self,
        id: &str,
        action: &str,
        prompt: &str,
        review: bool,
        receiver: Option<&str>,
        operation: Option<&crate::workflow::Operation>,
    ) -> Result<Enqueued> {
        let checking = matches!(operation, Some(crate::workflow::Operation::Check { .. }));
        if !checking {
            crate::meter::admit(self, id)?;
        }
        let tx = self.0.unchecked_transaction().map_err(crate::err)?;
        let duplicate: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM runs WHERE action=?)",
                [action],
                |r| r.get(0),
            )
            .map_err(crate::err)?;
        if duplicate {
            return Ok(Enqueued::Duplicate);
        }
        // Direct edits share files. Reserve nested local folders too.
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM tasks a JOIN tasks b ON b.local=1 AND a.id<>b.id
            WHERE a.id=? AND a.local=1 AND b.status IN ('Queued','Starting','Running','Approval','Stopping','Detached','Check workspace')
            AND (instr(a.repo||'/',b.repo||'/')=1 OR instr(b.repo||'/',a.repo||'/')=1))",[id],|r|r.get::<_,bool>(0)).map_err(crate::err)? {
            return Err("Another task is using this local folder. Finish or stop it first.".into())
        }
        let n = tx
            .execute(
                "UPDATE tasks SET status='Queued',running_provider=?1,
                review_key=CASE WHEN ?2 THEN review_key ELSE NULL END,
                draft=CASE WHEN ?3 THEN draft ELSE '' END
            WHERE id=?4 AND status IN ('Ready','Finished','Failed','Stopped','Interrupted')
            AND (?2 OR budget=0 OR COALESCE(tokens,0)<budget)",
                params![receiver, checking, review || operation.is_some(), id],
            )
            .map_err(crate::err)?;
        if n == 0 {
            return Err("This task is busy, blocked or has reached its token limit.".into());
        }
        // Local folders have no Git base. Record only a time boundary for
        // the latest turn, never a copy of the user's source files.
        tx.execute(
            "INSERT OR REPLACE INTO settings(key,value)
            SELECT 'progress-since:' || id, CAST(unixepoch('subsec')*1000 AS INTEGER)
            FROM tasks WHERE id=? AND local=1",
            [id],
        )
        .map_err(crate::err)?;
        if let Some(op) = operation {
            crate::workflow::reserve(self, id, op, action)?
        }
        if !checking {
            tx.execute("DELETE FROM agent_activity WHERE task=?", [id])
                .map_err(crate::err)?;
        }
        tx.execute("INSERT INTO runs VALUES(?,?)", params![action, id])
            .map_err(crate::err)?;
        let needs_title = !review && operation.is_none() &&
            // A chat opened without a name takes it from its first message.
            tx.execute(
                "UPDATE tasks SET title=?1 WHERE id=?2 AND title=?3
                    AND NOT EXISTS(SELECT 1 FROM messages WHERE task=?2 AND role='user')",
                params![redact(&chat_title(prompt)), id, NEW_CHAT],
            )
            .map_err(crate::err)? == 1;
        self.msg(
            id,
            if review || checking {
                "receipt"
            } else if operation.is_some() {
                "repair"
            } else {
                "user"
            },
            prompt,
        )
        .map_err(crate::err)?;
        tx.commit().map_err(crate::err)?;
        Ok(if needs_title {
            Enqueued::NeedsTitle
        } else {
            Enqueued::Queued
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_is_atomic_and_indexes_existing_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.sqlite");
        let legacy = Connection::open(&path).unwrap();
        legacy.execute_batch(INITIAL_SCHEMA).unwrap();
        legacy.execute_batch("PRAGMA user_version=1;
        INSERT INTO projects VALUES('demo');
        INSERT INTO tasks(id,repo,base,title,status,budget,tokens,thread,draft) VALUES('t','demo','sha','old','Ready',100,30,'thread','hello');
        INSERT INTO messages(task,role,body) VALUES('t','user','review something');
        CREATE TABLE settings(name);").unwrap();
        assert!(Db::open(&path).is_err());
        assert_eq!(
            legacy
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        legacy.execute_batch("DROP TABLE settings").unwrap();
        drop(legacy);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.task("t").unwrap().draft, "hello");
        assert_eq!(db.search("review").unwrap(), ["t"]);
        assert_eq!(
            db.0.query_row("SELECT builder_tokens FROM tasks", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            30
        );
    }
    #[test]
    fn shared_allowances_ignore_late_events_and_persist_dismissals() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quota.sqlite");
        let reset = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600;
        let sample = |used: u64, reset: u64| serde_json::json!({"primary":{"usedPercent":used,"resetsAt":reset,"windowDurationMins":300}});
        let db = Db::open(&path).unwrap();
        db.account("user").unwrap();
        for used in [89, 90, 90, 94, 89] {
            db.observe_quota("user", &sample(used, reset)).unwrap();
        }
        let windows = db.quotas().unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0]["used"], 94);
        let id = windows[0]["id"].as_i64().unwrap();
        db.dismiss_quota(id, reset as i64).unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert!(db.quotas().unwrap().is_empty());
        db.account("user").unwrap();
        assert_eq!(db.quotas().unwrap()[0]["dismissed"], true);
        db.observe_quota("user", &sample(91, reset + 3600)).unwrap();
        db.observe_quota("user", &sample(99, reset)).unwrap();
        db.dismiss_quota(id, reset as i64).unwrap();
        assert_eq!(db.quotas().unwrap()[0]["dismissed"], false);
        assert_eq!(db.quotas().unwrap()[0]["used"], 91);
        db.account("different").unwrap();
        assert!(db.quotas().unwrap().is_empty());
    }
    #[test]
    fn new_chat_is_named_by_its_first_message_only() {
        let mut db = Db::open(Path::new(":memory:")).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        for (id, title) in [("a", NEW_CHAT), ("b", "Named")] {
            db.prepare(id, "repo", "abc", title, 0).unwrap();
            db.status(id, "Ready").unwrap();
        }
        let action = || uuid::Uuid::new_v4().to_string();
        db.queue("a", &action(), "\n  Fix   the login\nmore", false)
            .unwrap();
        db.queue("b", &action(), "Fix the login", false).unwrap();
        assert_eq!(db.task("a").unwrap().title, "Fix the login");
        assert_eq!(db.task("b").unwrap().title, "Named");
        db.status("a", "Ready").unwrap();
        db.0.execute("UPDATE tasks SET title=? WHERE id='a'", [NEW_CHAT])
            .unwrap();
        db.queue("a", &action(), "Second message", false).unwrap();
        assert_eq!(db.task("a").unwrap().title, NEW_CHAT);
        assert_eq!(chat_title(&"x".repeat(80)).chars().count(), 60);
    }
    #[test]
    fn native_checks_and_repairs_never_name_a_new_chat() {
        use crate::workflow::Operation;
        let mut db = Db::open(Path::new(":memory:")).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        db.prepare("chat", "repo", "abc", NEW_CHAT, 0).unwrap();
        db.status("chat", "Ready").unwrap();
        let key = "a".repeat(64);
        let check = Operation::Check {
            key: key.clone(),
            script: "false".into(),
            approved: true,
        };
        assert_eq!(
            db.enqueue("chat", "one", "Local checks", false, None, Some(&check))
                .unwrap(),
            Enqueued::Queued
        );
        db.status("chat", "Failed").unwrap();
        db.0.execute(
            "UPDATE settings SET value=json_set(value,'$.status','Failed') WHERE key='check:chat'",
            [],
        )
        .unwrap();
        let repair = Operation::Repair {
            key,
            ticket: "one".into(),
        };
        assert_eq!(
            db.enqueue(
                "chat",
                "two",
                "Repair this diagnostic",
                false,
                Some("codex"),
                Some(&repair),
            )
            .unwrap(),
            Enqueued::Queued
        );
        assert_eq!(db.task("chat").unwrap().title, NEW_CHAT);
        assert!(db.transcript("chat", 60_000).unwrap().is_empty());
        db.status("chat", "Finished").unwrap();
        let first = "Check retries\n\nBuild\nTrace the path.";
        assert_eq!(
            db.enqueue("chat", "three", first, false, None, None)
                .unwrap(),
            Enqueued::NeedsTitle
        );
        assert_eq!(
            db.enqueue("chat", "three", first, false, None, None)
                .unwrap(),
            Enqueued::Duplicate
        );
        assert_eq!(db.task("chat").unwrap().title, "Check retries");
    }
    #[test]
    fn unread_only_clears_for_the_latest_rendered_message() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        db.prepare("a", "repo", "abc", "test", 0).unwrap();
        db.msg("a", "activity", "running").unwrap();
        assert!(!db.task("a").unwrap().unread);
        for role in ["assistant", "claude", "reviewer", "claude_reviewer"] {
            db.msg("a", role, "reply").unwrap();
            let latest = db.task("a").unwrap().last_message_id.unwrap();
            db.mark_read("a", latest - 1).unwrap();
            assert!(db.task("a").unwrap().unread);
            db.mark_read("a", latest).unwrap();
            assert!(!db.task("a").unwrap().unread);
        }
    }
    #[test]
    fn search_excludes_deleted_history_and_preserves_project_selection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("search.sqlite");
        let db = Db::open(&path).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        db.prepare("q", "repo", "abc", "Example", 0).unwrap();
        db.save("selected", "repo").unwrap();
        db.msg("q", "assistant", "Implement exponential backoff")
            .unwrap();
        assert_eq!(db.search("expo back").unwrap(), ["q"]);
        assert!(db.search("OR *").unwrap().is_empty());
        db.0.execute("DELETE FROM messages WHERE task='q'", [])
            .unwrap();
        assert!(db.search("backoff").unwrap().is_empty());
        drop(db);
        let db = Db::open(&path).unwrap();
        db.0.execute("INSERT INTO transcript(transcript) VALUES('rebuild')", [])
            .unwrap();
        assert!(db.search("expo").unwrap().is_empty());
        assert_eq!(db.setting("selected").unwrap().as_deref(), Some("repo"));
    }
    #[test]
    fn one_action_one_run_and_fail_closed_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite");
        {
            let mut db = Db::open(&path).unwrap();
            db.0.execute("INSERT INTO projects VALUES('repo')", [])
                .unwrap();
            for id in ["q", "s"] {
                db.prepare(id, "repo", "abc", "task", 20).unwrap();
                db.status(id, "Ready").unwrap();
                assert!(db.queue(id, id, "x", false).unwrap());
                assert!(!db.queue(id, id, "dup", false).unwrap());
                assert!(db.queue(id, "another", "busy", false).is_err());
            }
            db.status("s", "Starting").unwrap();
            db.msg("q", "assistant", "api_key=not-a-real-key").unwrap();
        }
        let mut db = Db::open(&path).unwrap();
        assert_eq!(db.task("q").unwrap().status, "Interrupted");
        assert_eq!(db.task("s").unwrap().status, "Check workspace");
        let items = db.messages("q", None).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].body, "[redacted]");
        db.0.execute("UPDATE tasks SET tokens=20", []).unwrap();
        assert!(db.queue("q", "action", "over limit", false).is_err());
        assert!(db.queue("s", "action", "uncertain", false).is_err());
        db.0.execute_batch("PRAGMA user_version=10").unwrap();
        drop(db);
        assert!(Db::open(&path).is_err());
    }

    #[test]
    #[ignore = "Synthetic list benchmark. Run in release with --nocapture."]
    fn task_list_latency() {
        let temp = tempfile::tempdir().unwrap();
        let db = Db::open(&temp.path().join("tasks.sqlite")).unwrap();
        let tx = db.0.unchecked_transaction().unwrap();
        tx.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        for i in 0..1000 {
            let id = format!("00000000-0000-4000-8000-{i:012}");
            db.prepare(&id, "repo", "base", &id, 50_000).unwrap();
            tx.execute("INSERT INTO runs VALUES(?1,?1)", [&id]).unwrap();
            tx.execute(
                "UPDATE tasks SET status=?,provider=?,draft=? WHERE id=?",
                params![
                    if i % 31 == 0 { "Detached" } else { "Finished" },
                    if i % 2 == 0 { "codex" } else { "claude" },
                    "d".repeat(200),
                    id
                ],
            )
            .unwrap();
            for _ in 0..10 {
                db.msg(&id, "assistant", "Synthetic implementation update")
                    .unwrap();
            }
        }
        tx.commit().unwrap();
        let old = || {
            let mut query =
                db.0.prepare("SELECT id FROM tasks ORDER BY rowid DESC")
                    .unwrap();
            let ids = query.query_map([], |r| r.get::<_, String>(0)).unwrap();
            ids.map(|id| db.task(&id.unwrap()).unwrap())
                .collect::<Vec<_>>()
        };
        let batch = || db.for_list().unwrap();
        assert_eq!(format!("{:?}", old()), format!("{:?}", batch()));
        let mut samples = [vec![], vec![]];
        for i in 0..35 {
            for k in [i % 2, 1 - i % 2] {
                let start = std::time::Instant::now();
                let list = if k == 0 { old() } else { batch() };
                let ms = start.elapsed().as_secs_f64() * 1000.;
                assert_eq!(std::hint::black_box(list).len(), 1000);
                if i >= 5 {
                    samples[k].push(ms)
                }
            }
        }
        for (name, mut v) in ["lookup loop", "batch"].into_iter().zip(samples) {
            v.sort_by(f64::total_cmp);
            println!(
                "{name} p50={:.3} ms p95={:.3} ms",
                (v[14] + v[15]) / 2.,
                v[28]
            );
        }
    }
}
