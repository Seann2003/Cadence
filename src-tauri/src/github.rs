//! GitHub.com only. The WebView supplies typed operations, never CLI arguments,
//! API paths, credentials or a remote URL.
use crate::{err, git_panel, store::redact, Result, Shared};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path, process::Stdio, time::Duration};
use tauri::State;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Inbox {
        closed: bool,
        after: Option<String>,
        pulls: bool,
        issues: bool,
    },
    Repository,
    Pulls {
        closed: bool,
        page: u32,
    },
    Issues {
        closed: bool,
        page: u32,
    },
    Branches {
        page: u32,
    },
    Runs {
        page: u32,
    },
    Run {
        number: u64,
    },
    Jobs {
        number: u64,
        page: u32,
    },
    Pull {
        number: u64,
    },
    Issue {
        number: u64,
    },
    Comments {
        number: u64,
        page: u32,
    },
    Inline {
        number: u64,
        page: u32,
    },
    Reviews {
        number: u64,
        page: u32,
    },
    Files {
        number: u64,
        page: u32,
    },
    Checks {
        sha: String,
        page: u32,
    },
    CreateIssue {
        title: String,
        body: String,
    },
    CreatePull {
        title: String,
        body: String,
        base: String,
        head: String,
        draft: bool,
    },
    EditIssue {
        number: u64,
        title: String,
        body: String,
    },
    Comment {
        number: u64,
        body: String,
    },
    State {
        number: u64,
        open: bool,
    },
    Review {
        number: u64,
        sha: String,
        event: String,
        body: String,
    },
    Merge {
        number: u64,
        sha: String,
        method: String,
    },
    RunAction {
        number: u64,
        action: String,
    },
}
struct Call {
    method: &'static str,
    path: String,
    data: Option<Value>,
}
fn sha(value: &str) -> Result<&str> {
    if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Refresh the pull request to confirm its head.".into());
    }
    Ok(value)
}
fn field(s: &str, max: usize, required: bool) -> Result<&str> {
    if s.len() > max || (required && s.trim().is_empty()) || s.contains('\0') || redact(s) != s {
        return Err("Check required fields, length and possible credentials.".into());
    }
    Ok(s)
}
impl Request {
    fn call(self) -> Result<Call> {
        use Request::*;
        let list = |path: String, page: u32| -> Result<Call> {
            if !(1..=10000).contains(&page) {
                return Err("Invalid page.".into());
            }
            let separator = if path.contains('?') { '&' } else { '?' };
            Ok(Call {
                method: "GET",
                path: format!("{path}{separator}per_page=30&page={page}"),
                data: None,
            })
        };
        let phase = |closed| if closed { "closed" } else { "open" };
        let (method, path, data) = match self {
            Inbox {
                closed,
                after,
                pulls,
                issues,
            } => {
                if !(pulls || issues)
                    || after
                        .as_ref()
                        .is_some_and(|v| v.len() > 1024 || v.is_empty() || pulls == issues)
                {
                    return Err("Invalid GitHub page.".into());
                }
                let variables = json!({
                    "after":after, "pulls":pulls,"issues":issues,
                    "pullStates":if closed {vec!["CLOSED","MERGED"]}else{vec!["OPEN"]},
                    "issueStates":if closed {"CLOSED"}else{"OPEN"}
                });
                (
                    "POST",
                    "graphql".into(),
                    Some(json!({"query":include_str!("inbox.graphql"),"variables":variables})),
                )
            }
            Repository => ("GET", String::new(), None),
            Pulls { closed, page } => {
                return list(format!("/pulls?state={}&sort=updated", phase(closed)), page)
            }
            Issues { closed, page } => {
                return list(
                    format!("/issues?state={}&sort=updated", phase(closed)),
                    page,
                )
            }
            Branches { page } => return list("/branches".into(), page),
            Runs { page } => return list("/actions/runs".into(), page),
            Run { number } => ("GET", format!("/actions/runs/{number}"), None),
            Jobs { number, page } => return list(format!("/actions/runs/{number}/jobs"), page),
            Pull { number } => ("GET", format!("/pulls/{number}"), None),
            Issue { number } => ("GET", format!("/issues/{number}"), None),
            Comments { number, page } => return list(format!("/issues/{number}/comments"), page),
            Inline { number, page } => return list(format!("/pulls/{number}/comments"), page),
            Reviews { number, page } => return list(format!("/pulls/{number}/reviews"), page),
            Files { number, page } => return list(format!("/pulls/{number}/files"), page),
            Checks { sha: head, page } => {
                return list(format!("/commits/{}/check-runs", sha(&head)?), page)
            }
            CreateIssue { title, body } => (
                "POST",
                "/issues".into(),
                Some(json!({"title":field(&title,256,true)?,"body":field(&body,64000,false)?})),
            ),
            EditIssue {
                number,
                title,
                body,
            } => (
                "PATCH",
                format!("/issues/{number}"),
                Some(json!({"title":field(&title,256,true)?,"body":field(&body,64000,false)?})),
            ),
            CreatePull {
                title,
                body,
                head,
                base,
                draft,
            } => {
                if head == base {
                    return Err("Choose a different base branch.".into());
                }
                (
                    "POST",
                    "/pulls".into(),
                    Some(
                        json!({"title":field(&title,256,true)?,"body":field(&body,64000,false)?,"base":field(&base,512,true)?,"head":field(&head,512,true)?,"draft":draft}),
                    ),
                )
            }
            Comment { number, body } => (
                "POST",
                format!("/issues/{number}/comments"),
                Some(json!({"body":field(&body,64000,true)?})),
            ),
            State { number, open } => (
                "PATCH",
                format!("/issues/{number}"),
                Some(json!({"state":phase(!open)})),
            ),
            Review {
                number,
                sha: head,
                event,
                body,
            } => {
                if !matches!(event.as_str(), "APPROVE" | "REQUEST_CHANGES" | "COMMENT") {
                    return Err("Invalid review decision.".into());
                }
                (
                    "POST",
                    format!("/pulls/{number}/reviews"),
                    Some(
                        json!({"commit_id":sha(&head)?,"event":event,"body":field(&body,64000,event!="APPROVE")?}),
                    ),
                )
            }
            Merge {
                number,
                sha: head,
                method,
            } => {
                if !matches!(method.as_str(), "merge" | "squash" | "rebase") {
                    return Err("Invalid merge method.".into());
                }
                (
                    "PUT",
                    format!("/pulls/{number}/merge"),
                    Some(json!({"sha":sha(&head)?,"merge_method":method})),
                )
            }
            RunAction { number, action } => {
                if !matches!(action.as_str(), "rerun" | "rerun-failed-jobs" | "cancel") {
                    return Err("Unknown workflow action.".into());
                }
                ("POST", format!("/actions/runs/{number}/{action}"), None)
            }
        };
        Ok(Call { method, path, data })
    }
}

