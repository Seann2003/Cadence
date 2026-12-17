//! Local CLI discovery. Never run Git or a provider while listing untrusted history.
use crate::{
    cleanup, err, prepare_builder, projects, refresh, register, store::redact, Desktop, NewTask,
    Result, Shared,
};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, State};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct External {
    provider: String,
    id: String,
    title: String,
    cwd: String,
    repo: String,
    group: String,
    branch: String,
    updated: i64,
    local: bool,
    stamp: Option<String>,
}

#[derive(Default, Serialize)]
pub struct Sidebar {
    enabled: bool,
    groups: HashMap<String, String>,
    sessions: Vec<External>,
    warnings: Vec<String>,
}

fn regular(path: &Path) -> io::Result<fs::File> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

fn pointer(path: &Path) -> Option<String> {
    let mut s = String::new();
    regular(path).ok()?.take(4097).read_to_string(&mut s).ok()?;
    (s.len() <= 4096).then(|| s.trim_end().to_owned())
}

// A linked worktree has a reciprocal link in <main>/.git/worktrees/<name>.
// Use the main folder for display only. Always launch from the actual project.
fn group(repo: &str) -> String {
    let main = || {
        let root = Path::new(repo);
        let git = root.join(".git");
        if !git.is_file() {
            return None;
        }
        let link = pointer(&git)?;
        let metadata = root
            .join(link.strip_prefix("gitdir: ")?)
            .canonicalize()
            .ok()?;
        let trees = metadata.parent()?;
        if !trees.ends_with("worktrees")
            || !trees.parent()?.ends_with(".git")
            || metadata
                .join(pointer(&metadata.join("gitdir"))?)
                .canonicalize()
                .ok()?
                != git
            || metadata
                .join(pointer(&metadata.join("commondir"))?)
                .canonicalize()
                .ok()?
                != trees.parent()?
        {
            return None;
        }
        Some(trees.parent()?.parent()?.to_str()?.to_owned())
    };
    main().unwrap_or_else(|| repo.into())
}

fn label(s: &str) -> String {
    let s = redact(s);
    let mut out = String::new();
    for c in s.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if out.len() + c.len_utf8() > 240 {
            break;
        }
        if !c.is_control() {
            out.push(c)
        }
    }
    out
}

impl External {
    fn new(
        provider: &str,
        id: &str,
        cwd: &str,
        title: &str,
        branch: &str,
        updated: i64,
    ) -> Option<Self> {
        if Uuid::parse_str(id).ok()?.to_string() != id
            || !Path::new(cwd).is_absolute()
            || cwd.len() > 4096
            || cwd.chars().any(char::is_control)
        {
            return None;
        }
        let title = label(title);
        Some(Self {
            provider: provider.into(),
            id: id.into(),
            cwd: cwd.into(),
            title: if title.is_empty() {
                format!("Untitled session · {}", &id[..8])
            } else {
                title
            },
            branch: label(branch),
            updated,
            repo: String::new(),
            group: String::new(),
            local: false,
            stamp: None,
        })
    }

    fn locate(&mut self, app_data: &Path) -> bool {
        let path = Path::new(&self.cwd);
        if path.starts_with(app_data) {
            return false;
        }
        self.repo = self.cwd.clone();
        self.group = self.cwd.clone();
        let Ok(cwd) = path.canonicalize() else {
            return true;
        };
        if cwd.starts_with(app_data) {
            return false;
        }
        // Keep the session scoped to its own folder, even inside another checkout.
        let Ok(marker) = projects::git_marker(&cwd) else {
            return true;
        };
        self.local = marker.is_none();
        if self.local {
            self.branch.clear();
        }
        if !app_data.starts_with(&cwd) && cwd.is_dir() {
            if let Ok(repo) = projects::folder_path(&cwd) {
                self.stamp = cleanup::identity(&cwd).ok();
                self.group = group(&repo);
                self.repo = repo;
            }
        }
        true
    }
}

