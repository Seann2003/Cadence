//! Registration is the only list of coding harnesses. The supervisor owns
//! admission and workspaces. Adapters own their protocol and installation.
mod bundle;
mod cursor;
mod kimi;
mod rpc;
pub mod setup;
#[cfg(test)]
mod tests;

use crate::{
    claude,
    models::{self, Model},
    provider::{self, Input, Session},
    store::{Db, Task},
    verification::Gate,
    Result,
};
use serde_json::{json, Value};
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Mutex,
};
use tokio::sync::mpsc::UnboundedReceiver;

pub use bundle::Bundle;
type Async<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;
pub struct Turn<'a> {
    pub session: &'a Session<'a>,
    pub binary: &'a Path,
    pub cwd: &'a Path,
    pub prompt: &'a str,
    pub input: UnboundedReceiver<Input>,
}
pub enum Install {
    Native {
        gate: &'static Gate,
        discover: fn() -> Result<PathBuf>,
        version: fn(&Path) -> Option<String>,
        package: &'static str,
        archive: fn(&str) -> String,
        member: &'static str,
    },
    Pinned(&'static Bundle),
}

type Quota = for<'a> fn(&'a Path, &'a Mutex<Db>) -> Async<'a, ()>;
pub struct Harness {
    pub id: &'static str,
    pub name: &'static str,
    pub install: Install,
    pub setup: setup::Setup,
    pub run: for<'a> fn(Turn<'a>) -> Async<'a, &'static str>,
    pub catalog: for<'a> fn(&'a Path) -> Async<'a, Vec<Model>>,
    pub quota: Option<Quota>,
    pub modes: &'static [&'static str],
    pub helpers: bool,
    pub summaries: bool,
    pub metered: bool,
    pub file_approvals: bool,
    pub needs_grant: bool,
    pub notice: &'static str,
}
const ALL_MODES: &[&str] = &["read-only", "supervised", "auto", "dangerous"];
pub static ALL: &[Harness] = &[
    Harness {
        id: "codex",
        setup: setup::Setup {
            terminal: |dir| setup::executable(&dir.join("codex")),
            credentials: || Box::pin(setup::codex_account()),
            login: setup::Login::Terminal("login"),
        },
        name: "Codex",
        install: Install::Native {
            gate: &provider::GATE,
            discover: provider::discover_checked,
            version: provider::version,
            package: "@openai/codex",
            archive: |v| format!("@openai/codex/-/codex-{v}-darwin-arm64.tgz"),
            member: "package/vendor/aarch64-apple-darwin/bin/codex",
        },
        run: |t| Box::pin(t.session.run(t.binary, t.cwd, t.prompt, t.input)),
        catalog: |bin| {
            Box::pin(async move { models::parse("codex", &provider::models(bin).await?) })
        },
        quota: Some(|b, d| Box::pin(provider::refresh_limits(b, d))),
        modes: ALL_MODES,
        helpers: true,
        summaries: true,
        metered: true,
        file_approvals: false,
        needs_grant: false,
        notice: "Local exporter check passed for this executable.",
    },
    Harness {
        id: "claude",
        setup: setup::Setup {
            terminal: |dir| setup::executable(&dir.join("claude")),
            credentials: || Box::pin(setup::claude_account()),
            login: setup::Login::Terminal("auth login"),
        },
        name: "Claude",
        install: Install::Native {
            gate: &claude::GATE,
            discover: claude::discover_checked,
            version: claude::version,
            package: "@anthropic-ai/claude-code",
            archive: |v| {
                format!("@anthropic-ai/claude-code-darwin-arm64/-/claude-code-darwin-arm64-{v}.tgz")
            },
            member: "package/claude",
        },
        run: |t| Box::pin(claude::run(t.session, t.binary, t.cwd, t.prompt, t.input)),
        catalog: |bin| {
            Box::pin(async move { models::parse("claude", &claude::models(bin).await?) })
        },
        quota: Some(|b, d| Box::pin(claude::refresh_limits(b, d))),
        modes: ALL_MODES,
        helpers: true,
        summaries: true,
        metered: true,
        file_approvals: true,
        needs_grant: true,
        notice: "Local exporter check passed for this executable.",
    },
    cursor::HARNESS,
    kimi::HARNESS,
];
/// Keep provider secrets out of Git, build tools and other agents.
pub fn isolate_credentials() {
    cursor::isolate_credentials();
}

pub fn get(id: &str) -> Result<&'static Harness> {
    ALL.iter()
        .find(|h| h.id == id)
        .ok_or_else(|| "Unknown provider.".into())
}
impl Harness {
    pub fn recheck(&self) -> &tokio::sync::Notify {
        match self.install {
            Install::Native { gate, .. } => &gate.recheck,
            Install::Pinned(pkg) => &pkg.recheck,
        }
    }
    pub fn discover(&self, managed: PathBuf) -> Result<PathBuf> {
        match self.install {
            Install::Native { gate, discover, .. } => {
                if managed.exists() {
                    gate.discover(vec![managed], true, "Missing Cadence agent.")
                } else {
                    discover()
                }
            }
            Install::Pinned(pkg) => pkg.discover(&managed, self.name),
        }
    }
    pub fn status(&self, result: Result<PathBuf>) -> Value {
        let version = result.as_deref().ok().and_then(|p| match self.install {
            Install::Native { version, .. } => version(p),
            Install::Pinned(pkg) => Some(pkg.version.to_owned()),
        });
        json!({"id":self.id,"name":self.name,"version":version,"error":result.err(),"modes":self.modes,
            "helpers":self.helpers,"summaries":self.summaries,"metered":self.metered,"quota":self.quota.is_some(),
            "fileApprovals":self.file_approvals,"needsGrant":self.needs_grant,"notice":self.notice})
    }
    pub fn validate(
        &self,
        task: &Task,
        review: bool,
        helpers: bool,
        spend_limit: bool,
    ) -> Result<()> {
        if !self.modes.contains(&if review {
            "read-only"
        } else {
            task.mode.as_str()
        }) {
            return Err(format!(
                "Choose a supported permission mode for {} using the shield.",
                self.name
            ));
        }
        if !self.helpers && helpers {
            return Err(format!("{} does not support managed subagents.", self.name));
        }
        if !self.metered && (task.budget > 0 || spend_limit) {
            return Err(format!(
                "{} cannot report usage for this task's limits.",
                self.name
            ));
        }
        Ok(())
    }
}
