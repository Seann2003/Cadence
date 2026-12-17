// A project's queue waits here before competing for a global slot. A busy
// project can never hold the last machine-wide slot while waiting on itself.
use crate::{err, Result};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Default)]
pub struct ProjectSlots {
    // Waiting futures and permits keep a semaphore alive. Once idle, changing
    // the limit needs no explicit teardown and cannot strand queued tasks.
    queues: Mutex<HashMap<String, Weak<Semaphore>>>,
}

impl ProjectSlots {
    pub async fn acquire(
        &self,
        repo: &str,
        limit: Option<usize>,
    ) -> Result<Option<OwnedSemaphorePermit>> {
        let Some(limit) = limit else {
            return Ok(None);
        };
        if !(1..=10).contains(&limit) {
            return Err("Invalid project limit.".into());
        }
        let slots = {
            let mut queues = self.queues.lock().unwrap();
            queues.retain(|_, q| q.strong_count() != 0);
            let entry = queues.entry(repo.to_owned()).or_default();
            entry.upgrade().unwrap_or_else(|| {
                let slots = Arc::new(Semaphore::new(limit));
                *entry = Arc::downgrade(&slots);
                slots
            })
        };
        slots.acquire_owned().await.map(Some).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{timeout, Duration};

    #[tokio::test]
    async fn projects_are_independent_and_cancelled_waiters_release_their_place() {
        let slots = ProjectSlots::default();
        let take = |repo, n| timeout(Duration::from_millis(30), slots.acquire(repo, Some(n)));
        assert!(slots.acquire("default", None).await.unwrap().is_none());
        let active = take("a", 1).await.unwrap().unwrap();
        assert!(take("a", 1).await.is_err());
        let _other = take("b", 1).await.unwrap().unwrap();
        drop(active);
        let _first = take("a", 2).await.unwrap().unwrap();
        let _second = take("a", 2).await.unwrap().unwrap();
        assert!(take("a", 2).await.is_err());
    }
}
