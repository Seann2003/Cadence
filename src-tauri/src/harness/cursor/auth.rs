//! Cursor Agent owns the browser flow, Keychain persistence and token refresh.
//! ACP gets only the current access token in its private process environment.
use super::PACKAGE;
use crate::{
    err,
    harness::setup::{keychain, Account},
    Result,
};
use std::{ffi::OsString, path::Path, process::Stdio, sync::OnceLock, time::Duration};
use tauri::ipc::Channel;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::timeout,
};

static API_KEY: OnceLock<OsString> = OnceLock::new();
const SERVICE: &str = "cursor-access-token";
const ACCOUNT: &str = "cursor-user";
pub(super) const SIGN_IN: &str =
    "Open Agent setup and sign in with Cursor, or launch Cadence with CURSOR_API_KEY.";

pub(crate) fn isolate_credentials() {
    if let Some(key) = std::env::var_os("CURSOR_API_KEY") {
        // Called at the beginning of main, before starting any threads.
        std::env::remove_var("CURSOR_API_KEY");
        if !key.is_empty() {
            let _ = API_KEY.set(key);
        }
    }
}

fn source(saved: bool, key: bool) -> Account {
    if saved {
        Account::Login
    } else if key {
        Account::Key
    } else {
        Account::Missing
    }
}
pub(super) async fn account() -> Result<Account> {
    Ok(source(
        keychain(SERVICE, Some(ACCOUNT)).await?,
        API_KEY.get().is_some(),
    ))
}
// Run only the pinned CLI's fixed authentication commands, from a disposable
// directory. Never inherit a project, shell settings, endpoints or NODE_OPTIONS.
fn cli(bin: &Path, dir: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.env_clear()
        .current_dir(dir)
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .env("CURSOR_CONFIG_DIR", dir.join("config"))
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "en_US.UTF-8")
        .env("NO_COLOR", "1")
        .env("DO_NOT_TRACK", "1")
        .env("CURSOR_AGENT_DISABLE_DEBUG_LOG", "1")
        .arg("--disable-sigusr1")
        .arg(bin.with_file_name("index.js"))
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::null());
    cmd
}

fn matching_code(line: &str) -> Option<&str> {
    let code = line.trim().strip_prefix("Matching code: ")?;
    (code.len() == 7
        && code.bytes().enumerate().all(|(i, c)| {
            if i == 3 {
                c == b' '
            } else {
                c.is_ascii_digit()
            }
        }))
    .then_some(code)
}

pub(super) async fn login(bin: &Path, channel: Channel<String>) -> Result<()> {
    PACKAGE.verify(bin).await?;
    let dir = tempfile::tempdir().map_err(err)?;
    let mut cmd = cli(bin, dir.path());
    let mut child = cmd
        .arg("login")
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    while let Some(line) = output
        .next_line()
        .await
        .map_err(|_| "Could not read Cursor sign-in status.")?
    {
        // Never send the login URL, email, tokens or general CLI output to the UI.
        if let Some(code) = matching_code(&line) {
            channel
                .send(code.to_string())
                .map_err(|_| "Sign-in window closed.")?;
        }
    }
    if !child.wait().await.map_err(err)?.success() || account().await? != Account::Login {
        return Err(
            "Cursor sign-in did not finish. Check the browser and Keychain, then retry.".into(),
        );
    }
    Ok(())
}

fn access_token(bytes: &[u8]) -> Result<&str> {
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    if bytes.is_empty() || bytes.len() > 16384 || !bytes.iter().all(u8::is_ascii_graphic) {
        return Err(SIGN_IN.into());
    }
    std::str::from_utf8(bytes).map_err(|_| SIGN_IN.into())
}

async fn authorize(bin: &Path, command: &mut Command) -> Result<()> {
    match account().await? {
        Account::Missing | Account::Unknown | Account::NeedsModels => return Err(SIGN_IN.into()),
        Account::Key => {
            command.env("CURSOR_API_KEY", API_KEY.get().ok_or(SIGN_IN)?);
        }
        Account::Login => {
            // Give the official CLI a chance to refresh a saved session. Never
            // read its refresh token or switch billing sources on failure.
            let dir = tempfile::tempdir().map_err(err)?;
            let status = cli(bin, dir.path())
                .args(["status", "--format", "json"])
                .stdout(Stdio::piped())
                .output()
                .await
                .map_err(|_| SIGN_IN)?;
            if !status.status.success()
                || !serde_json::from_slice::<serde_json::Value>(&status.stdout)
                    .is_ok_and(|v| v["isAuthenticated"] == true)
            {
                return Err(SIGN_IN.into());
            }
            let result = Command::new("/usr/bin/security")
                .env_clear()
                .kill_on_drop(true)
                .args(["find-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-w"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .await
                .map_err(|_| SIGN_IN)?;
            if !result.status.success() {
                return Err(SIGN_IN.into());
            }
            command.env("CURSOR_AUTH_TOKEN", access_token(&result.stdout)?);
        }
    }
    Ok(())
}

pub(super) async fn apply(bin: &Path, command: &mut Command) -> Result<()> {
    timeout(Duration::from_secs(30), authorize(bin, command))
        .await
        .map_err(|_| "Cursor login check timed out. Check Keychain access and try again.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn login_precedes_optional_key() {
        assert_eq!(source(true, true), Account::Login);
        assert_eq!(source(true, false), Account::Login);
        assert_eq!(source(false, true), Account::Key);
        assert_eq!(source(false, false), Account::Missing);
    }
    #[test]
    fn credentials_and_browser_messages_stay_private() {
        assert_eq!(matching_code("Matching code: 123 456"), Some("123 456"));
        for line in [
            "https://cursor.com/login?token=secret",
            "Matching code: 123 456 extra",
            "Matching code: abc xyz",
            "user@example.com",
        ] {
            assert_eq!(matching_code(line), None);
        }
        assert_eq!(
            access_token(b"synthetic-token\n").unwrap(),
            "synthetic-token"
        );
        for bad in [b"".as_slice(), b"secret\nextra", b"secret\0"] {
            assert_eq!(access_token(bad).unwrap_err(), SIGN_IN);
        }
        let cmd = cli(Path::new("/agent/node"), Path::new("/tmp/isolated"));
        assert!(cmd.as_std().get_envs().all(|(k, _)| k != "CURSOR_API_KEY"
            && k != "CURSOR_AUTH_TOKEN"
            && k != "NODE_OPTIONS"));
    }
}
