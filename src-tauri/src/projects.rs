use crate::{
    workspace::{checkout_root, git},
    Result,
};
use std::{fs, path::Path};
use tauri::Url;

pub(crate) fn remote(source: &str, input: &str) -> Result<String> {
    let invalid =
        "Use an HTTPS or SSH Git URL without passwords, tokens, query strings or fragments.";
    if input.is_empty()
        || input.len() > 2048
        || input
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return Err(invalid.into());
    }
    if source == "github" {
        let (owner, repo) = input
            .split_once('/')
            .ok_or("Enter a GitHub owner/repository.")?;
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        for part in [owner, repo] {
            if part.is_empty()
                || matches!(part, "." | "..")
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                return Err("Enter a GitHub owner/repository.".into());
            }
        }
        return Ok(format!("https://github.com/{owner}/{repo}.git"));
    }
    if source != "url" {
        return Err("Unknown project source.".into());
    }
    let uri = if let Some((host, path)) = input.strip_prefix("git@").and_then(|s| s.split_once(':'))
    {
        format!("ssh://git@{host}/{path}")
    } else {
        input.to_string()
    };
    let url = Url::parse(&uri).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "https" | "ssh")
        || url.host_str().is_none_or(|s| s.starts_with('-'))
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || (url.username() != "" && !(url.scheme() == "ssh" && url.username() == "git"))
        || url.path().trim_matches('/').is_empty()
    {
        return Err(invalid.into());
    }
    Ok(url.to_string())
}