async fn read(stream: impl AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stream.take(4_194_305).read_to_end(&mut bytes).await?;
    Ok(bytes)
}

async fn api(origin: &str, mut call: Call) -> Result<Value> {
    let endpoint = if call.path == "graphql" {
        let (owner, name) = origin.split_once('/').ok_or("Missing GitHub repository.")?;
        let vars = &mut call.data.as_mut().ok_or("Missing query.")?["variables"];
        vars["owner"] = json!(owner);
        vars["name"] = json!(name);
        "graphql".to_string()
    } else {
        format!("repos/{origin}{}", call.path)
    };
    let binary = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/usr/bin/gh"]
        .into_iter()
        .find(|p| Path::new(p).is_file())
        .ok_or("Install GitHub CLI (gh) and sign in with gh auth login.")?;
    let dir = tempfile::tempdir().map_err(err)?;
    let mut child = Command::new(binary);
    child
        .current_dir(dir.path())
        .env_clear()
        .env(
            "HOME",
            std::env::var_os("HOME").ok_or("Home folder unavailable")?,
        )
        .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .args([
            "api",
            "--hostname",
            "github.com",
            "--method",
            call.method,
            &endpoint,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if call.data.is_some() {
        child.args(["--input", "-"]);
    }
    let mut proc = child.spawn().map_err(err)?;
    let mut stdin = proc.stdin.take().unwrap();
    if let Some(data) = call.data {
        stdin
            .write_all(&serde_json::to_vec(&data).map_err(err)?)
            .await
            .map_err(err)?;
    }
    drop(stdin);
    let (out, diagnostics) = tokio::try_join!(
        read(proc.stdout.take().unwrap()),
        read(proc.stderr.take().unwrap())
    )
    .map_err(err)?;
    if out.len() > 4_194_304 || diagnostics.len() > 4_194_304 {
        return Err("GitHub response exceeded 4 MiB. Narrow the request.".into());
    }
    let status = proc.wait().await.map_err(err)?;
    if !status.success() {
        let message = redact(&String::from_utf8_lossy(&diagnostics));
        return Err(format!(
            "GitHub request failed. {} Check access with gh auth status.",
            message.chars().take(600).collect::<String>()
        ));
    }
    if out.is_empty() {
        return Ok(Value::Null);
    }
    let value: Value = serde_json::from_slice(&out)
        .map_err(|_| "Unexpected GitHub response. Refresh before retrying.")?;
    if endpoint == "graphql" {
        if !value["data"]["repository"].is_object() || value.get("errors").is_some() {
            return Err("Could not read repository data. Check GitHub access and refresh.".into());
        }
        return Ok(value["data"].clone());
    }
    if call.path.ends_with("/merge") && value["merged"] != true {
        return Err("GitHub did not confirm the merge. Refresh the pull request.".into());
    }
    Ok(value)
}

#[tauri::command]
pub async fn github_request(
    state: State<'_, Shared>,
    repo: String,
    origin: String,
    request: Request,
    workspace: Option<String>,
) -> Result<Value> {
    let state = state.inner().clone();
    let call = request.call()?;
    let actual = tauri::async_runtime::spawn_blocking(move || {
        if let Some(root) = workspace {
            return crate::inbox::checked_origin(&state, &root, &repo);
        }
        git_panel::project(&state, &repo)?;
        git_panel::github(Path::new(&repo))
            .ok_or_else(|| "Choose a repository with a github.com origin.".to_string())
    })
    .await
    .map_err(err)??;
    if actual != origin {
        return Err("GitHub origin changed. Reopen the repository.".into());
    }
    timeout(Duration::from_secs(35), api(&actual, call))
        .await
        .map_err(|_| "GitHub timed out. Refresh before retrying a write.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_are_scoped_and_merges_are_pinned() {
        let head = "a".repeat(40);
        let merge = Request::Merge {
            number: 11,
            sha: head.clone(),
            method: "squash".into(),
        }
        .call()
        .unwrap();
        assert_eq!(merge.method, "PUT");
        assert_eq!(merge.path, "/pulls/11/merge");
        assert_eq!(merge.data.unwrap()["sha"], head);
        assert!(Request::Checks {
            sha: "../../secrets".into(),
            page: 1
        }
        .call()
        .is_err());
        assert!(Request::RunAction {
            number: 1,
            action: "delete".into()
        }
        .call()
        .is_err());
        assert!(Request::Comment {
            number: 2,
            body: "api_key=not-real".into()
        }
        .call()
        .is_err());
        let comment = Request::Comment {
            number: 2,
            body: "--input @/tmp/example".into(),
        }
        .call()
        .unwrap();
        assert_eq!(comment.path, "/issues/2/comments");
        assert_eq!(comment.data.unwrap()["body"], "--input @/tmp/example");
    }
    #[tokio::test]
    #[ignore = "Read-only smoke against this project's GitHub origin using the signed-in CLI"]
    async fn read_github() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let origin = git_panel::github(repo).unwrap();
        for request in [
            Request::Inbox {
                closed: false,
                after: None,
                pulls: true,
                issues: true,
            },
            Request::Inbox {
                closed: true,
                after: None,
                pulls: true,
                issues: true,
            },
            Request::Repository,
            Request::Pulls {
                closed: false,
                page: 1,
            },
            Request::Issues {
                closed: false,
                page: 1,
            },
            Request::Runs { page: 1 },
            Request::Branches { page: 1 },
        ] {
            let result = api(&origin, request.call().unwrap()).await.unwrap();
            assert!(result.is_object() || result.is_array());
        }
    }
}
