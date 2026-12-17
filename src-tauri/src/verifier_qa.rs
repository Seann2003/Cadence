//! One frozen, independently reviewed patch per case. See qa/verifier-eval.md.
use super::*;
use std::{process::Command, time::Instant};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    goal: String,
    source: String,
}

fn cases() -> Result<[Case; 20]> {
    // The local exercises run on the static synthetic snippets before any
    // network access. Only the task and candidate cross this boundary.
    let out = Command::new("python3")
        .args(["-I", "-c", include_str!("../../qa/verifier_cases.py")])
        .output()
        .map_err(err)?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cases: [Case; 20] = serde_json::from_slice(&out.stdout).map_err(err)?;
    for (a, b) in [(0, 3), (1, 5), (2, 4)]
        .into_iter()
        .chain((6..13).map(|i| (i, i + 7)))
    {
        assert_eq!(cases[a].goal, cases[b].goal);
        let old = cases[a].source.lines();
        let new = cases[b].source.lines();
        assert_eq!(old.clone().count(), new.clone().count());
        assert_eq!(old.zip(new).filter(|(x, y)| x != y).count(), 1);
    }
    Ok(cases)
}

#[test]
fn exercise_matched_candidates() {
    cases().unwrap();
}

#[tokio::test]
#[ignore = "Billable. Requires explicit review count and signed-in provider."]
async fn independent_reviews() -> Result<()> {
    let count = match std::env::var("CADENCE_LIVE_REVIEWS").as_deref() {
        Ok("6") => 6,
        Ok("20") => 20,
        _ => return Err("Set CADENCE_LIVE_REVIEWS to 6 or 20 to authorize paid reviews.".into()),
    };
    let (provider, model, effort, role) = match std::env::var("CADENCE_REVIEW_PROVIDER").as_deref()
    {
        Ok("claude") => ("claude", "haiku", None, "claude_reviewer"),
        Ok("codex") | Err(std::env::VarError::NotPresent) => {
            ("codex", "gpt-6-luna", Some("low"), "reviewer")
        }
        _ => return Err("Unknown review provider.".into()),
    };
    let budget = if count == 6 { 100_000 } else { 350_000 };
    // A partial run can resume with its previous reported spend, without
    // resubmitting completed reviews. No case is retried automatically.
    let (start_at, mut used) = match std::env::var("CADENCE_REVIEW_RESUME") {
        Err(std::env::VarError::NotPresent) => (1, 0),
        Ok(value) => {
            let (first, spent) = value
                .split_once(':')
                .ok_or("Expected first_case:tokens_used")?;
            (
                first.parse::<usize>().map_err(err)?,
                spent.parse::<i64>().map_err(err)?,
            )
        }
        Err(e) => return Err(err(e)),
    };
    if !(1..=count).contains(&start_at) || used < 0 {
        return Err("Invalid resume position or reported usage.".into());
    }
    let cases = cases()?;
    let dir = tempfile::tempdir().map_err(err)?;
    let state = Arc::new(Desktop::open(dir.path().join("app"))?);
    let repo = projects::test_repository(dir.path());
    register(&state, &repo)?;
    let binary = state.binary(provider)?;
    let raw = if provider == "claude" {
        let raw = claude::models(&binary).await?;
        let db = state.db.lock().unwrap();
        let mut p = policy::current(&db, &repo)?;
        p.claude_trusted = true;
        policy::save(&db, &repo, &p, false)?;
        raw
    } else {
        provider::refresh_limits(&binary, &state.db).await?;
        provider::models(&binary).await?
    };
    let catalog = models::parse(provider, &raw)?;
    let choice = serde_json::from_value(json!({
        "provider":provider, "model":model, "effort":effort, "fast":false
    }))
    .map_err(err)?;
    for (index, case) in cases.into_iter().take(count).enumerate().skip(start_at - 1) {
        if used >= budget {
            return Err("Evaluation budget reached. No further turns.".into());
        }
        let id = prepare_task(
            &state,
            NewTask {
                repo: repo.clone(),
                title: "Independent review".into(),
                id: Uuid::new_v4().to_string(),
                budget: budget - used,
                provider: provider.into(),
                mode: Some("read-only".into()),
            },
        )?;
        models::select(&state.db.lock().unwrap(), &id, &choice, &catalog)?;
        let tree = state.trees.join(&id);
        fs::write(tree.join("worker.py"), &case.source).map_err(err)?;
        let preview = integration::preview(&state.db, &state.task(&id)?, &tree)?;
        assert_eq!(preview.patch.matches("diff --git ").count(), 1);
        assert!(preview.patch.contains("+++ b/worker.py"));
        let prompt = format!(
            "{} Limit the review to 80 words. If you find no concrete defect, say so.",
            case.goal
        );
        let start = Instant::now();
        live_qa::submit(
            &state,
            &id,
            &prompt,
            Some(ReviewRequest {
                key: preview.key.clone(),
                provider: provider.into(),
            }),
        )
        .await?;
        let elapsed = start.elapsed();
        let task = state.task(&id)?;
        let rows = state.db.lock().unwrap().messages(&id, None).map_err(err)?;
        let reply = rows.iter().find(|m| m.role == role);
        println!(
            "Case {} | {} tokens | {elapsed:.2?} | {}",
            index + 1,
            task.tokens
                .map_or_else(|| "unknown".into(), |n| n.to_string()),
            reply.map_or("Missing review", |m| m.body.as_str())
        );
        if task.status != "Finished" {
            let reason = rows
                .iter()
                .find(|m| m.role == "system")
                .map(|m| m.body.as_str());
            return Err(format!(
                "Review {} {}. {:?}",
                index + 1,
                task.status,
                reason
            ));
        }
        assert!(!task.has_thread && !state.busy());
        assert!(integration::checked(&state.db, &task, &tree, &preview.key)?.reviewed);
        assert!(!rows.iter().any(|m| m.role == "activity"));
        let tokens = task
            .tokens
            .filter(|n| *n > 0)
            .ok_or("Missing token report")?;
        used += tokens;
        assert!(reply.is_some());
    }
    Ok(())
}
