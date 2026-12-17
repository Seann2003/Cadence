//! One frozen, independently reviewed patch per case. See qa/verifier-eval.md.
use super::*;
use std::{process::Command, time::Instant};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    goal: String,
    source: String,
}

fn cases() -> Result<[Case; 6]> {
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
    let cases: [Case; 6] = serde_json::from_slice(&out.stdout).map_err(err)?;
    for (a, b) in [(0, 3), (1, 5), (2, 4)] {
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
#[ignore = "Billable. Requires CADENCE_LIVE_REVIEWS=6 and signed-in Codex."]
async fn independent_reviews() -> Result<()> {
    if std::env::var("CADENCE_LIVE_REVIEWS").as_deref() != Ok("6") {
        return Err("Set CADENCE_LIVE_REVIEWS=6 to authorize six billable reviews.".into());
    }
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
    if !(1..=6).contains(&start_at) || used < 0 {
        return Err("Invalid resume position or reported usage.".into());
    }
    let cases = cases()?;
    let dir = tempfile::tempdir().map_err(err)?;
    let state = Arc::new(Desktop::open(dir.path().join("app"))?);
    let repo = projects::test_repository(dir.path());
    register(&state, &repo)?;
    let binary = state.binary("codex")?;
    provider::refresh_limits(&binary, &state.db).await?;
    let catalog = models::parse("codex", &provider::models(&binary).await?)?;
    let choice = serde_json::from_value(json!({
        "provider":"codex", "model":"gpt-6-luna", "effort":"low", "fast":false
    }))
    .map_err(err)?;
    for (index, case) in cases.into_iter().enumerate().skip(start_at - 1) {
        if used >= 100_000 {
            return Err("Evaluation budget reached. No further turns.".into());
        }
        let id = prepare_task(
            &state,
            NewTask {
                repo: repo.clone(),
                title: "Independent review".into(),
                id: Uuid::new_v4().to_string(),
                budget: 100_000 - used,
                provider: "codex".into(),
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
                provider: "codex".into(),
            }),
        )
        .await?;
        let elapsed = start.elapsed();
        let task = state.task(&id)?;
        let rows = state.db.lock().unwrap().messages(&id, None).map_err(err)?;
        let reply = rows.iter().find(|m| m.role == "reviewer");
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
