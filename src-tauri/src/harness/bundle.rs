//! An interpreter signature cannot authenticate its scripts. Pin both the
//! download and the complete extracted tree, including symlink targets.
use crate::{err, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub struct Bundle {
    pub recheck: tokio::sync::Notify,
    pub version: &'static str,
    pub url: &'static str,
    pub archive_hash: &'static str,
    pub tree_hash: &'static str,
    pub directory: &'static str,
    pub executable: &'static str,
}

fn hash(path: &Path) -> Result<[u8; 32]> {
    let mut h = Sha256::new();
    let mut f = fs::File::open(path).map_err(err)?;
    std::io::copy(&mut f, &mut h).map_err(err)?;
    Ok(h.finalize().into())
}
fn tree(root: &Path) -> Result<String> {
    let mut paths = vec![];
    let mut dirs = vec![root.to_owned()];
    let mut total = 0u64;
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).map_err(err)? {
            let entry = entry.map_err(err)?;
            let path = entry.path();
            let meta = entry.metadata().map_err(err)?;
            total = total.saturating_add(meta.len());
            if paths.len() >= 20000 || total > 1024 * 1024 * 1024 {
                return Err("Agent package is too large.".into());
            }
            if meta.is_dir() {
                dirs.push(path.clone())
            }
            paths.push(path);
        }
    }
    paths.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
    let mut h = Sha256::new();
    for path in paths {
        h.update(
            path.strip_prefix(root)
                .map_err(err)?
                .as_os_str()
                .as_encoded_bytes(),
        );
        h.update([0]);
        let kind = path.symlink_metadata().map_err(err)?.file_type();
        if kind.is_symlink() {
            h.update(b"L");
            h.update(
                fs::read_link(&path)
                    .map_err(err)?
                    .as_os_str()
                    .as_encoded_bytes(),
            );
            h.update([0]);
        } else if kind.is_dir() {
            h.update(b"D")
        } else if kind.is_file() {
            h.update(b"F");
            h.update(hash(&path)?)
        } else {
            return Err("Unexpected agent package entry.".into());
        }
    }
    Ok(format!("{:x}", h.finalize()))
}
impl Bundle {
    pub async fn verify(&'static self, bin: &Path) -> Result<()> {
        let binary = bin.to_owned();
        let checked = tauri::async_runtime::spawn_blocking(move || self.check(&binary))
            .await
            .map_err(err)?;
        if checked.is_err() {
            self.recheck.notify_one()
        }
        checked
    }

    pub fn check(&self, bin: &Path) -> Result<()> {
        let root = bin.parent().ok_or("Missing package.")?;
        if bin.file_name() != Some(self.executable.as_ref())
            || root.canonicalize().map_err(err)? != root
            || tree(root)? != self.tree_hash
        {
            return Err(
                "Agent package changed. Reinstall the verified release in Agent updates.".into(),
            );
        }
        Ok(())
    }
    pub fn discover(&self, managed: &Path, name: &str) -> Result<PathBuf> {
        let bin = managed.join(self.version).join(self.executable);
        if !bin.exists() {
            return Err(format!("Cadence needs a verified copy of {name}."));
        }
        self.check(&bin)?;
        Ok(bin)
    }
    pub fn stage(&self, dir: &Path) -> Result<PathBuf> {
        let archive = dir.join("release.tgz");
        crate::updates::download(self.url, &archive, 512 * 1024 * 1024)?;
        let digest = hash(&archive)?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if digest != self.archive_hash {
            return Err("Agent download checksum mismatch.".into());
        }
        // Only the exact reviewed archive gets to the extractor.
        let status = Command::new("/usr/bin/tar")
            .env_clear()
            .current_dir(dir)
            .args(["-xzf", "release.tgz"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(err)?;
        if !status.success() {
            return Err("Unable to unpack agent.".into());
        }
        let root = dir.join(self.directory);
        self.check(&root.join(self.executable))?;
        Ok(root)
    }
    pub fn activate(&self, root: &Path, managed: &Path) -> Result<PathBuf> {
        fs::create_dir_all(managed).map_err(err)?;
        if managed.canonicalize().map_err(err)? != managed {
            return Err("Invalid agent folder.".into());
        }
        let dest = managed.join(self.version);
        self.check(&root.join(self.executable))?;
        if dest.exists() {
            // Same-volume atomic swap. Retain the old tree until activation succeeds.
            use std::ffi::CString;
            let a = CString::new(root.as_os_str().as_encoded_bytes()).map_err(err)?;
            let b = CString::new(dest.as_os_str().as_encoded_bytes()).map_err(err)?;
            if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
                return Err(err(std::io::Error::last_os_error()));
            }
        } else {
            fs::rename(root, &dest).map_err(err)?
        }
        Ok(dest.join(self.executable))
    }
}

#[test]
fn integrity_covers_modules_and_links() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("module");
    fs::write(&p, "one").unwrap();
    let a = tree(d.path()).unwrap();
    fs::write(&p, "two").unwrap();
    assert_ne!(a, tree(d.path()).unwrap());
    let link = d.path().join("link");
    std::os::unix::fs::symlink("module", &link).unwrap();
    let b = tree(d.path()).unwrap();
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("other", &link).unwrap();
    assert_ne!(b, tree(d.path()).unwrap());
}
