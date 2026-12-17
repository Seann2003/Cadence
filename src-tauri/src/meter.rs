//! The builder's context is one request. Spend spans the task, including reviews.
//! Neither figure comes from a subscription quota or account reset percentage.
use crate::{err, refresh, store::Db, Result, Shared};
use rusqlite::{params, Connection, OptionalExtension, Result as Sql};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use tauri::{AppHandle, State};

pub fn migrate(db: &Connection) -> Sql<()> {
    db.execute_batch(
        "CREATE TABLE task_meters(
            task TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
            used INTEGER, capacity INTEGER, generation INTEGER NOT NULL DEFAULT 0,
            dismissed INTEGER NOT NULL DEFAULT 0,
            priced_tokens INTEGER NOT NULL DEFAULT 0, cost_nanos INTEGER NOT NULL DEFAULT 0,
            rate_micros INTEGER, limit_cents INTEGER
        );",
    )
}

// One warning per session, rearmed only after a confirmed reset, a new
// capacity or an explicit clear. Never infer compaction from a smaller request.
pub fn clear_context(db: &Connection, id: &str) -> Sql<()> {
    db.execute(
        "UPDATE task_meters SET used=NULL,capacity=NULL,generation=generation+1,dismissed=0 WHERE task=?",
        [id],
    )?;
    Ok(())
}

pub(crate) fn context(db: &Connection, id: &str, used: Option<i64>, capacity: &Value) -> Sql<()> {
    let capacity = capacity
        .as_i64()
        .filter(|n| *n > 0 && *n <= i32::MAX as i64);
    let used = used.filter(|n| *n >= 0 && *n <= i32::MAX as i64);
    db.execute(
        "INSERT INTO task_meters(task,used,capacity) VALUES(?,?,?)
         ON CONFLICT(task) DO UPDATE SET used=excluded.used,capacity=excluded.capacity,
            generation=generation+CASE WHEN capacity!=excluded.capacity THEN 1 ELSE 0 END,
            dismissed=CASE WHEN capacity!=excluded.capacity THEN 0 ELSE dismissed END",
        params![id, used, capacity],
    )?;
    Ok(())
}

pub fn codex(db: &Connection, id: &str, usage: &Value) -> Sql<()> {
    context(
        db,
        id,
        usage["last"]["totalTokens"].as_i64(),
        &usage["modelContextWindow"],
    )
}

// Claude Code 2.1.346 total_cost_usd and modelUsage include resumed history.
// Only model_usage_since_last_result contains this turn's API-equivalent cost.
pub fn claude(
    db: &Connection,
    id: &str,
    review: bool,
    last: Option<(&str, i64)>,
    result: &Value,
    tokens: i64,
) -> Sql<()> {
    let models = &result["model_usage_since_last_result"];
    if !review {
        let capacity = last
            .map(|(model, _)| &models[model]["contextWindow"])
            .unwrap_or(&Value::Null);
        context(db, id, last.map(|(_, n)| n), capacity)?;
    }
    let Some(models) = models.as_object().filter(|m| !m.is_empty()) else {
        return Ok(());
    };
    let Some(cost) = models
        .values()
        .try_fold(0., |sum, m| {
            m["costUSD"].as_f64().filter(|c| *c >= 0.).map(|c| sum + c)
        })
        .filter(|cost| *cost > 0. && *cost <= 1_000_000.)
    else {
        return Ok(());
    };
    db.execute(
        "INSERT INTO task_meters(task,priced_tokens,cost_nanos) VALUES(?,?,?)
         ON CONFLICT(task) DO UPDATE SET priced_tokens=priced_tokens+excluded.priced_tokens,
         cost_nanos=cost_nanos+excluded.cost_nanos",
        params![id, tokens, (cost * 1e9).round() as i64],
    )?;
    Ok(())
}

#[derive(Serialize, Debug)]
pub struct Meter {
    used: Option<i64>,
    capacity: Option<i64>,
    generation: i64,
    warn: bool,
    rate_micros: Option<i64>,
    limit_cents: Option<i64>,
    estimate: Option<f64>,
    at_cap: bool,
}

