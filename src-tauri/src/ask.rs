// One-shot questions to the chat's own provider, for chat titles and summaries.
// Each call runs in an empty temporary folder with no tools, no session
// persistence and no user hooks, plugins, MCP servers or settings, so the
// model can only read the text it is given and reply with text.
use crate::{err, Result};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

pub const TITLE: &str =
    "Write a title of 2 to 6 words for a coding chat that starts with the user's message below. \
Use sentence case. Reply with the title only: no quotes, no trailing punctuation.";

/// Keep the existing first-line title when the request is already a short
/// imperative. The editable engineering brief follows a blank line.
pub fn needs_rewrite(prompt: &str) -> bool {
    let first = prompt
        .trim_start()
        .split("\n\n")
        .next()
        .unwrap_or_default()
        .trim();
    let mut words = first.split_whitespace();
    let verb = words.next().unwrap_or_default().to_ascii_lowercase();
    !matches!(
        verb.as_str(),
        "add"
            | "build"
            | "check"
            | "debug"
            | "explain"
            | "fix"
            | "implement"
            | "optimize"
            | "prevent"
            | "refactor"
            | "remove"
            | "review"
            | "test"
            | "update"
    ) || !(1..=5).contains(&words.count())
        || first.chars().count() > 60
        || first.contains(['\n', '\r', '?', '`'])
}

pub const SUMMARY: &str = "Summarize the coding chat transcript below for the person who ran it. \
Say what was asked, what the agent actually did (files, commands, decisions) and where things stand now, \
including anything unfinished or waiting on them. Use at most 8 short bullet points in plain Markdown. \
Only use facts from the transcript.";

pub async fn ask(
    provider: &str,
    binary: &Path,
    instructions: &str,
    input: &str,
    limit: Duration,
) -> Result<String> {
    let tmp = tempfile::tempdir().map_err(err)?;
    let dir = tmp.path().canonicalize().map_err(err)?;
    let out = dir.join("reply.txt");
    let (mut cmd, stdin) = match provider {
        "claude" => {
            let mut cmd = Command::new(binary);
            cmd.env_clear();
            for key in ["HOME", "USER", "TMPDIR", "LANG", "SHELL"] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value);
                }
            }
            cmd.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
                .env("DISABLE_TELEMETRY", "1")
                .env("DISABLE_ERROR_REPORTING", "1")
                .env("DISABLE_AUTOUPDATER", "1")
                .env("CLAUDE_CODE_ENABLE_TELEMETRY", "0")
                .env("OTEL_SDK_DISABLED", "true")
                .args([
                    "-p",
                    "--restricted",
                    "--tools",
                    "",
                    "--no-session-persistence",
                    "--disable-slash-commands",
                    "--strict-mcp-config",
                    "--settings",
                    r#"{"disableAllHooks":true}"#,
                    "--model",
                    "haiku",
                    "--output-format",
                    "text",
                    "--system-prompt",
                    instructions,
                ])
                .stdout(Stdio::piped());
            (cmd, input.to_string())
        }
        "codex" => {
            let mut cmd = Command::new(binary);
            cmd.env_remove("CODEX_INTERNAL_ORIGINATOR_OVERRIDE")
                .env_remove("CODEX_THREAD_ID")
                .env_remove("CODEX_SESSION_ID")
                .env_remove("CODEX_TOOL_CALL_ID")
                .args([
                    "exec",
                    "--ephemeral",
                    "--ignore-user-config",
                    "--ignore-rules",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                    "--disable",
                    "hooks",
                    "--disable",
                    "plugins",
                    "--disable",
                    "apps",
                    "-c",
                    "approval_policy=\"never\"",
                    "-c",
                    "model_reasoning_effort=\"low\"",
                    "-c",
                    "analytics.enabled=false",
                    "-c",
                    "otel.exporter=\"none\"",
                    "-o",
                ])
                .arg(&out)
                .arg("-")
                .stdout(Stdio::null());
            (cmd, format!("{instructions}\n\n<input>\n{input}\n</input>"))
        }
        _ => return Err("Unknown provider.".into()),
    };
    let mut child = cmd
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(err)?;
    let mut pipe = child.stdin.take().unwrap();
    let run = async {
        pipe.write_all(stdin.as_bytes()).await.map_err(err)?;
        drop(pipe);
        let output = child.wait_with_output().await.map_err(err)?;
        if !output.status.success() {
            return Err(format!("{provider} could not answer."));
        }
        Ok(if provider == "codex" {
            std::fs::read_to_string(&out).map_err(err)?
        } else {
            String::from_utf8_lossy(&output.stdout).into_owned()
        })
    };
    let reply = timeout(limit, run)
        .await
        .map_err(|_| "The provider took too long to answer.")??;
    let reply = reply.trim();
    if reply.is_empty() {
        return Err("The provider returned an empty answer.".into());
    }
    Ok(reply.to_string())
}

/// Accepts a model-written title only if it is one short line.
pub fn clean_title(reply: &str) -> Option<String> {
    let line = reply.lines().find(|l| !l.trim().is_empty())?;
    let title = line
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '*' | '#') || c.is_whitespace())
        .trim_end_matches(['.', '!', ':']);
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty() && title.chars().count() <= 80).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn title_calls_are_reserved_for_requests_that_need_rewriting() {
        assert!(!needs_rewrite(
            "Fix login retries\n\nBuild\nCheck denied access."
        ));
        assert!(!needs_rewrite("  Review the migration"));
        for prompt in [
            "Fix",
            "Can you help me?",
            "Fix this\nwith these constraints",
            "Add a tool for running all my tests",
            "Fix `code`",
            "Fix this?",
        ] {
            assert!(needs_rewrite(prompt));
        }
    }
    #[test]
    fn title_request_budget() {
        let prompts: Vec<String> =
            serde_json::from_str(include_str!("../../qa/prompt-cases.json")).unwrap();
        // Only full-sentence or multiline examples require a title model.
        assert_eq!(prompts.len(), 12);
        assert_eq!(prompts.iter().filter(|p| needs_rewrite(p)).count(), 5);
    }
    #[test]
    fn titles_are_one_clean_line() {
        assert_eq!(
            clean_title("\n \"Retry 5xx responses.\"\nextra").as_deref(),
            Some("Retry 5xx responses")
        );
        assert_eq!(clean_title("## Fix login"), Some("Fix login".into()));
        assert!(clean_title(&"x".repeat(81)).is_none());
        assert!(clean_title("  \n").is_none());
    }
    #[tokio::test]
    #[ignore = "Calls installed Codex and Claude CLIs with the user's account"]
    async fn live_titles() {
        for (name, path) in [
            ("claude", crate::claude::discover()),
            ("codex", crate::provider::discover()),
        ] {
            let reply = ask(
                name,
                &path.unwrap(),
                TITLE,
                "add retries with backoff to the http client",
                Duration::from_secs(90),
            )
            .await
            .unwrap();
            println!("{name}: {reply}");
            assert!(clean_title(&reply).is_some());
        }
    }
}
