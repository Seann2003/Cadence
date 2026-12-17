//! Explicit two-turn check for a signed-in provider. See qa/live-turns.md.
use super::*;
use std::time::Duration;
use tokio::{sync::Notify, time::timeout};

#[tokio::test]
#[ignore = "Billable. Opt in with CADENCE_LIVE_TURNS=codex or claude."]
async fn conversation() -> Result<()> {
    let (provider, model, role) = match std::env::var("CADENCE_LIVE_TURNS").as_deref() {
        Ok("codex") => ("codex", "gpt-6-luna", "assistant"),
        Ok("claude") => ("claude", "haiku", "claude"),
        _ => {
            return Err(
                "Specify CADENCE_LIVE_TURNS=codex or claude to allow two paid turns.".into(),
            )
        }
    };
    let dir = tempfile::tempdir().map_err(err)?;
    let root = dir.path().canonicalize().map_err(err)?;
    let state = Arc::new(Desktop::open(root.join("app"))?);
    let repo = projects::create(&root, "empty", "new", "")?;
    register(&state, &repo)?;
    let id = prepare_task(
        &state,
        NewTask {
            repo: repo.clone(),
            id: Uuid::new_v4().to_string(),
            title: "Conversation continuity check".into(),
            budget: 100_000,
            provider: provider.into(),
            mode: Some("read-only".into()),
        },
    )?;
    let raw = if provider == "claude" {
        claude::models(&state.binary("claude")?).await?
    } else {
        provider::models(&state.binary("codex")?).await?
    };
    let catalog = models::parse(provider, &raw)?;
    let choice = serde_json::from_value(json!({
        "provider": provider, "model": model, "effort": null, "fast": false
    }))
    .map_err(err)?;
    {
        let db = state.db.lock().unwrap();
        if provider == "claude" {
            let mut p = policy::current(&db, &repo)?;
            p.claude_trusted = true;
            policy::save(&db, &repo, &p, false)?;
        }
        models::select(&db, &id, &choice, &catalog)?;
    }

    let code = format!("CX{}", &Uuid::new_v4().simple().to_string()[..8]);
    let first =
        format!("Remember the code {code} for the next message. No tools. Reply with only READY.");
    let second = "No tools. Reply with only the code from my first message, with no formatting.";
    for (index, (prompt, expected)) in [(first.as_str(), "READY"), (second, code.as_str())]
        .into_iter()
        .enumerate()
    {
        let before = state.task(&id)?;
        submit(&state, &id, prompt, None).await?;
        assert!(!state.busy());
        let task = state.task(&id)?;
        let db = state.db.lock().unwrap();
        let messages = db.messages(&id, None).map_err(err)?;
        let files = fs::read_dir(&repo).map_err(err)?.count();
        if task.status != "Finished" {
            let reason = messages
                .iter()
                .find(|m| m.role == "system")
                .map(|m| m.body.as_str())
                .unwrap_or("No diagnostic.");
            let replied = messages
                .iter()
                .any(|m| m.role == role && m.body.trim() == expected);
            return Err(format!(
                "{provider} {}: {reason} Expected reply present={replied}, remaining files={files}",
                task.status
            ));
        }
        assert!(task.has_thread);
        if before.has_thread {
            assert!(
                task.thread == before.thread,
                "Provider session changed on resume"
            );
        }
        assert!(task.tokens.unwrap_or(0) > before.tokens.unwrap_or(0));
        assert_eq!(
            messages.iter().filter(|m| m.role == "user").count(),
            index + 1
        );
        let replies = messages
            .iter()
            .filter(|m| m.role == role)
            .collect::<Vec<_>>();
        assert_eq!(replies.len(), index + 1);
        assert!(
            replies[0].body.trim() == expected,
            "Unexpected provider answer"
        );
        assert_eq!(files, 0, "Provider wrote to the read-only task folder");
        println!(
            "{provider} {model} turn {} passed. Usage increased and provider exited.",
            index + 1
        );
    }
    Ok(())
}

pub(super) async fn submit(
    state: &Shared,
    id: &str,
    prompt: &str,
    reviewer: Option<ReviewRequest>,
) -> Result<()> {
    let done = Arc::new(Notify::new());
    let signal = done.clone();
    submit_run(
        state,
        move |finished| {
            if finished {
                signal.notify_one();
            }
        },
        id.into(),
        Uuid::new_v4().to_string(),
        prompt.into(),
        reviewer,
        None,
    )?;
    if timeout(Duration::from_secs(90), done.notified())
        .await
        .is_err()
    {
        if let Some(live) = state.live.lock().unwrap().get(id) {
            let _ = live.tx.send(Input::Stop);
        }
        let _ = timeout(Duration::from_secs(15), done.notified()).await;
        return Err("Timed out waiting for provider turn.".into());
    }
    Ok(())
}
