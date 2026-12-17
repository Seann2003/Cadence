# Claude Code account usage check

On December 17, 2026 the installed Apple Silicon CLI 2.1.346 returned valid
5-hour and 7-day usage percentages and future reset timestamps for a signed-in
Claude account. Two runs of the Rust test below each read both windows back
from a fresh, in-memory Cadence database. No account identifiers, percentages,
or reset timestamps are recorded here.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release live_claude_limits -- --ignored --nocapture
```

This opt-in test uses the same binary digest check, telemetry opt-outs and
handshake as a no-tools review. It starts the CLI in an empty temporary folder,
with no persisted session, and submits two control messages. Initialization
checks the CLI version, PID, privacy and permissions. The SDK's experimental
`get_usage` request sets `skip_behaviors: true` to skip the local transcript
scan. No user prompt or project files are sent. An independent check of the
same control exchange confirmed a null behavior report, empty model usage and
zero session cost.

The account endpoint reports utilization on a 0–100 scale and ISO 8601 resets.
Streaming turn events use a fraction and Unix seconds. Offline tests exercise
both encodings, unknown windows and expired or missing resets. Other account
types can omit plan limits, and this check makes no assertion about billed turns.
