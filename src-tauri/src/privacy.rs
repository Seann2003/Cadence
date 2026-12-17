//! On-demand TCP peer snapshots. No DNS requests, connection history, packet
//! contents or process arguments. The renderer never supplies a PID.
use crate::{err, recovery, store::Db, Result, Shared};
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashMap},
    net::SocketAddr,
    os::unix::ffi::OsStrExt,
    path::Path,
    time::Duration,
};
use tauri::State;
use tokio::{process::Command, time::timeout};
use uuid::Uuid;

struct Leader {
    pid: i32,
    stamp: String,
    provider: String,
}

impl Leader {
    fn verified(&self, boot: Uuid, executable: &Path) -> bool {
        if recovery::identity(self.pid, boot).as_deref() != Some(&self.stamp) {
            return false;
        }
        // Setup runs under the same task ID and has its own process stamp.
        // Include the CLI itself only, never that shell or a tool it launched.
        let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: proc_pidpath writes at most the supplied buffer size.
        let len = unsafe {
            libc::proc_pidpath(self.pid, buffer.as_mut_ptr().cast(), buffer.len() as u32)
        };
        len > 0 && buffer.get(..len as usize) == Some(executable.as_os_str().as_bytes())
    }
}

fn candidates(db: &Db) -> Result<Vec<Leader>> {
    let mut stmt =
        db.0.prepare(
            "SELECT pid,process_stamp,coalesce(running_provider,provider)
         FROM tasks WHERE pid IS NOT NULL AND process_stamp IS NOT NULL
         AND status IN ('Starting','Running','Approval','Detached')",
        )
        .map_err(err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Leader {
                pid: r.get(0)?,
                stamp: r.get(1)?,
                provider: r.get(2)?,
            })
        })
        .map_err(err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(err)
}

#[derive(Serialize, Default)]
pub struct Observation {
    inspected: usize,
    skipped: usize,
    peers: BTreeSet<(String, SocketAddr)>,
}

fn parse(bytes: &[u8], allowed: &HashMap<i32, String>) -> Result<BTreeSet<(String, SocketAddr)>> {
    let invalid = "Could not read the socket snapshot.";
    let mut peers = BTreeSet::new();
    let mut provider = None;
    for line in std::str::from_utf8(bytes).map_err(|_| invalid)?.lines() {
        if let Some(value) = line.strip_prefix('p') {
            let pid = value.parse::<i32>().map_err(|_| invalid)?;
            provider = allowed.get(&pid);
        } else if let (Some(provider), Some(value)) = (provider, line.strip_prefix('n')) {
            let (_, peer) = value.split_once("->").ok_or(invalid)?;
            peers.insert((
                provider.clone(),
                peer.parse::<SocketAddr>().map_err(|_| invalid)?,
            ));
        }
    }
    Ok(peers)
}

async fn observe(leaders: &[Leader], paths: &crate::Providers) -> Result<Observation> {
    if leaders.is_empty() {
        return Ok(Observation::default());
    }
    let boot = recovery::boot()?;
    let verified = |leader: &Leader| {
        let path = paths
            .get(leader.provider.as_str())
            .and_then(|p| p.as_deref().ok());
        path.is_some_and(|path| leader.verified(boot, path))
    };
    let targets = leaders.iter().filter(|l| verified(l)).collect::<Vec<_>>();
    if targets.is_empty() {
        return Ok(Observation {
            skipped: leaders.len(),
            ..Default::default()
        });
    }
    let ids = targets
        .iter()
        .map(|l| l.pid.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let result = timeout(
        Duration::from_secs(3),
        Command::new("/usr/sbin/lsof")
            .env_clear()
            .args([
                "-nP",
                "-a",
                "-p",
                &ids,
                "-iTCP",
                "-sTCP:ESTABLISHED",
                "-Fpn",
            ])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "Checking connections timed out.")?
    .map_err(|_| "Could not run the macOS connection check.")?;
    // lsof returns 1 for an empty selection. Never show a failed scan as clean.
    if !result.stderr.is_empty()
        || !(result.status.success() || result.status.code() == Some(1) && result.stdout.is_empty())
    {
        return Err("macOS could not complete the connection check.".into());
    }
    // Discard results if a process vanished, changed executable or was replaced
    // between selection and the lsof snapshot.
    let allowed: HashMap<_, _> = targets
        .into_iter()
        .filter(|l| verified(l))
        .map(|l| (l.pid, l.provider.clone()))
        .collect();
    Ok(Observation {
        inspected: allowed.len(),
        skipped: leaders.len() - allowed.len(),
        peers: parse(&result.stdout, &allowed)?,
    })
}

#[tauri::command]
pub async fn connections(state: State<'_, Shared>) -> Result<Observation> {
    let leaders = candidates(&state.db.lock().unwrap())?;
    let paths = state.providers.lock().unwrap().clone();
    observe(&leaders, &paths).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::process::CommandExt, process::Stdio};
    use tokio::net::TcpListener;

    #[test]
    fn numeric_endpoints_are_deduplicated_and_unverified_processes_discarded() {
        let allowed = HashMap::from([(3, "claude".into())]);
        let sample = b"p3\nf2\nn[::1]:3->[::1]:80\nf4\nn[::1]:7->[::1]:80\n\
                       p4\nn127.0.0.1:4->127.0.0.1:999\n";
        assert_eq!(
            parse(sample, &allowed).unwrap(),
            BTreeSet::from([("claude".into(), "[::1]:80".parse().unwrap())])
        );
        assert!(parse(b"p3\nn127.0.0.1:4->example.invalid:80\n", &allowed).is_err());
    }

    #[tokio::test]
    async fn loopback_probe_rejects_stale_identity_and_wrong_executable() {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let peer = server.local_addr().unwrap();
        let executable = Path::new("/usr/bin/nc");
        let mut child = std::process::Command::new(executable)
            .args(["-4", "127.0.0.1", &peer.port().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let (socket, _) = timeout(Duration::from_secs(5), server.accept())
            .await
            .unwrap()
            .unwrap();
        let db = Db::open(Path::new(":memory:")).unwrap();
        db.0.execute("INSERT INTO projects VALUES('project')", [])
            .unwrap();
        db.prepare("id", "project", "abc", "task", 0).unwrap();
        db.0.execute(
            "UPDATE tasks SET status='Running',running_provider='claude'",
            [],
        )
        .unwrap();
        recovery::register(&db, "id", child.id()).unwrap();
        let mut leaders = candidates(&db).unwrap();
        let sample = observe(
            &leaders,
            &crate::Providers::from([("claude", Ok(executable.to_owned()))]),
        )
        .await;
        let shell = observe(
            &leaders,
            &crate::Providers::from([("claude", Ok("/bin/sh".into()))]),
        )
        .await
        .unwrap();
        leaders[0].stamp.push('0');
        let stale = observe(
            &leaders,
            &crate::Providers::from([("claude", Ok(executable.to_owned()))]),
        )
        .await
        .unwrap();
        drop(socket);
        let _ = child.kill();
        child.wait().unwrap();
        let sample = sample.unwrap();
        assert_eq!(sample.inspected, 1);
        assert_eq!(sample.peers, BTreeSet::from([("claude".into(), peer)]));
        assert_eq!(
            serde_json::to_value(&sample).unwrap()["peers"][0][1],
            peer.to_string()
        );
        for skipped in [shell, stale] {
            assert_eq!(skipped.skipped, 1);
            assert!(skipped.peers.is_empty());
        }
    }
}