fn codex(home: &Path, out: &mut Vec<External>) -> Result<()> {
    let path = home.join("state_5.sqlite");
    if !path.try_exists().map_err(err)? {
        return Ok(());
    }
    let db = Connection::open_with_flags(
        home.canonicalize().map_err(err)?.join("state_5.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(err)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")
        .map_err(err)?;
    let mut stmt=db.prepare("SELECT id,cwd,substr(coalesce(nullif(name,''),title),1,2048),git_branch,updated_at FROM threads
        WHERE archived=0 AND source IN ('cli','vscode') AND agent_path IS NULL AND attached_thread_parent_id IS NULL
        ORDER BY updated_at DESC LIMIT 500").map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(External::new(
                "codex",
                r.get_ref(0)?.as_str()?,
                r.get_ref(1)?.as_str()?,
                r.get_ref(2)?.as_str()?,
                r.get::<_, Option<String>>(3)?.as_deref().unwrap_or(""),
                r.get(4)?,
            ))
        })
        .map_err(err)?;
    out.extend(rows.flatten().flatten());
    Ok(())
}

fn claude_record(path: &Path, updated: i64) -> Option<External> {
    let id = path.file_stem()?.to_str()?;
    if Uuid::parse_str(id).ok()?.to_string() != id {
        return None;
    }
    let mut file = regular(path).ok()?;
    // Only a bounded prefix for the first user message, plus the tail for renames.
    let mut bytes = Vec::new();
    (&mut file).take(128 * 1024).read_to_end(&mut bytes).ok()?;
    let mut user = None;
    let mut title = None;
    for line in bytes.split(|&b| b == b'\n') {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if v["sessionId"] != id || v["isSidechain"] == true {
            continue;
        }
        if v["type"] == "custom-title" {
            title = v["customTitle"].as_str().map(String::from)
        }
        if user.is_none() && v["type"] == "user" && v["isMeta"] != true && v["cwd"].is_string() {
            let content = &v["message"]["content"];
            let text = content.as_str().or_else(|| {
                content.as_array()?.iter().find(|b| b["type"] == "text")?["text"].as_str()
            });
            if let Some(text) = text {
                user = External::new(
                    "claude",
                    id,
                    v["cwd"].as_str()?,
                    text,
                    v["gitBranch"].as_str().unwrap_or(""),
                    updated,
                );
                if user.is_some() {
                    break;
                }
            }
        }
    }
    let mut session = user?;
    if file.metadata().ok()?.len() > 65536 {
        file.seek(SeekFrom::End(-65536)).ok()?;
        bytes.clear();
        file.take(65536).read_to_end(&mut bytes).ok()?;
    }
    for line in bytes.rsplit(|&b| b == b'\n').filter(|l| l.len() < 8192) {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if v["sessionId"] == id && v["type"] == "custom-title" {
            title = v["customTitle"].as_str().map(String::from);
            break;
        }
    }
    if let Some(name) = title.map(|v| label(&v)).filter(|s| !s.is_empty()) {
        session.title = name
    }
    Some(session)
}

fn claude(home: &Path, out: &mut Vec<External>) -> io::Result<()> {
    let projects = home.join("projects");
    if !projects.try_exists()? {
        return Ok(());
    }
    if !projects.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut files = vec![];
    for dir in fs::read_dir(projects)?.flatten() {
        if !dir.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(dir.path())?.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            let Ok(m) = entry.metadata() else { continue };
            if !m.is_file() {
                continue;
            }
            let Ok(time) = m.modified() else { continue };
            files.push((time, path));
        }
    }
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    out.extend(files.into_iter().take(500).filter_map(|(time, path)| {
        claude_record(
            &path,
            time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64,
        )
    }));
    Ok(())
}

fn list(state: &Desktop, enabled: Option<bool>) -> Result<Sidebar> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("Home folder unavailable.")?);
    let codex_home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    scan(state, enabled, &codex_home, &home.join(".claude"))
}