pub fn create(parent: &Path, name: &str, source: &str, input: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty()
        || name.starts_with(['.', '-'])
        || name.len() > 128
        || name.contains(['/', ':', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err("Choose a plain folder name up to 128 bytes.".into());
    }
    let url = if source == "new" {
        None
    } else {
        Some(remote(source, input.trim())?)
    };
    let dest = parent.join(name);
    fs::create_dir(&dest)
        .map_err(|e| format!("Cannot create {name}. Choose a new folder name. {e}"))?;
    // Claim the directory exclusively. Never remove or repurpose a folder on failure.
    if let Some(url) = url {
        git(
            &dest,
            &[
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.https.allow=always",
                "-c",
                "protocol.ssh.allow=always",
                "-c",
                "core.sshCommand=/usr/bin/ssh -o BatchMode=yes -o StrictHostKeyChecking=yes",
                "clone",
                "--quiet",
                "--no-recurse-submodules",
                "--",
                &url,
                ".",
            ],
        )
        .map_err(|e| format!("{e} Check {} before retrying.", dest.display()))?;

        return checkout_root(&dest);
    }
    folder_path(&dest)
}

pub fn folder_path(path: &Path) -> Result<String> {
    let path = path.canonicalize().map_err(crate::err)?;
    if !path.is_dir()
        || path.parent().is_none()
        || path
            .ancestors()
            .any(|p| p.file_name().is_some_and(|n| n == ".git"))
        || (path.join("HEAD").exists() && path.join("objects").exists())
        || std::env::var_os("HOME").is_some_and(|home| Path::new(&home) == path)
    {
        return Err("Choose a project folder.".into());
    }
    path.into_os_string()
        .into_string()
        .map_err(|_| "Invalid project path.".into())
}

// Only the selected folder counts. Git itself also searches parent folders.
pub fn git_marker(path: &Path) -> Result<Option<fs::FileType>> {
    match fs::symlink_metadata(path.join(".git")) {
        Ok(m) if m.is_dir() || m.is_file() => Ok(Some(m.file_type())),
        Ok(_) => Err("Invalid Git metadata.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn local_stamp(repo: &str) -> Result<Option<String>> {
    Ok(match location(repo)? {
        Location::Local(stamp) => Some(stamp),
        Location::Git(_) => None,
    })
}

pub enum Location {
    Local(String),
    Git(std::path::PathBuf),
}

pub fn location(repo: &str) -> Result<Location> {
    let path = Path::new(repo);
    if folder_path(path)? != repo {
        return Err("Project moved. Select its folder again.".into());
    }
    if git_marker(path)?.is_some() {
        // Verify the root and commit and resolve the common directory in the
        // same Git process. Never reuse a previous turn's filesystem identity.
        match git(
            path,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-common-dir",
                "--verify",
                "HEAD^{commit}",
            ],
        ) {
            Ok(result) => {
                let mut lines = result.split('\n');
                let (Some(root), Some(common), Some(commit), None) =
                    (lines.next(), lines.next(), lines.next(), lines.next())
                else {
                    return Err("Ambiguous Git metadata.".into());
                };
                if Path::new(root).canonicalize().map_err(crate::err)? != path
                    || !Path::new(common).is_absolute()
                    || commit.is_empty()
                {
                    return Err("Select the Git project root.".into());
                }
                return Ok(Location::Git(common.into()));
            }
            // An unborn branch in an empty repository has no base for a worktree.
            // A broken HEAD or other Git failure must not enable direct edits.
            Err(_)
                if checkout_root(path)? == repo
                    && git(path, &["symbolic-ref", "HEAD"])?.starts_with("refs/heads/")
                    && git(path, &["rev-list", "--all", "--max-count=1"])?.is_empty() => {}
            Err(e) => return Err(e),
        }
    }
    crate::cleanup::identity(path).map(Location::Local)
}

pub fn check_files(files: &str) -> Result<Vec<String>> {
    let mut paths = vec![];
    for file in files.split_terminator('\0') {
        let leaf = file.rsplit('/').next().unwrap_or_default().to_lowercase();
        if leaf.is_empty()
            || file.chars().any(char::is_control)
            || matches!(
                leaf.as_str(),
                ".env" | ".netrc" | ".npmrc" | "id_rsa" | "id_ed25519" | "credentials.json"
            )
            || (leaf.starts_with(".env.")
                && !matches!(
                    leaf.as_str(),
                    ".env.example" | ".env.sample" | ".env.template"
                ))
            || [".pem", ".key", ".p12", ".pfx"]
                .iter()
                .any(|ext| leaf.ends_with(ext))
        {
            return Err(format!("Check {file} before proceeding. Exclude private files and nested repositories with .gitignore."));
        }
        paths.push(file.to_string());
    }
    Ok(paths)
}

#[cfg(test)]
pub fn test_repository(parent: &Path) -> String {
    let repo = create(parent, "source", "new", "").unwrap();
    let path = Path::new(&repo);
    git(path, &["init", "-b", "main"]).unwrap();
    git(
        path,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "--allow-empty",
            "-m",
            "base",
        ],
    )
    .unwrap();
    repo
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_projects_leave_existing_files_and_empty_folders_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = create(dir.path(), "My Project", "new", "").unwrap();
        let folder = Path::new(&path);
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
        let stamp = local_stamp(&path).unwrap().unwrap();
        fs::write(folder.join(".env"), "private").unwrap();
        assert_eq!(folder_path(folder).unwrap(), path);
        assert_eq!(local_stamp(&path).unwrap().unwrap(), stamp);
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
        assert!(!folder.join(".git").exists());
        for name in ["My Project", "..", "a/b", "--option", ".git", ""] {
            assert!(create(dir.path(), name, "new", "").is_err())
        }
        fs::create_dir(folder.join(".git")).unwrap();
        assert!(local_stamp(&path).is_err());
        assert!(local_stamp(&test_repository(dir.path())).unwrap().is_none());
    }

    #[test]
    fn only_a_checkout_at_the_selected_folder_enables_git() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = test_repository(tmp.path());
        let root = Path::new(&repo);
        let sub = create(root, "package", "new", "").unwrap();
        assert!(local_stamp(&sub).unwrap().is_some());
        let linked = root.parent().unwrap().join("linked");
        git(
            root,
            &["worktree", "add", "-b", "linked", linked.to_str().unwrap()],
        )
        .unwrap();
        assert!(linked.join(".git").is_file());
        assert!(local_stamp(linked.to_str().unwrap()).unwrap().is_none());
        std::os::unix::fs::symlink(root.join(".git"), Path::new(&sub).join(".git")).unwrap();
        assert!(local_stamp(&sub).is_err());
        fs::rename(root.join(".git"), root.join("saved")).unwrap();
        assert!(git_marker(root).unwrap().is_none());
        assert!(local_stamp(&repo).unwrap().is_some());
    }

    #[test]
    fn empty_repository_opens_without_a_commit_but_broken_head_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = create(tmp.path(), "empty", "new", "").unwrap();
        let path = Path::new(&repo);
        git(path, &["init", "-b", "main"]).unwrap();
        assert!(local_stamp(&repo).unwrap().is_some());
        assert!(crate::workspace::head(&repo).is_err());
        let repo = test_repository(tmp.path());
        let path = Path::new(&repo);
        git(path, &["symbolic-ref", "HEAD", "refs/heads/missing"]).unwrap();
        assert!(local_stamp(&repo).is_err());
    }

    #[test]
    fn clone_https_fixture() {
        clone_check(false);
    }

    #[test]
    #[ignore = "contacts the public Cadence repository on GitHub"]
    fn clone_public_github() {
        clone_check(true);
    }

    fn clone_check(live: bool) {
        // Isolate Git configuration without mutating HOME in parallel tests.
        let Ok(port) = std::env::var("CADENCE_CLONE_TEST_PORT") else {
            let output = std::process::Command::new("/usr/bin/python3")
                .arg("-I")
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../qa/clone.py"))
                .arg(std::env::current_exe().unwrap())
                .arg(std::thread::current().name().unwrap())
                .arg(if live { "live" } else { "local" })
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("Cloned https://"),
                "{}{}",
                stdout,
                String::from_utf8_lossy(&output.stderr)
            );
            print!("{stdout}");
            return;
        };
        let port = port.parse::<u16>().unwrap();
        assert_eq!(port == 0, live);
        let url = format!("https://127.0.0.1:{port}/fixture.git");
        let (source, input, origin) = if live {
            (
                "github",
                "Seann2003/Cadence",
                "https://github.com/Seann2003/Cadence.git",
            )
        } else {
            ("url", url.as_str(), url.as_str())
        };
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path();
        let repo = create(parent, "My Clone", source, input).unwrap();
        let path = Path::new(&repo);
        assert_eq!(path, parent.join("My Clone").canonicalize().unwrap());
        assert_eq!(git(path, &["remote", "get-url", "origin"]).unwrap(), origin);
        assert_eq!(git(path, &["status", "--porcelain"]).unwrap(), "");
        let readme = fs::read_to_string(path.join("README.md")).unwrap();
        assert!(readme.contains("Cadence"));
        assert_eq!(local_stamp(&repo).unwrap(), None);
        let state = crate::Desktop::open(parent.join("app")).unwrap();
        crate::register(&state, &repo).unwrap();
        assert_eq!(
            state.db.lock().unwrap().setting("selected").unwrap(),
            Some(repo.clone())
        );
        let head = crate::workspace::head(&repo).unwrap();
        crate::workspace::create(&repo, &state.trees.join("test"), "test", &head).unwrap();

        assert!(create(parent, "My Clone", source, input).is_err());
        assert_eq!(fs::read_to_string(path.join("README.md")).unwrap(), readme);
        if !live {
            let missing = format!("https://127.0.0.1:{port}/missing.git");
            let error = create(parent, "Missing", "url", &missing).unwrap_err();
            assert!(parent.join("Missing").is_dir());
            assert!(
                error.contains("Check ") && error.contains("Missing"),
                "{error}"
            );
        }
        println!("Cloned {origin} at {head}, registered project and created task worktree");
    }

    #[test]
    fn remote_sources_are_explicit_and_constrained() {
        assert_eq!(
            remote("github", "org/repo.git").unwrap(),
            "https://github.com/org/repo.git"
        );
        assert_eq!(
            remote("url", "git@host:org/repo.git").unwrap(),
            "ssh://git@host/org/repo.git"
        );
        assert!(remote("url", "https://example.org/org/repo").is_ok());
        for s in [
            "--config",
            "file:///etc",
            "ext::command",
            "https://key@host/r",
            "https://host/r?token=1",
            "ssh://-flag/x",
            "git@host:org/ repo",
        ] {
            assert!(remote("url", s).is_err(), "{s}");
        }
        assert!(remote("github", "org/../repo").is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(create(dir.path(), "Invalid", "url", "").is_err());
        assert!(!dir.path().join("Invalid").exists());
    }
}
