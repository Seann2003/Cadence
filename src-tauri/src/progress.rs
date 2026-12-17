// Live previews belong to a single run. Only completed provider messages go to history.
use crate::{
    err,
    provider::Session,
    store::{redact, Db},
    Result,
};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Default, Serialize)]
pub struct Timing {
    pub queue_ms: Option<u64>,
    pub ready_ms: Option<u64>,
    pub first_ms: Option<u64>,
    pub total_ms: u64,
}

pub struct Progress {
    start: Instant,
    last: Option<Instant>,
    text: String,
    truncated: bool,
    pub preview: String,
    timing: Timing,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            last: None,
            text: String::new(),
            truncated: false,
            preview: String::new(),
            timing: Timing::default(),
        }
    }
}
impl Progress {
    fn elapsed(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    pub fn acquired(&mut self) {
        self.timing.queue_ms = Some(self.elapsed())
    }
    pub fn ready(&mut self) {
        self.timing
            .ready_ms
            .get_or_insert(self.start.elapsed().as_millis() as u64);
    }
    pub fn first(&mut self) {
        self.timing
            .first_ms
            .get_or_insert(self.start.elapsed().as_millis() as u64);
    }
    pub fn finish(&mut self) -> &Timing {
        self.timing.total_ms = self.elapsed();
        &self.timing
    }
    pub fn record(
        &mut self,
        db: &Db,
        id: &str,
        action: &str,
        kind: &str,
        status: &str,
    ) -> Result<()> {
        let key = format!("timing:{id}");
        let mut recent: Vec<serde_json::Value> = db
            .setting(&key)
            .map_err(err)?
            .map(|s| serde_json::from_str(&s))
            .transpose()
            .map_err(err)?
            .unwrap_or_default();
        recent.insert(
            0,
            serde_json::json!({"id":action,"kind":kind,"status":status,"elapsed":self.finish()}),
        );
        recent.truncate(10);
        db.save(&key, &serde_json::to_string(&recent).map_err(err)?)
            .map_err(err)
    }
    fn push(&mut self, delta: &str) -> bool {
        if self.truncated || delta.is_empty() {
            return false;
        }
        if self.text.len() + delta.len() > 32768 {
            self.truncated = true;
            return false;
        }
        self.text.push_str(delta);
        if self
            .last
            .is_some_and(|v| v.elapsed() < Duration::from_millis(85))
        {
            return false;
        }
        // Withhold the unfinished token. Redact the combined buffer so secrets
        // split across transport frames never appear as separate strings.
        let Some(end) = self.text.rfind(char::is_whitespace) else {
            return false;
        };
        let next = redact(&self.text[..end]);
        if next == self.preview {
            return false;
        }
        self.last = Some(Instant::now());
        self.first();
        self.preview = next;
        true
    }
    fn complete(&mut self) {
        self.first();
        self.text.clear();
        self.truncated = false;
        self.preview.clear();
        self.last = None;
    }
}

impl Session<'_> {
    pub fn delta(&self, text: &str) {
        let changed = self
            .live
            .lock()
            .unwrap()
            .get_mut(self.id)
            .is_some_and(|r| r.progress.push(text));
        if changed {
            (self.notify)()
        }
    }
    pub fn observe_message(&self, role: &str) {
        if let Some(run) = self.live.lock().unwrap().get_mut(self.id) {
            match role {
                "assistant" | "claude" | "reviewer" | "claude_reviewer" => run.progress.complete(),
                "activity" => run.progress.first(),
                _ => {}
            }
        }
    }
}

#[test]
fn split_secret_and_final_replacement() {
    let mut p = Progress::default();
    p.push("Working on sk-1234");
    assert_eq!(p.preview, "Working on");
    p.last = None;
    p.push("567890abcdef now ");
    assert!(!p.preview.contains("1234"));
    assert!(p.preview.contains("[redacted]"));
    assert!(!p.push(&"x".repeat(32769)));
    p.last = None;
    assert!(!p.push("late suffix "));
    p.complete();
    assert!(p.preview.is_empty());
    assert!(p.finish().first_ms.is_some());
}
