//! Only pinned bytes or a signed build that passed this process's offline
//! controls may start. No writable trust file, shared credentials or project.
use crate::Result;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    provider: String,
    sha256: String,
    version: String,
    positive: bool,
    private: bool,
    permissions: bool,
}

pub(crate) struct Clearance {
    path: PathBuf,
    digest: String,
    version: String,
}

pub struct Gate {
    provider: &'static str,
    pin: &'static str,
    pinned_version: &'static str,
    current: Mutex<Option<Clearance>>,
    pub recheck: tokio::sync::Notify,
}

fn digest(path: &Path) -> Option<String> {
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() > 768 * 1024 * 1024 {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).ok()?;
    Some(format!("{:x}", hasher.finalize()))
}

impl Gate {
    pub const fn new(
        provider: &'static str,
        pin: &'static str,
        pinned_version: &'static str,
    ) -> Self {
        Self {
            provider,
            pin,
            pinned_version,
            current: Mutex::new(None),
            recheck: tokio::sync::Notify::const_new(),
        }
    }

    // Display only. The launch path always rehashes, including on resume.
    pub fn version(&self, path: &Path) -> Option<String> {
        self.current
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.path == path)
            .map(|c| c.version.clone())
    }

    fn known(&self, path: &Path, hash: &str) -> Option<String> {
        if hash == self.pin {
            return Some(self.pinned_version.into());
        }
        self.current
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.path == path && c.digest == hash)
            .map(|c| c.version.clone())
    }

    pub fn checked_version(&self, path: &Path) -> Result<String> {
        digest(path)
            .and_then(|hash| self.known(path, &hash))
            .ok_or_else(|| {
                // Coalesce simultaneous failed launches. Never replay a prompt
                // after the replacement is cleared.
                self.recheck.notify_one();
                format!(
                    "{} changed. Checking it locally. Retry once verified.",
                    self.provider
                )
            })
    }

    pub fn discover(
        &self,
        paths: Vec<PathBuf>,
        check_updates: bool,
        missing: &str,
    ) -> Result<PathBuf> {
        self.select(paths, check_updates, missing, |path| {
            controls(self.provider, path)
        })
    }

    fn select(
        &self,
        paths: Vec<PathBuf>,
        check_updates: bool,
        missing: &str,
        probe: impl Fn(&Path) -> Result<Report>,
    ) -> Result<PathBuf> {
        let mut tried = HashSet::new();
        let mut unknown = vec![];
        for path in paths.into_iter().filter_map(|p| p.canonicalize().ok()) {
            if !tried.insert(path.clone()) {
                continue;
            }
            let Some(hash) = digest(&path) else { continue };
            if let Some(version) = self.known(&path, &hash) {
                return Ok(self.save(path, hash, version));
            }
            unknown.push((path, hash));
        }
        if tried.is_empty() {
            return Err(missing.into());
        }
        if !check_updates {
            return Err(format!(
                "{} has not passed the privacy check.",
                self.provider
            ));
        }
        let mut error = format!(
            "{} failed the signature or offline privacy check.",
            self.provider
        );
        for (path, hash) in unknown {
            let report = match probe(&path) {
                Ok(report) => report,
                Err(reason) => {
                    error = reason;
                    continue;
                }
            };
            if report.provider == self.provider
                && report.sha256 == hash
                && report.positive
                && report.private
                && report.permissions
                && report.version.split('.').count() == 3
                && report
                    .version
                    .split('.')
                    .all(|v| !v.is_empty() && v.len() <= 8 && v.bytes().all(|b| b.is_ascii_digit()))
                && digest(&path).as_ref() == Some(&hash)
            {
                return Ok(self.save(path, hash, report.version));
            }
        }
        Err(error)
    }

    // Do not replace the current clearance until every check has succeeded.
    pub fn verify_update(&self, path: &Path, expected: &str) -> Result<Clearance> {
        let pending = Gate::new(self.provider, "", "");
        pending.discover(vec![path.to_path_buf()], true, "Missing download.")?;
        let verified = pending
            .current
            .into_inner()
            .unwrap()
            .ok_or("Missing verification.")?;
        if verified.version != expected {
            return Err("Downloaded version does not match.".into());
        }
        Ok(verified)
    }

    pub fn activate(&self, verified: Clearance, destination: &Path) -> Result<()> {
        if digest(&verified.path).as_ref() != Some(&verified.digest) {
            return Err("Download changed after verification.".into());
        }
        fs::rename(verified.path, destination).map_err(crate::err)?;
        self.save(destination.into(), verified.digest, verified.version);
        Ok(())
    }

    fn save(&self, path: PathBuf, digest: String, version: String) -> PathBuf {
        *self.current.lock().unwrap() = Some(Clearance {
            path: path.clone(),
            digest,
            version,
        });
        path
    }
}

