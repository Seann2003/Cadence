# Live conversation checks

On December 17, 2026, signed-in Codex 0.177.4 with `gpt-6-luna` and Claude
Code 2.1.346 with `haiku` each completed a two-turn read-only conversation
at standard speed on Apple Silicon.

The test uses Cadence’s Rust submission path, temporary SQLite database and
an empty disposable local project. It grants Claude access only to that
project for the Claude check. The first turn asks the provider to remember
a random code and answer READY. The second starts a new CLI process and
asks for the code without repeating it. Both providers returned the exact
answers, retained the session ID, increased the recorded token total after
each turn and finished with the task folder empty and the run released.
The checks cover the supervisor and real provider processes. They do not
exercise the WebView, write permissions, Fast mode or billing accuracy.

## Issues found during the first two Codex attempts

- The initial reply passed, but the folder was no longer empty. A separate
  reproduction without a model prompt showed a configured MCP helper writing
  `.expect/logs.md` and `.expect/.gitignore` on exit. Codex’s read-only
  sandbox does not constrain every helper. Cadence now disables hooks, plugins
  and apps on read-only, review and account-probe launches. For read-only
  tasks and reviews it also disables configured MCP servers by name and
  requires the thread to confirm isolation before sending any prompt.
  Supervised Codex tasks retain their configured extensions. Global provider
  settings are unchanged.
- A subsequent run reached **Check workspace** while the process group
  was still present after the CLI leader exited. Cadence now briefly waits
  for helpers before its final ownership check. If the group remains, the
  workspace stays locked. The fresh two-turn check then passed.

## Repeating a check

Each command below authorizes **up to two real model turns** using the
signed-in account, which can consume quota or incur charges. Cargo's
offline flag only applies to Rust dependencies. Providers access the
network and may retain session history after the local test files are
removed. Run one command per provider from the repository root.

```sh
CADENCE_LIVE_TURNS=codex cargo test --manifest-path src-tauri/Cargo.toml --release --locked --offline live_qa::conversation -- --exact --ignored --nocapture
CADENCE_LIVE_TURNS=claude cargo test --manifest-path src-tauri/Cargo.toml --release --locked --offline live_qa::conversation -- --exact --ignored --nocapture
```

The test refuses a missing opt-in or unavailable model and does not switch
providers or retry a failed turn automatically.

## Delegated turns

The opt-in [native supervisor test](../src-tauri/src/live_qa.rs) uses a fresh empty read-only folder, a new database and a single helper allowance. It checks the reported result and accounting on completion, requests Stop when a child appears in the cancellation case and tests the failure path with a one-token limit. The limit case asks only for a short reply. All cases verify an empty folder and released slots.

Each invocation sends **one billable lead turn** and can start a helper. Set the provider to `codex` or `claude` and the case to `complete`, `cancel` or `limit` only when authorized.

```sh
CADENCE_LIVE_AGENT=codex CADENCE_AGENT_CASE=complete cargo test --release --locked --offline --manifest-path src-tauri/Cargo.toml --bin cadence live_qa::delegated_turn -- --ignored --exact --nocapture
```

On December 17, 2026 all six runs passed on Apple Silicon. The lead models were Codex `gpt-6-luna` and Claude `haiku`.

| Case | Codex tokens reported | Claude tokens reported |
| --- | ---: | ---: |
| Completed with one helper | 47,721 | 22,156 |
| Cancelled during delegation | Unknown | 7,864 |
| Stopped at first report over one token | 15,737 | 7,821 |

Token reports measure what reached the supervisor. They cannot establish the final charge, especially for cancelled requests. No helper was asked to change files or run a shell. Approval routing uses the offline fixture.