fn scan(
    state: &Desktop,
    enabled: Option<bool>,
    codex_home: &Path,
    claude_home: &Path,
) -> Result<Sidebar> {
    let mut result = Sidebar::default();
    let projects;
    let mut known = HashSet::new();
    {
        let db = state.db.lock().unwrap();
        if let Some(on) = enabled {
            db.save("cli_history", if on { "1" } else { "0" })
                .map_err(err)?;
        }
        result.enabled = db.setting("cli_history").map_err(err)?.as_deref() == Some("1");
        projects =
            db.0.prepare("SELECT path FROM projects")
                .map_err(err)?
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(err)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(err)?;
        if result.enabled {
            known = db.0.prepare("SELECT provider,thread FROM tasks WHERE thread IS NOT NULL UNION ALL SELECT provider,source_session FROM tasks WHERE source_session IS NOT NULL").map_err(err)?
                .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).map_err(err)?
                .collect::<rusqlite::Result<HashSet<_>>>().map_err(err)?;
        }
    }
    for repo in projects {
        result.groups.insert(repo.clone(), group(&repo));
    }
    if !result.enabled {
        return Ok(result);
    }
    if codex(codex_home, &mut result.sessions).is_err() {
        result
            .warnings
            .push("Could not read the local Codex index.".into())
    }
    if claude(claude_home, &mut result.sessions).is_err() {
        result
            .warnings
            .push("Could not read Claude project history.".into())
    }
    result
        .sessions
        .sort_by_key(|s| std::cmp::Reverse(s.updated));
    result.sessions.retain_mut(|s| {
        known.insert((s.provider.clone(), s.id.clone())) && s.locate(state.trees.parent().unwrap())
    });
    Ok(result)
}

#[tauri::command]
pub async fn sidebar(state: State<'_, Shared>, enabled: Option<bool>) -> Result<Sidebar> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || list(&state, enabled))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn resume_session(
    state: State<'_, Shared>,
    app: AppHandle,
    session: External,
) -> Result<String> {
    let state = state.inner().clone();
    let id = tauri::async_runtime::spawn_blocking(move || {
        // Compare against freshly read metadata. Never register an arbitrary WebView path.
        let _gate = state.integration.lock().unwrap();
        resume(&state, session, list(&state, None)?)
    })
    .await
    .map_err(err)??;
    refresh(&app);
    Ok(id)
}

