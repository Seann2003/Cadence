# Offline provider update checks

Cadence checks Codex and Claude Code independently. The original tested builds
have built-in SHA-256 pins. A different native executable must pass the embedded
checks before Cadence can start or resume a session, fetch models, or refresh
usage with it. Cadence records passing updates in memory for this launch only.
It rehashes each executable before use and compares the handshake version with
the verified version. An executable change detected before launch triggers a fresh check for that provider. Cadence leaves the blocked action for the user to retry. **Provider and privacy → Recheck providers** refreshes both installations on demand. A failure leaves that
provider unavailable and never switches the task to another provider.

## Reproduce on macOS

Use Python 3 from Xcode or Command Line Tools. The update checks require
`sandbox-exec`, `codesign` and the native Mach-O executable. An npm launcher or
shell alias cannot be verified as a native binary.

```sh
/usr/bin/python3 -I -S -B qa/verify_providers.py codex /absolute/path/to/native/codex
/usr/bin/python3 -I -S -B qa/verify_providers.py claude /absolute/path/to/native/claude
```

Success produces a JSON report with the provider, version, SHA-256 and control
results. A manual run never registers a trust exception in Cadence. The app
embeds the probe scripts and runs them from a private temporary directory.

The normal Rust suite simulates missing, pending and failed controls,
incorrect versions and hashes, replacement during and after a check, and
independent provider clearance. It also exercises rejection of an unsigned
executable. With both pinned CLIs installed, force the update path for both
through the actual embedded scripts using the following command.

```sh
cargo test --release --offline --manifest-path src-tauri/Cargo.toml --bin cadence verification:: -- --include-ignored
```

## Observed on December 17, 2026

The embedded checks passed on Apple Silicon using Codex 0.177.4 and Claude Code 2.1.346 with the pin deliberately set to a mismatch in the test. An earlier run under load timed out. The Codex probe now allows 25 seconds per operation within the 90-second overall check. Repeated release runs passed. The tests simulated an upgrade with the installed binaries and did not install a different release.

## Cadence-managed installations

**Agent updates** checks stable versions on demand. The installer streams the exact native Apple Silicon executable from the official npm package into a temporary file. It checks the vendor, offline behavior, reported version and digest before an atomic rename. The original terminal CLI is untouched. To verify the download and install path using disposable folders, run the following test. It downloads both agents and uses synthetic offline controls.

```sh
cargo test --release --locked --manifest-path src-tauri/Cargo.toml --bin cadence updates::tests::verify_downloads -- --ignored --nocapture
```

## Coverage and limits

- A private copy must satisfy the vendor's Apple Developer ID team and signing
  identifier before execution. The copy and installed binary are hashed again
  after the checks. Missing tools or a timeout block the candidate.
- The probes use disposable homes, synthetic content, no inherited credentials
  and a sandbox allowing outbound traffic only to the test collector's
  loopback port. The sandbox denies process forks, Keychain CLI execution,
  security service lookups, file data reads under `/Users`, and writes outside
  the probe home except `/dev/null`.
- Both providers must send logs, metrics and traces to the local collector
  with exporters enabled and send none with opt-outs. Codex starts ephemeral
  workspaces and checks workspace-write and read-only policies without a model
  turn. Its blocked WebSocket preconnect may print an error in manual runs.
- Claude uses a synthetic local Messages endpoint and a fake key. Checks
  cover supervised writes, approval and denial, disabled project hooks,
  read-only resume, review isolation and per-turn accounting.
- These checks cover specific controls in an isolated configuration. They
  cannot establish every network destination, managed policy effect, account
  behavior, or compatibility with future provider protocols. The installed
  CLI's actual startup and permission checks still run before use.