const READ: &str =
    "SELECT task,used,capacity,generation,coalesce(used*10>=capacity*9 AND dismissed=0,0),
        rate_micros,limit_cents,tokens,priced_tokens,cost_nanos
        FROM task_meters JOIN tasks ON task=id";

// Fixed point for threshold comparisons. One microdollar per million tokens
// corresponds to one trillionth of a dollar per token.
fn read(row: &rusqlite::Row<'_>) -> Sql<Meter> {
    let rate_micros: Option<i64> = row.get(5)?;
    let limit_cents: Option<i64> = row.get(6)?;
    let tokens: Option<i64> = row.get(7)?;
    let priced: i64 = row.get(8)?;
    let cost: i64 = row.get(9)?;
    let unpriced = tokens.unwrap_or_default().saturating_sub(priced).max(0);
    let total = i128::from(cost) * 1000
        + i128::from(rate_micros.unwrap_or_default()) * i128::from(unpriced);
    let known = tokens.is_some() && (unpriced == 0 && cost > 0 || rate_micros.is_some());
    Ok(Meter {
        used: row.get(1)?,
        capacity: row.get(2)?,
        generation: row.get(3)?,
        warn: row.get(4)?,
        rate_micros,
        limit_cents,
        estimate: known.then_some(total as f64 / 1e12),
        at_cap: limit_cents.is_some_and(|c| total >= i128::from(c) * 10_000_000_000),
    })
}

pub fn limited(db: &Db, id: &str) -> Result<bool> {
    db.0.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_meters WHERE task=? AND limit_cents IS NOT NULL)",
        [id],
        |r| r.get(0),
    )
    .map_err(err)
}

pub fn admit(db: &Db, id: &str) -> Result<()> {
    let meter =
        db.0.query_row(&format!("{READ} WHERE task=?"), [id], read)
            .optional()
            .map_err(err)?;
    if meter.is_some_and(|m| m.at_cap) {
        return Err(
            "Estimated spending limit reached. Adjust it in Task usage before continuing.".into(),
        );
    }
    Ok(())
}

pub fn snapshot(db: &Db) -> Sql<HashMap<String, Meter>> {
    let mut stmt = db.0.prepare(READ)?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, read(row)?)))?;
    rows.collect()
}

pub fn pending(db: &Db) -> Sql<bool> {
    db.0.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_meters WHERE dismissed=0 AND used*10>=capacity*9)",
        [],
        |r| r.get(0),
    )
}

