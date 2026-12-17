use crate::{
    workspace::{git, root},
    Result,
};
use std::{fs, path::Path};
use tauri::Url;

fn remote(source: &str, input: &str) -> Result<String> {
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
    let init = || -> Result<String> {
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
            )?;
        } else {
            git(&dest, &["init", "-b", "main"])?;
            git(
                &dest,
                &[
                    "-c",
                    "user.name=Cadence",
                    "-c",
                    "user.email=cadence@localhost",
                    "commit",
                    "--no-gpg-sign",
                    "--allow-empty",
                    "-m",
                    "Initialize project",
                ],
            )?;
        }
        root(&dest)
    };
    init().map_err(|e| format!("{e} Check {} before retrying.", dest.display()))
}

pub struct Import {
    pub path: std::path::PathBuf,
    pub files: Vec<String>,
}

fn ensure_plain(path: &Path) -> Result<()> {
    if path.canonicalize().map_err(crate::err)? != path
        || path.parent().is_none()
        || path
            .ancestors()
            .any(|p| p.join(".git").try_exists().unwrap_or(true))
        || path.join("HEAD").exists() && path.join("objects").exists()
        || std::env::var_os("HOME").is_some_and(|home| Path::new(&home) == path)
    {
        return Err(
            "Select a project folder or an existing Git checkout with at least one commit.".into(),
        );
    }
    Ok(())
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

impl Import {
    pub fn preview(path: std::path::PathBuf) -> Result<Self> {
        ensure_plain(&path)?;
        // A disposable Git directory applies Git's normal ignore rules without
        // adding a .git directory or staging any content in the chosen folder.
        let temp = tempfile::tempdir().map_err(crate::err)?;
        git(temp.path(), &["init", "--bare"])?;
        let files = git(
            &path,
            &[
                "--git-dir",
                temp.path().to_str().ok_or("Invalid temporary path")?,
                "--work-tree",
                ".",
                "ls-files",
                "--others",
                "--exclude-standard",
                "-z",
            ],
        )?;
        let files = check_files(&files)?;
        for file in &files {
            if !fs::symlink_metadata(path.join(file))
                .map_err(crate::err)?
                .is_file()
            {
                return Err(format!(
                    "Exclude links and special files such as {file} before importing."
                ));
            }
        }
        Ok(Self { path, files })
    }
    pub fn initialize(self) -> Result<String> {
        if Self::preview(self.path.clone())?.files != self.files {
            return Err("The file list changed. Select this folder again to review it.".into());
        }
        // Never replace an existing repository. Build Git metadata separately,
        // on the same volume, and publish it only after validating the index.
        let temp = tempfile::Builder::new()
            .prefix(".cadence-")
            .tempdir_in(self.path.parent().unwrap())
            .map_err(crate::err)?;
        git(temp.path(), &["init", "-b", "main"])?;
        let meta = temp.path().join(".git");
        let directory = meta.to_str().ok_or("Invalid temporary path")?;
        let run = |args: &[&str]| {
            let mut all = vec![
                "--git-dir",
                directory,
                "--work-tree",
                ".",
                "--literal-pathspecs",
            ];
            all.extend_from_slice(args);
            git(&self.path, &all)
        };
        for chunk in self.files.chunks(64) {
            let mut args = vec!["add", "--"];
            args.extend(chunk.iter().map(String::as_str));
            run(&args)?;
        }
        let staged = run(&["ls-files", "-z"])?;
        if check_files(&staged)? != self.files {
            return Err("File list changed. Select this folder again.".into());
        }
        run(&[
            "-c",
            "user.name=Cadence",
            "-c",
            "user.email=cadence@localhost",
            "commit",
            "--no-gpg-sign",
            "--allow-empty",
            "-m",
            "Initialize project",
        ])?;
        ensure_plain(&self.path)?;
        let destination = self.path.join(".git");
        // macOS exclusive rename fails even if a concurrent init created an empty folder.
        use std::os::unix::ffi::OsStrExt;
        let from = std::ffi::CString::new(meta.as_os_str().as_bytes()).map_err(crate::err)?;
        let to = std::ffi::CString::new(destination.as_os_str().as_bytes()).map_err(crate::err)?;
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        root(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_folder_import_only_commits_the_confirmed_file_list() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap().join("plain project");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("one"), "here").unwrap();
        fs::write(dir.join(".env"), "private").unwrap();
        assert!(Import::preview(dir.clone()).is_err());
        fs::write(dir.join(".gitignore"), ".env\n").unwrap();
        let first = Import::preview(dir.clone()).unwrap();
        assert_eq!(first.files, [".gitignore", "one"]);
        fs::write(dir.join("two"), "there").unwrap();
        assert!(first.initialize().is_err());
        assert!(!dir.join(".git").exists());
        Import::preview(dir.clone()).unwrap().initialize().unwrap();
        assert_eq!(
            git(&dir, &["ls-tree", "--name-only", "HEAD"]).unwrap(),
            ".gitignore\none\ntwo"
        );
        assert_eq!(git(&dir, &["status", "--porcelain"]).unwrap(), "");
        assert!(Import::preview(dir.clone()).is_err());
    }
    #[test]
    fn project_creation_never_reuses_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = create(dir.path(), "My Project", "new", "").unwrap();
        assert_eq!(root(Path::new(&path)).unwrap(), path);
        for name in ["My Project", "..", "a/b", "--option", ".git", ""] {
            assert!(create(dir.path(), name, "new", "").is_err())
        }
        assert_eq!(
            git(Path::new(&path), &["log", "--format=%s"]).unwrap(),
            "Initialize project"
        );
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
            "–config",
            "file:///etc",
            "ext::command",
            "https://key@host/r",
            "https://host/r?token=1",
            "ssh://-flag/x",
            "git@host:org/ repo",
        ] {
            assert!(remote("url", s).is_err(), "{s}")
        }
        assert!(remote("github", "org/../repo").is_err())
    }
}