fn resume(state: &Desktop, session: External, sidebar: Sidebar) -> Result<String> {
    let row = sidebar
        .sessions
        .into_iter()
        .find(|r| r == &session && r.stamp.is_some())
        .ok_or("Session or folder changed. Refresh CLI sessions and try again.")?;
    if projects::local_stamp(&row.repo)?.is_some() != row.local {
        return Err("Project changed. Refresh CLI sessions.".into());
    }
    register(state, &row.repo)?;
    prepare_builder(
        state,
        NewTask {
            id: Uuid::new_v4().to_string(),
            repo: row.repo,
            title: row.title,
            budget: 0,
            provider: row.provider,
            mode: None,
        },
        Some(&row.id),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace;
    use serde_json::json;

    #[test]
    fn codex_omits_archives_helpers_and_invalid_identifiers() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Connection::open(tmp.path().join("state_5.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE threads(id,cwd,name,title,git_branch,updated_at,archived,source,agent_path,attached_thread_parent_id);").unwrap();
        for (id, archived, source, agent) in [
            (Uuid::new_v4().to_string(), 1, "cli", None),
            (Uuid::new_v4().to_string(), 0, "cli", Some("agent")),
            (Uuid::new_v4().to_string(), 0, "exec", None),
            ("bad".into(), 0, "cli", None),
            (Uuid::new_v4().to_string(), 0, "cli", None),
        ] {
            db.execute("INSERT INTO threads VALUES(?1,'/some/project','My task','original','main',5,?2,?3,?4,NULL)",rusqlite::params![id,archived,source,agent]).unwrap();
        }
        let mut rows = vec![];
        codex(tmp.path(), &mut rows).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "My task");
        assert_eq!(rows[0].branch, "main");
    }

    #[test]
    fn claude_ignores_links_sidechains_and_partial_records_and_redacts_titles() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("projects/test");
        fs::create_dir_all(&dir).unwrap();
        let id = Uuid::new_v4().to_string();
        let file = dir.join(format!("{id}.jsonl"));
        let user = json!({"type":"user","sessionId":id,"cwd":"/example","gitBranch":"feature","message":{"content":[{"type":"text","text":"task"}]}});
        let mut side = user.clone();
        side["isSidechain"] = json!(true);
        let title = json!({"type":"custom-title","sessionId":id,"customTitle":"Review api_key=secret-value"});
        fs::write(&file, format!("{side}\n")).unwrap();
        assert!(claude_record(&file, 0).is_none());
        fs::write(
            &file,
            format!("bad\n{user}\n{}\n{title}\n{{", "a".repeat(140000)),
        )
        .unwrap();
        let link = dir.join(format!("{}.jsonl", Uuid::new_v4()));
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(regular(&link).is_err());
        let mut rows = vec![];
        claude(tmp.path(), &mut rows).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Review [redacted]");
        assert_eq!(rows[0].branch, "feature");
    }

    #[test]
    fn explicit_discovery_rechecks_before_linking_and_never_launches() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let state = Desktop::open(base.join("state")).unwrap();
        let repo = projects::test_repository(&base);
        let id = Uuid::new_v4().to_string();
        let folder = base.join("projects/demo");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{id}.jsonl"));
        let record =
            json!({"sessionId":id,"type":"user","cwd":repo,"message":{"content":"A question"}});
        fs::write(&file, record.to_string()).unwrap();
        let read = |enabled| scan(&state, enabled, &base, &base).unwrap();
        assert!(read(None).sessions.is_empty());
        let row = read(Some(true)).sessions.pop().unwrap();
        assert!(read(Some(false)).sessions.is_empty());
        assert!(resume(&state, row, read(None)).is_err());
        let mut tampered = read(Some(true)).sessions.pop().unwrap();
        tampered.repo = base.to_string_lossy().into_owned();
        assert!(resume(&state, tampered, read(None)).is_err());
        assert!(state.db.lock().unwrap().for_list().unwrap().is_empty());
        let row = read(None).sessions.pop().unwrap();
        let key = resume(&state, row, read(None)).unwrap();
        let task = state.task(&key).unwrap();
        assert_eq!(task.status, "Ready");
        assert_eq!(task.provider, "claude");
        assert!(task.has_thread && task.thread.is_none());
        assert_eq!(task.source_session, Some(id));
        assert_ne!(state.path(&task).unwrap(), Path::new(&repo));
        assert!(read(None).sessions.is_empty());
        assert!(state.live.lock().unwrap().is_empty());
        assert_eq!(fs::read_to_string(file).unwrap(), record.to_string());
    }

    #[test]
    fn session_in_a_subfolder_keeps_its_scope() {
        let temp = tempfile::tempdir().unwrap();
        let repo = projects::test_repository(temp.path());
        let sub = projects::create(Path::new(&repo), "package", "new", "").unwrap();
        let mut row = External::new(
            "codex",
            &Uuid::new_v4().to_string(),
            &sub,
            "Task",
            "main",
            1,
        )
        .unwrap();
        assert!(row.locate(&temp.path().join("app")));
        assert_eq!(row.repo, sub);
        assert!(row.local && row.branch.is_empty());
    }

    #[test]
    fn group_real_worktrees_without_redirecting_the_task() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let repo = PathBuf::from(projects::test_repository(&base));
        let tree = base.join("linked");
        workspace::git(
            &repo,
            &["worktree", "add", "-b", "test", tree.to_str().unwrap()],
        )
        .unwrap();
        let app = base.join("app");
        let mut row = External::new(
            "codex",
            &Uuid::new_v4().to_string(),
            tree.to_str().unwrap(),
            "Test",
            "test",
            1,
        )
        .unwrap();
        assert!(row.locate(&app));
        assert_eq!(row.repo, tree.to_str().unwrap());
        assert_eq!(row.group, repo.to_str().unwrap());
        assert!(!row.local);
        assert!(row.stamp.is_some());
        assert!(!row.locate(&base));
    }
}
