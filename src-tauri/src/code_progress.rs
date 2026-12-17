// Read-only working copy view. Unlike Apply, this never snapshots or stages files.
use crate::{err, projects, store::redact, workspace::git, Result, Shared};
use serde::Serialize;
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path},
    time::UNIX_EPOCH,
};
use tauri::State;

#[derive(Serialize)]
struct FileChange {
    path: String,
    added: Option<usize>,
    removed: Option<usize>,
    kind: &'static str,
}
#[derive(Serialize)]
pub struct Progress {
    files: Vec<FileChange>,
    selected: Option<String>,
    patch: String,
    notice: Option<String>,
}

fn allowed(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 4096
        && Path::new(name)
            .components()
            .all(|part| matches!(part,Component::Normal(v) if v!=".git"))
        && projects::check_files(name).is_ok()
        && redact(name) == name
}

fn preview(root: &Path, name: &str) -> Result<String> {
    if !allowed(name) {
        return Err("Private or invalid path.".into());
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK)
        .open(root.join(name))
        .map_err(|_| "File moved or unavailable.")?;
    let meta = file.metadata().map_err(err)?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err("Links and special files are not previewed.".into());
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(256 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() > 256 * 1024 {
        return Err("File exceeds the 256 KB preview limit.".into());
    }
    if bytes.contains(&0) {
        return Err("Binary file.".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "Binary file or unsupported encoding.")?;
    Ok(redact(&text))
}

fn recent(root: &Path, since: u128) -> Result<(Vec<FileChange>, bool)> {
    let mut pending = vec![root.to_owned()];
    let mut files = vec![];
    let mut visited = 0;
    while let Some(dir) = pending.pop() {
        if dir != root
            && (dir.canonicalize().as_ref().ok() != Some(&dir) || dir.join(".git").exists())
        {
            continue;
        }
        for ent in fs::read_dir(dir).map_err(err)?.flatten() {
            visited += 1;
            if visited > 12000 || files.len() >= 500 {
                return Ok((files, true));
            }
            let path = ent.path();
            let Some(name) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
                continue;
            };
            if ent.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = ent.file_type() else { continue };
            if kind.is_dir() {
                if !matches!(
                    ent.file_name().to_str(),
                    Some("node_modules" | "target" | "dist" | "build" | "vendor" | "__pycache__")
                ) {
                    pending.push(path);
                }
            } else if kind.is_file()
                && ent
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .is_some_and(|d| d.as_millis() >= since)
                && allowed(name)
            {
                files.push(FileChange {
                    path: name.into(),
                    added: None,
                    removed: None,
                    kind: "Recent",
                });
            }
        }
    }
    Ok((files, false))
}

fn report(
    root: &Path,
    base: Option<&str>,
    since: Option<u128>,
    requested: Option<String>,
) -> Result<Progress> {
    let mut notice = None;
    let mut files = vec![];
    if let Some(base) = base {
        let stats = git(
            root,
            &[
                "diff",
                "--numstat",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "-z",
                base,
                "--",
            ],
        )?;
        for line in stats.split_terminator('\0') {
            let mut parts = line.splitn(3, '\t');
            let added = parts.next().and_then(|n| n.parse().ok());
            let removed = parts.next().and_then(|n| n.parse().ok());
            let Some(path) = parts.next() else { continue };
            if allowed(path) {
                files.push(FileChange {
                    path: path.into(),
                    added,
                    removed,
                    kind: "Changed",
                });
            } else {
                notice = Some("Some private or unsupported paths are hidden.".into());
            }
        }
        for path in
            git(root, &["ls-files", "--others", "--exclude-standard", "-z"])?.split_terminator('\0')
        {
            if allowed(path) {
                files.push(FileChange {
                    path: path.into(),
                    added: None,
                    removed: None,
                    kind: "New",
                });
            } else {
                notice = Some("Some private or unsupported paths are hidden.".into());
            }
        }
        if files.len() > 500 {
            files.truncate(500);
            notice = Some("Showing the first 500 files.".into());
        }
    } else if let Some(start) = since {
        let (recent, limited) = recent(root, start)?;
        files = recent;
        if limited {
            notice = Some("Reached the local folder scan limit. Some files are hidden.".into());
        }
    } else {
        notice = Some("Start a new turn to track recent files in this folder.".into());
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let selected = requested
        .filter(|s| files.iter().any(|f| &f.path == s))
        .or_else(|| files.first().map(|f| f.path.clone()));
    let mut patch = String::new();
    if let Some(file) = files
        .iter_mut()
        .find(|f| Some(&f.path) == selected.as_ref())
    {
        let result = if let Some(base) = base.filter(|_| file.kind == "Changed") {
            git(
                root,
                &[
                    "--literal-pathspecs",
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-renames",
                    "--no-color",
                    base,
                    "--",
                    &file.path,
                ],
            )
            .map(|s| redact(&s))
        } else {
            preview(root, &file.path).map(|s| {
                if file.kind == "New" {
                    file.added = Some(s.lines().count());
                    s.lines().map(|line| format!("+{line}\n")).collect()
                } else {
                    s
                }
            })
        };
        match result {
            Err(e) => notice = Some(e),
            Ok(s) if s.is_empty() => notice = Some("Empty file or no remaining changes.".into()),
            Ok(s) => patch = s,
        }
    }
    Ok(Progress {
        files,
        selected,
        patch,
        notice,
    })
}

#[tauri::command]
pub async fn code_progress(
    state: State<'_, Shared>,
    id: String,
    file: Option<String>,
) -> Result<Progress> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let task = state.task(&id)?;
        if task.cleaned {
            return Err("This workspace was cleaned up. Open Changes to restore it.".into());
        }
        let root = state.path(&task)?;
        let since = if task.local {
            state
                .db
                .lock()
                .unwrap()
                .setting(&format!("progress-since:{id}"))
                .map_err(err)?
                .and_then(|v| v.parse().ok())
        } else {
            None
        };
        report(
            &root,
            (!task.local).then_some(task.base.as_str()),
            since,
            file,
        )
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shows_edits_and_new_files_without_staging_or_following_links() {
        let dir = tempfile::tempdir().unwrap();
        let path = projects::test_repository(dir.path());
        let root = Path::new(&path);
        fs::write(root.join("old"), "first\n").unwrap();
        git(root, &["add", "old"]).unwrap();
        git(
            root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-m",
                "base",
            ],
        )
        .unwrap();
        fs::write(root.join("old"), "second\n").unwrap();
        fs::write(root.join("new file"), "fresh\n").unwrap();
        fs::write(root.join(".env"), "private").unwrap();
        std::os::unix::fs::symlink(root.join(".env"), root.join("link")).unwrap();
        let run = |file: &str| report(root, Some("HEAD"), None, Some(file.into())).unwrap();
        assert!(run("old").patch.contains("+second"));
        assert_eq!(run("new file").patch, "+fresh\n");
        assert!(run("link").patch.is_empty());
        assert!(run(".env").files.iter().all(|f| f.path != ".env"));
        assert!(git(root, &["diff", "--cached"]).unwrap().is_empty());
        assert!(preview(root, "../x").is_err());
        let local = report(root, None, Some(0), Some("old".into())).unwrap();
        assert_eq!(local.patch, "second\n");
        assert!(local.files.iter().all(|f| f.path != "link"));
    }
}
