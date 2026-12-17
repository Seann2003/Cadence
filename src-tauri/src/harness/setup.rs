//! Local setup checks are hints, never authorization to execute a discovered CLI.
//! Only verified executables from the supervisor can service a sign-in request.
use super::{get, Async, ALL};
use crate::{Result, Shared};
use serde::Serialize;
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};
use tauri::{ipc::Channel, State};
use tokio::{process::Command, sync::oneshot, time::timeout};

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Account {
    Login,
    Key,
    Missing,
    NeedsModels,
    Unknown,
}

pub struct Setup {
    pub terminal: fn(&Path) -> bool,
    pub credentials: fn() -> Async<'static, Account>,
    pub login: Login,
}
pub enum Login {
    Terminal(&'static str),
    Browser(fn(&Path, Channel<String>) -> Async<'_, ()>),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    id: &'static str,
    terminal: bool,
    account: Account,
    login_command: Option<String>,
    browser: bool,
}

pub(super) fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/opt/homebrew/bin"), "/usr/local/bin".into()];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/bin"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path).filter(|p| p.is_absolute()));
    }
    dirs
}

// No -w or -g. Discard all item metadata, including account names.
pub async fn keychain(service: &str, account: Option<&str>) -> Result<bool> {
    let mut cmd = Command::new("/usr/bin/security");
    cmd.env_clear()
        .args(["find-generic-password", "-s", service])
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(account) = account {
        cmd.args(["-a", account]);
    }
    let error = "Could not check the macOS Keychain.";
    match timeout(Duration::from_secs(4), cmd.status())
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|s| s.code())
    {
        Some(0) => Ok(true),
        Some(44) => Ok(false),
        _ => Err(error.into()),
    }
}

pub async fn codex_account() -> Result<Account> {
    let dir = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".codex")));
    if dir.is_some_and(|p| p.join("auth.json").is_file()) || keychain("Codex Auth", None).await? {
        Ok(Account::Login)
    } else {
        Ok(Account::Missing)
    }
}

pub async fn claude_account() -> Result<Account> {
    if keychain("Claude Code-credentials", None).await? {
        Ok(Account::Login)
    } else {
        Ok(Account::Missing)
    }
}

fn terminal_command(path: &Path, args: &str) -> Option<String> {
    let path = path.to_str()?;
    if path.chars().any(char::is_control) {
        return None;
    }
    Some(format!("'{}' {args}", path.replace('\'', "'\\''")))
}

#[tauri::command]
pub async fn agent_setup(state: State<'_, Shared>) -> Result<Vec<Detection>> {
    let dirs = search_dirs();
    let mut rows = vec![];
    for h in ALL {
        let setup = &h.setup;
        let bin = state.binary(h.id).ok();
        let login_command = match setup.login {
            Login::Terminal(args) => bin.as_deref().and_then(|path| terminal_command(path, args)),
            Login::Browser(_) => None,
        };
        rows.push(Detection {
            id: h.id,
            terminal: dirs.iter().any(|dir| (setup.terminal)(dir)),
            account: (setup.credentials)().await.unwrap_or(Account::Unknown),
            login_command,
            browser: matches!(setup.login, Login::Browser(_)),
        });
    }
    Ok(rows)
}

static LOGIN: Mutex<Option<oneshot::Sender<()>>> = Mutex::new(None);

#[tauri::command]
pub fn cancel_agent_login() {
    if let Some(cancel) = LOGIN.lock().unwrap().take() {
        let _ = cancel.send(());
    }
}

#[tauri::command]
pub async fn sign_in_agent(
    state: State<'_, Shared>,
    provider: String,
    channel: Channel<String>,
) -> Result<()> {
    let h = get(&provider)?;
    let Login::Browser(login) = h.setup.login else {
        return Err("Use Terminal to sign in.".into());
    };
    let _check = state
        .updates
        .try_read()
        .map_err(|_| "An update is running.")?;
    let bin = state.binary(&provider)?;
    let (tx, rx) = oneshot::channel();
    {
        let mut active = LOGIN.lock().unwrap();
        if active.is_some() {
            return Err("Sign-in already in progress.".into());
        }
        *active = Some(tx);
    }
    let result = tokio::select! {
        biased;
        _ = rx => return Err("Sign-in cancelled.".into()),
        result = timeout(Duration::from_secs(300), login(&bin,channel)) => result.unwrap_or_else(|_|Err("Sign-in timed out. Try again.".into())),
    };
    LOGIN.lock().unwrap().take();
    if result.is_ok() {
        state.catalog.lock().unwrap().remove(&provider);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_command_only_quotes_the_verified_path() {
        assert_eq!(
            terminal_command(Path::new("/tmp/a b's/$app"), "auth login").unwrap(),
            r"'/tmp/a b'\''s/$app' auth login"
        );
        assert!(terminal_command(Path::new("/tmp/x\nfoo"), "login").is_none());
    }
}
