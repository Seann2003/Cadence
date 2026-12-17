// Only the verified CLI can supply wire identifiers. Labels never become CLI flags.
#[cfg(test)]
use crate::{claude, provider};
use crate::{err, meter, store::Db, Result, Shared};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

#[derive(Clone, Serialize, Debug)]
pub struct Model {
    id: String,
    label: String,
    efforts: Vec<String>,
    default_effort: Option<String>,
    fast: bool,
    preferred: bool,
}

impl Model {
    pub fn new(id: &str, label: &str, preferred: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            preferred,
            efforts: vec![],
            default_effort: None,
            fast: false,
        }
    }
    pub fn id(&self) -> &str {
        &self.id
    }
}
pub(crate) fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-[]".contains(&c))
}
pub fn parse(provider: &str, rows: &Value) -> Result<Vec<Model>> {
    let claude = match provider {
        "claude" => true,
        "codex" => false,
        _ => return Err("Unknown catalog format.".into()),
    };
    let mut list = vec![];
    for row in rows.as_array().ok_or("Invalid model catalog.")? {
        let Some(id) = row[if claude { "value" } else { "model" }]
            .as_str()
            .filter(|s| identifier(s))
        else {
            continue;
        };
        if row["hidden"] == true || list.iter().any(|m: &Model| m.id == id) {
            continue;
        }
        let efforts = row[if claude {
            "supportedEffortLevels"
        } else {
            "supportedReasoningEfforts"
        }]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            if claude {
                e.as_str()
            } else {
                e["reasoningEffort"].as_str()
            }
        })
        .filter(|s| identifier(s))
        .map(String::from)
        .collect();
        let fast = if claude {
            row["supportsFastMode"] == true
        } else {
            row["serviceTiers"]
                .as_array()
                .is_some_and(|tiers| tiers.iter().any(|t| t["id"] == "priority"))
        };
        list.push(Model {
            id: id.into(),
            label: row["displayName"].as_str().unwrap_or(id).into(),
            default_effort: row["defaultReasoningEffort"].as_str().map(String::from),
            efforts,
            fast,
            preferred: if claude {
                id == "default"
            } else {
                row["isDefault"] == true
            },
        });
    }
    if list.is_empty() {
        return Err("The provider returned no selectable models. Check sign-in and retry.".into());
    }
    Ok(list)
}

#[tauri::command]
pub async fn list_models(state: State<'_, Shared>, provider: String) -> Result<Vec<Model>> {
    let adapter = crate::harness::get(&provider)?;
    let binary = state.binary(&provider)?;
    let rows = (adapter.catalog)(&binary).await?;
    if state.binary(&provider)? != binary {
        return Err("Agent changed. Refresh models.".into());
    }
    state.catalog.lock().unwrap().insert(provider, rows.clone());
    Ok(rows)
}

#[derive(Deserialize)]
pub struct Choice {
    provider: String,
    model: String,
    effort: Option<String>,
    fast: bool,
}
pub(crate) fn select(db: &Db, id: &str, c: &Choice, models: &[Model]) -> Result<()> {
    crate::harness::get(&c.provider)?;
    let item = models
        .iter()
        .find(|m| m.id == c.model)
        .ok_or("Refresh the model list before choosing.")?;
    if c.effort.as_ref().is_some_and(|e| !item.efforts.contains(e)) || c.fast && !item.fast {
        return Err("The selected model does not offer this option.".into());
    }
    let tx = db.0.unchecked_transaction().map_err(err)?;
    let task = db.task(id).map_err(err)?;
    if task.provider != c.provider && task.has_thread {
        return Err(
            "This session belongs to another provider. Create a new task to switch.".into(),
        );
    }
    if tx.execute("UPDATE tasks SET provider=?,model=?,effort=?,fast=? WHERE id=? AND status IN ('Ready','Interrupted','Stopped','Failed','Finished')",
        params![c.provider,c.model,c.effort,c.fast,id]).map_err(err)?!=1 {return Err("Wait for the task to become idle.".into())}
    if task.provider != c.provider || task.model.as_ref() != Some(&c.model) {
        meter::clear_context(&tx, id).map_err(err)?;
    }
    tx.commit().map_err(err)
}

#[tauri::command]
pub fn choose_model(state: State<Shared>, id: String, choice: Choice) -> Result<()> {
    let catalog = state.catalog.lock().unwrap();
    let options = catalog
        .get(&choice.provider)
        .ok_or("Open the model list first.")?;
    select(&state.db.lock().unwrap(), &id, &choice, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn choices_are_scoped_validated_and_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state");
        let db = Db::open(&path).unwrap();
        db.0.execute("INSERT INTO projects VALUES('repo')", [])
            .unwrap();
        for id in ["one", "two"] {
            db.prepare(id, "repo", "abc", "example", 0).unwrap();
            db.status(id, "Ready").unwrap();
        }
        let rows=parse("codex",&json!([{"model":"hidden","hidden":true},{"model":"--flag"},{"model":"example","supportedReasoningEfforts":[{"reasoningEffort":"high"}],"serviceTiers":[{"id":"priority"}]}])).unwrap();
        assert_eq!(rows.len(), 1);
        let mut choice = Choice {
            provider: "codex".into(),
            model: "example".into(),
            effort: Some("invalid".into()),
            fast: true,
        };
        assert!(select(&db, "one", &choice, &rows).is_err());
        choice.effort = Some("high".into());
        select(&db, "one", &choice, &rows).unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        let t = db.task("one").unwrap();
        assert!(t.fast && t.model == Some("example".into()) && t.effort == Some("high".into()));
        assert!(db.task("two").unwrap().model.is_none());
        let rows = parse(
            "claude",
            &json!([{"value":"sonnet","supportedEffortLevels":["high"]}]),
        )
        .unwrap();
        choice.provider = "claude".into();
        choice.model = "sonnet".into();
        assert!(select(&db, "one", &choice, &rows).is_err());
        choice.fast = false;
        db.0.execute("UPDATE tasks SET thread='old' WHERE id='one'", [])
            .unwrap();
        assert!(select(&db, "one", &choice, &rows).is_err());
        db.status("two", "Queued").unwrap();
        assert!(select(&db, "two", &choice, &rows).is_err());
        db.status("two", "Ready").unwrap();
        select(&db, "two", &choice, &rows).unwrap();
        assert_eq!(db.task("two").unwrap().provider, "claude");
    }
    #[tokio::test]
    #[ignore = "Account-only model catalogs from installed CLIs"]
    async fn live_catalogs() {
        let codex = provider::models(&provider::discover().unwrap())
            .await
            .unwrap();
        let claude = claude::models(&claude::discover().unwrap()).await.unwrap();
        for (name, rows) in [("codex", codex), ("claude", claude)] {
            let list = parse(name, &rows).unwrap();
            assert!(list.iter().any(|m| !m.efforts.is_empty()));
            println!(
                "{name}: {} models, {} with Fast",
                list.len(),
                list.iter().filter(|m| m.fast).count()
            );
        }
    }
}
