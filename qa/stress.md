# Ten concurrent tasks

Run from the project root on macOS with Git, Python 3, Rust and the desktop build dependencies installed.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release --locked stress_qa
```

The [test](../src-tauri/src/stress_qa.rs) creates two temporary Git repositories and ten distinct task branches and worktrees. It uses the desktop's Rust admission, SQLite, setup, scheduling, approval and process supervision code. A [synthetic Codex process](codex_fixture.py) waits for a decision in each workspace. No signed-in model request is made. Desktop notifications wake the test instead of a webview.

## Observed on December 17, 2026

- Two processes held approvals and eight tasks waited. The first project had a limit of one and the other inherited the global limit of two.
- Replaying an action in each project created no extra run. Cancelling a waiter in each queue started no provider. Both tasks succeeded on resubmission with fresh action IDs.
- All five tasks in the second project finished while the first project's initial approval remained pending. Once only the capped project remained, one global slot stayed free.
- A temporary SQLite trigger recorded ten distinct provider launches across twelve admitted runs including the two cancellations. Peak registered providers reached two globally and one in the capped project.
- Each task produced one assistant reply and counted 15 synthetic tokens. Both slots returned, all ten process groups exited and all persisted process identities cleared.

This covers simultaneous queued work with two active agents. Native tray interaction, paid model behavior, post-crash detached processes and memory use are separate checks.
