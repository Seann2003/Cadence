# Native window and tray check

Run in a logged-in macOS desktop session with the [build prerequisites](../README.md#build-and-test) installed. Build the frontend first so Tauri embeds the current assets.

```sh
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features tauri/custom-protocol --test lifecycle
```

The [native test](../src-tauri/src/lifecycle_qa.rs) runs the same Tauri entry point on the macOS main thread. It uses an invisible, nonpersistent WebKit window, its own application identifier, a temporary project and database, and a [synthetic Codex process](codex_fixture.py). It sends no model prompts to a provider. Normal builds exclude the fixture override and test entry points.

## Observed December 17, 2026

The original combined build passed three consecutive runs of the uninstrumented test on Apple Silicon. The extended test also passed with a disposable Git worktree. It verified that Cadence rejected an unconfirmed request to bypass permissions and that the WebKit preview displayed a new untracked file before the first turn.

1. A request for approval appeared in WebKit. Closing the window destroyed it while the supervisor kept the original request pending. The native menu bar item displayed an exclamation mark.
2. Invoking the tray's Open handler recreated the window. The same approval key and unsent draft returned. Clicking Deny inside WebKit finished the turn. The app stayed open and rejected a duplicate answer.
3. A second request had a fresh key. Cadence rejected the previous key while that request was pending. With the window closed, the test answered the new request through the supervisor. Both replies were present in SQLite when the app exited automatically.

An earlier integration build timed out waiting for the first approval to render even though the provider was waiting. This did not recur after rebuilding the current frontend and native test together. The test exercises the tray handler directly. It does not click the macOS menu, test physical mouse input or launch a signed-in provider.
