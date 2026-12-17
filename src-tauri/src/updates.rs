// Cadence installs verified native binaries and pinned bundles in its private data
// directory. Never run npm scripts or change the user's shell installation.
use crate::{
    err,
    harness::{get as agent, Install},
    refresh, scheduling, Desktop, Result, Shared,
};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tauri::{AppHandle, State};

pub fn installed(state: &Desktop, name: &str) -> PathBuf {
    state.trees.with_file_name("agents").join(name)
}

fn version(value: &str) -> Result<[u32; 3]> {
    let invalid = "Unexpected release version.";
    let mut parts = [0; 3];
    let mut fields = value.split('.');
    for part in &mut parts {
        let field = fields.next().ok_or(invalid)?;
        if field.len() > 8 || !field.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid.into());
        }
        *part = field.parse().map_err(|_| invalid)?;
    }
    if fields.next().is_some() {
        return Err(invalid.into());
    }
    Ok(parts)
}

pub(crate) fn download(url: &str, file: &Path, limit: u64) -> Result<()> {
    let status = Command::new("/usr/bin/curl")
        .env_clear()
        .args([
            "-q",
            "--fail",
            "--silent",
            "--location",
            "--proto-redir",
            "=https",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "150",
            "--max-filesize",
            &limit.to_string(),
            "-o",
        ])
        .arg(file)
        .arg(url)
        .stdin(Stdio::null())
        .status()
        .map_err(err)?;
    if !status.success() || file.metadata().map_err(err)?.len() > limit {
        return Err(
            "Could not download the agent release. Check your connection and retry.".into(),
        );
    }
    Ok(())
}

fn latest(name: &str, dir: &Path) -> Result<String> {
    let package = match agent(name)?.install {
        Install::Native { package, .. } => package,
        Install::Pinned(pkg) => return Ok(pkg.version.into()),
    };
    let file = dir.join("release.json");
    download(
        &format!("https://registry.npmjs.org/{package}/latest"),
        &file,
        1024 * 1024,
    )?;
    let release: serde_json::Value =
        serde_json::from_slice(&fs::read(file).map_err(err)?).map_err(err)?;
    let next = release["version"].as_str().ok_or("Missing version.")?;
    version(next)?;
    Ok(next.into())
}

#[tauri::command]
pub async fn agent_release(provider: String) -> Result<String> {
    let name = agent(&provider)?.id;
    tauri::async_runtime::spawn_blocking(move || {
        let dir = tempfile::tempdir().map_err(err)?;
        latest(name, dir.path())
    })
    .await
    .map_err(err)?
}

fn stage(name: &str, release: &str, dir: &Path) -> Result<PathBuf> {
    version(release)?;
    let Install::Native {
        archive, member, ..
    } = agent(name)?.install
    else {
        return Err("Expected a native agent.".into());
    };
    let archive = archive(release);
    let bundle = dir.join("release.tgz");
    download(
        &format!("https://registry.npmjs.org/{archive}"),
        &bundle,
        512 * 1024 * 1024,
    )?;
    // Pipe one exact archive member. No archive-controlled paths or symlinks.
    let mut child = Command::new("/usr/bin/tar")
        .env_clear()
        .arg("-xOzf")
        .arg(bundle)
        .arg(member)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(err)?;
    let file = dir.join(name);
    let copied = (|| {
        let mut output = fs::File::create_new(&file).map_err(err)?;
        let limit = 768 * 1024 * 1024;
        let size = std::io::copy(
            &mut child.stdout.take().unwrap().take(limit + 1),
            &mut output,
        )
        .map_err(err)?;
        if size == 0 || size > limit {
            return Err("Invalid agent size.".to_string());
        }
        output.flush().map_err(err)?;
        output
            .set_permissions(fs::Permissions::from_mode(0o500))
            .map_err(err)
    })();
    if copied.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(err)?;
    copied?;
    if !status.success() {
        return Err("Could not unpack this agent release.".into());
    }
    Ok(file)
}

fn idle(state: &Desktop) -> Result<()> {
    if !state.live.lock().unwrap().is_empty()
        || scheduling::slots(&state.db.lock().unwrap())?.used > 0
    {
        return Err("Wait for all running and detached chats to finish before updating.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn update_agent(
    state: State<'_, Shared>,
    app: AppHandle,
    provider: String,
    release: String,
    confirmed: bool,
) -> Result<()> {
    if !confirmed {
        return Err("Confirm the agent update first.".into());
    }
    let adapter = agent(&provider)?;
    let name = adapter.id;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _update = state
            .updates
            .try_write()
            .map_err(|_| "An agent check or update is in progress.")?;
        idle(&state)?;
        let dest = installed(&state, name);
        let root = dest.parent().unwrap();
        fs::create_dir_all(root).map_err(err)?;
        if root.canonicalize().map_err(err)? != root {
            return Err("Invalid agent folder.".into());
        }
        let dir = tempfile::tempdir_in(root).map_err(err)?;
        let bin = match adapter.install {
            Install::Pinned(pkg) => {
                if release != pkg.version {
                    return Err("Unknown agent release.".into());
                }
                let candidate = pkg.stage(dir.path())?;
                let _lock = state
                    .integration
                    .try_lock()
                    .map_err(|_| "Workspace busy. Retry the update.")?;
                idle(&state)?;
                pkg.activate(&candidate, &dest)?
            }
            Install::Native { gate, .. } => {
                let next = version(&release)?;
                if let Ok(path) = state.binary(name) {
                    if let Some(v) = gate.version(&path) {
                        if version(&v)? >= next {
                            return Err("Already up to date. Check again.".into());
                        }
                    }
                }
                if latest(name, dir.path())? != release {
                    return Err("The release changed. Check again before installing.".into());
                }
                let candidate = stage(name, &release, dir.path())?;
                let verified = gate.verify_update(&candidate, &release)?;
                let _lock = state
                    .integration
                    .try_lock()
                    .map_err(|_| "Workspace busy. Retry the update.")?;
                idle(&state)?;
                gate.activate(verified, &dest)?;
                dest
            }
        };
        state.catalog.lock().unwrap().remove(name);
        state.providers.lock().unwrap().insert(name, Ok(bin));
        refresh(&app);
        Ok(())
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_are_numeric_and_agent_names_are_fixed() {
        assert!(version("2.1.10").unwrap() > version("2.1.9").unwrap());
        for input in ["../", "1.2", "1.2.3/../", "1.2.3-beta", "3.1.0.1", "0.3.+1"] {
            assert!(version(input).is_err());
        }
        assert!(agent("other").is_err());
    }
    #[test]
    #[ignore = "Downloads official agents into a disposable directory and runs offline verification"]
    fn verify_downloads() {
        for name in ["codex", "claude"] {
            let dir = tempfile::tempdir().unwrap();
            let release = latest(name, dir.path()).unwrap();
            let path = stage(name, &release, dir.path()).unwrap();
            let gate = crate::verification::Gate::new(name, "", "");
            let candidate = gate.verify_update(&path, &release).unwrap();
            let dest = dir.path().join("active");
            gate.activate(candidate, &dest).unwrap();
            assert_eq!(gate.checked_version(&dest).unwrap(), release);
            println!("Verified {name} {release}");
        }
    }
}