fn save(db: &Db, id: &str, rate: Option<i64>, limit: Option<i64>) -> Result<()> {
    if rate.is_some_and(|n| !(1..=1_000_000_000_000).contains(&n))
        || limit.is_some_and(|n| !(1..=100_000_000).contains(&n))
    {
        return Err(
            "Choose a positive rate and spending limit up to $1,000,000, or leave them blank."
                .into(),
        );
    }
    if limit.is_some() && rate.is_none() {
        return Err(
            "Set a fallback rate for unpriced tokens before applying a spending limit.".into(),
        );
    }
    db.0.execute("INSERT INTO task_meters(task,rate_micros,limit_cents) VALUES(?,?,?)
        ON CONFLICT(task) DO UPDATE SET rate_micros=excluded.rate_micros,limit_cents=excluded.limit_cents",params![id,rate,limit]).map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn set_spending(
    state: State<Shared>,
    app: AppHandle,
    id: String,
    rate_micros: Option<i64>,
    limit_cents: Option<i64>,
) -> Result<()> {
    save(&state.db.lock().unwrap(), &id, rate_micros, limit_cents)?;
    refresh(&app);
    Ok(())
}

fn dismiss(db: &Db, id: &str, generation: i64) -> Sql<()> {
    db.0.execute(
        "UPDATE task_meters SET dismissed=1 WHERE task=? AND generation=? AND used*10>=capacity*9",
        params![id, generation],
    )?;
    Ok(())
}

#[tauri::command]
pub fn dismiss_context(
    state: State<Shared>,
    app: AppHandle,
    id: String,
    generation: i64,
) -> Result<()> {
    dismiss(&state.db.lock().unwrap(), &id, generation).map_err(err)?;
    refresh(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    fn seed(path: &Path) -> Db {
        let db = Db::open(path).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        db.prepare("task", "repo", "base", "Task", 0).unwrap();
        db.status("task", "Ready").unwrap();
        db
    }

    fn get(db: &Db) -> Meter {
        snapshot(db).unwrap().remove("task").unwrap()
    }

    #[test]
    fn context_is_last_request_and_dismissal_waits_for_confirmed_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cadence.sqlite");
        let db = seed(&path);
        let report = |db: &Db, used: i64| {
            codex(&db.0,"task",&json!({"total":{"totalTokens":1_000_000},"last":{"totalTokens":used},"modelContextWindow":100})).unwrap()
        };
        report(&db, 89);
        assert!(!get(&db).warn);
        report(&db, 90);
        assert!(pending(&db).unwrap());
        let generation = get(&db).generation;
        dismiss(&db, "task", generation).unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        for n in [90, 94, 80, 100] {
            report(&db, n);
            assert!(!get(&db).warn)
        }
        clear_context(&db.0, "task").unwrap();
        report(&db, 94);
        dismiss(&db, "task", generation).unwrap();
        assert!(get(&db).warn);
        assert_eq!(get(&db).used, Some(94));
        codex(&db.0, "task", &json!({"last":{"totalTokens":100}})).unwrap();
        assert!(!pending(&db).unwrap());
        assert!(get(&db).capacity.is_none());
    }

    #[test]
    fn price_only_the_latest_claude_turn_and_preserve_builder_context_during_review() {
        let db = seed(Path::new(":memory:"));
        let result = |cost: f64| json!({"total_cost_usd":9.2,"model_usage_since_last_result":{"model":{"contextWindow":100,"costUSD":cost}}});
        db.0.execute("UPDATE tasks SET tokens=220", []).unwrap();
        claude(
            &db.0,
            "task",
            false,
            Some(("model", 94)),
            &result(0.000176),
            200,
        )
        .unwrap();
        assert_eq!(get(&db).estimate, None);
        claude(
            &db.0,
            "task",
            true,
            Some(("model", 5)),
            &result(0.000088),
            20,
        )
        .unwrap();
        assert_eq!(get(&db).estimate, Some(0.000264));
        assert_eq!(get(&db).used, Some(94));
        assert!(get(&db).warn);
        save(&db, "task", Some(10_000_000), None).unwrap();
        assert_eq!(get(&db).estimate, Some(0.000264));
        db.0.execute("UPDATE tasks SET tokens=1220", []).unwrap();
        assert_eq!(get(&db).estimate, Some(0.010264));
    }

    #[test]
    fn spending_limit_blocks_next_turn_and_review_at_exact_threshold() {
        let mut db = seed(Path::new(":memory:"));
        assert!(save(&db, "task", None, Some(50)).is_err());
        assert!(save(&db, "task", Some(-1), Some(1)).is_err());
        save(&db, "task", Some(10_000_000), Some(50)).unwrap();
        assert_eq!(get(&db).estimate, None);
        db.0.execute("UPDATE tasks SET tokens=49999", []).unwrap();
        admit(&db, "task").unwrap();
        db.0.execute("UPDATE tasks SET tokens=50000", []).unwrap();
        assert!(get(&db).at_cap);
        assert_eq!(get(&db).estimate, Some(0.50));
        assert!(db.queue("task", "review", "inspect", true).is_err());
        assert!(db.queue("task", "build", "make", false).is_err());
        clear_context(&db.0, "task").unwrap();
        assert!(admit(&db, "task").is_err());
        save(&db, "task", Some(10_000_000), None).unwrap();
        assert!(db.queue("task", "build", "make", false).unwrap());
    }
}