fn controls(provider: &str, binary: &Path) -> Result<Report> {
    // Avoid launching Apple's Python shim without Command Line Tools installed.
    let tools = "Offline verification requires Python 3 from Xcode or Command Line Tools.";
    if !Command::new("/usr/bin/xcode-select")
        .env_clear()
        .arg("-p")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Err(tools.into());
    }
    let unavailable = "Could not prepare the offline privacy check.";
    let dir = tempfile::tempdir().map_err(|_| unavailable)?;
    let root = dir.path().canonicalize().map_err(|_| unavailable)?;
    for (name, script) in [
        (
            "verify_providers.py",
            include_str!("../../qa/verify_providers.py"),
        ),
        ("privacy.py", include_str!("../../qa/privacy.py")),
        (
            "claude_privacy.py",
            include_str!("../../qa/claude_privacy.py"),
        ),
    ] {
        fs::write(root.join(name), script).map_err(|_| unavailable)?;
    }
    let output = Command::new("/usr/bin/python3")
        .env_clear()
        .env("HOME", &root)
        .env("TMPDIR", &root)
        .env("PATH", "/usr/bin:/bin")
        .current_dir(&root)
        .args(["-I", "-S", "-B", "verify_providers.py", provider])
        .arg(binary)
        .stdin(Stdio::null())
        .stderr(if cfg!(test) {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .output()
        .map_err(|_| tools)?;
    if !output.status.success() {
        #[cfg(test)]
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
        return Err(format!(
            "{provider} failed the vendor signature or offline privacy check."
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "Incomplete privacy check result.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(path: &Path) -> Report {
        Report {
            provider: "codex".into(),
            sha256: digest(path).unwrap(),
            version: "999.0.1".into(),
            positive: true,
            private: true,
            permissions: true,
        }
    }

    #[test]
    fn changed_download_preserves_current_installation() {
        let dir = tempfile::tempdir().unwrap();
        let gate = Gate::new("codex", "pin", "0.0.1");
        let old = dir.path().join("current");
        let path = dir.path().join("candidate");
        fs::write(&old, "previous").unwrap();
        fs::write(&path, "candidate").unwrap();
        gate.save(old.clone(), digest(&old).unwrap(), "1.0.0".into());
        let candidate = Clearance {
            path: path.clone(),
            digest: digest(&path).unwrap(),
            version: "2.0.0".into(),
        };
        fs::write(path, "changed after testing").unwrap();
        assert!(gate.activate(candidate, &old).is_err());
        assert_eq!(fs::read_to_string(&old).unwrap(), "previous");
        assert_eq!(gate.checked_version(&old).unwrap(), "1.0.0");
    }

    #[tokio::test]
    async fn update_blocks_until_exact_build_passes_all_controls() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("codex");
        fs::write(&path, b"updated binary").unwrap();
        let gate = Gate::new("codex", "unmatched", "1.0.0");
        let candidates = || vec![path.clone()];
        assert!(gate
            .select(candidates(), false, "missing", |_| panic!())
            .is_err());
        assert!(gate.checked_version(&path).is_err());
        assert!(gate
            .select(candidates(), true, "missing", |_| Err("timeout".into()))
            .is_err());
        for issue in 0..6 {
            let result = gate.select(candidates(), true, "missing", |p| {
                let mut r = report(p);
                match issue {
                    0 => r.provider = "claude".into(),
                    1 => r.positive = false,
                    2 => r.private = false,
                    3 => r.permissions = false,
                    4 => r.sha256.clear(),
                    _ => r.version = "1.2.3 debug".into(),
                }
                Ok(r)
            });
            assert!(result.is_err());
            assert!(gate.version(&path).is_none());
            assert!(gate.checked_version(&path).is_err());
        }
        assert!(serde_json::from_str::<Report>(r#"{"version":"1.2.3","positive":true}"#).is_err());
        gate.select(candidates(), true, "missing", |p| {
            assert!(gate.checked_version(p).is_err());
            Ok(report(p))
        })
        .unwrap();
        assert_eq!(gate.version(&path).as_deref(), Some("999.0.1"));
        assert_eq!(gate.checked_version(&path).unwrap(), "999.0.1");
        let other = Gate::new("claude", "unmatched", "1.0.0");
        assert!(other
            .select(candidates(), true, "missing", |p| Ok(report(p)))
            .is_err());
        assert_eq!(gate.checked_version(&path).unwrap(), "999.0.1");
        assert!(gate
            .select(candidates(), true, "missing", |_| panic!(
                "already verified"
            ))
            .is_ok());
        // Drain earlier negative probes, then check the new launch failure
        // wakes the background verifier even if it is between waits.
        tokio::time::timeout(std::time::Duration::from_secs(1), gate.recheck.notified())
            .await
            .unwrap();
        fs::write(&path, b"new bytes, same version").unwrap();
        assert!(gate.checked_version(&path).is_err());
        tokio::time::timeout(std::time::Duration::from_secs(1), gate.recheck.notified())
            .await
            .unwrap();
        assert!(gate
            .select(candidates(), true, "missing", |p| {
                let valid = report(p);
                fs::write(p, b"changed during probe").unwrap();
                Ok(valid)
            })
            .is_err());
        assert!(gate.checked_version(&path).is_err());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn unsigned_candidate_is_never_executed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("codex");
        let sentinel = dir.path().join("unexpected");
        fs::write(
            &path,
            format!("#!/bin/sh\ntouch '{}'\n", sentinel.display()),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(controls("codex", &path).is_err());
        assert!(!sentinel.exists());
    }

    #[test]
    #[ignore = "Offline macOS controls against installed vendor-signed native binaries"]
    fn installed_signed_builds_pass_embedded_controls() {
        for (provider, path) in [
            ("codex", crate::provider::discover().unwrap()),
            ("claude", crate::claude::discover().unwrap()),
        ] {
            let gate = Gate::new(provider, "unmatched", "0.0.0");
            assert!(gate.checked_version(&path).is_err());
            let approved = gate.discover(vec![path.clone()], true, "missing").unwrap();
            assert_eq!(approved, path);
            let version = gate.checked_version(&path).unwrap();
            let expected = match provider {
                "codex" => crate::provider::VERSION,
                _ => crate::claude::VERSION,
            };
            assert_eq!(version, expected);
        }
    }
}
