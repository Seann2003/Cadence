# Cadence coding harnesses

[The Rust registry](src-tauri/src/harness/mod.rs) is the source for the model picker, reviewer menu, permission controls, installation and runtime dispatch. A harness owns its catalog and turn protocol. Cadence owns admission, consent, process identity, workspaces, recovery, review isolation, billing limits and history.

## Adding another harness

1. Register a stable lowercase ID and display name in `harness::ALL`. Select a verified native executable or pinned package and supply the catalog and turn callbacks. Supply the local CLI detection and credential checks in [setup](src-tauri/src/harness/setup.rs) and a supported login method. Discovery must work offline without running unverified executables or reading Keychain secrets. Advertise only supported modes and capabilities. Add an optional icon in [ProviderIcon](src/ProviderIcon.tsx). Unrecognized IDs fail at the Rust boundary.
2. Return validated model identifiers from the catalog. Check the selected model and permission mode again at launch. Run inside the supplied working directory. Use the existing session for a builder follow-up and a fresh session for review. Never retry or switch providers automatically.
3. For JSON-RPC, reuse [rpc.rs](src-tauri/src/harness/rpc.rs). Register the process group before sending input. Keep private reasoning and replayed messages out of previews and history. Terminate and reap the group even after an error or cancellation. Only advertise steering after the session is ready. Review replies never populate a builder thread or trigger task sharing.
4. Add tests for denial, invalid responses, cancel, resume and attribution. Schema v9 stores the sender independently of the message role and accepts new provider IDs without another migration.

## Release checks

- [Cursor](src-tauri/src/harness/cursor.rs) uses the bundled Node runtime and JavaScript from the pinned Darwin arm64 release. The [authentication helper](src-tauri/src/harness/cursor/auth.rs) runs the verified CLI’s browser login and status commands from temporary directories outside the project. The login command runs only on request. After checking a saved login, the host gives ACP the current access token through `CURSOR_AUTH_TOKEN`. The refresh token stays with the CLI. ACP uses an in-memory store and cannot invoke the Keychain helper. The optional environment API key is used only when the login item is absent. ACP model discovery opens an empty session in a temporary directory. The read-only mode selects Ask. Auto selects Agent. The macOS process policy blocks subprocesses and limits writes. Cursor telemetry suppression has not been verified.
- [Kimi](src-tauri/src/harness/kimi.rs) uses Moonshot’s pinned Darwin arm64 directory build. The single-file loader requires a fork. Cadence projects only managed model names and context sizes into an isolated configuration. The provider uses the CLI’s OAuth credential directory. Cadence exposes its own file tools through Wire. A tool denial can still end in a completed model turn.
- [Bundle verification](src-tauri/src/harness/bundle.rs) checks a fixed archive SHA-256 before extraction and hashes the unpacked paths, file contents and symlink targets before activation and launch. Review new versions and repeat the offline checks before changing either pin. Never trust the launcher signature alone.

Run `npm test`, `npm run build` and [the desktop smoke test](qa/desktop.cjs) with Playwright and Chrome. [The synthetic CLI fixture](qa/harness_fixture.py) exercises both transports. To repeat the separate offline startup check, extract the pinned archives into a disposable folder containing `dist-package/node` and `kimi/kimi`, then run the following from the repository root.

```sh
CADENCE_PACKAGES=/path/to/extracted-packages cargo test --release --offline --manifest-path src-tauri/Cargo.toml harness:: -- --include-ignored
```

Offline checks cover both package digests, signed-out Cursor startup, listing sessions with a synthetic token in the sandbox, Kimi Wire initialization and synthetic conversations. A local mock model also exercised the Kimi CLI's external file-tool response format. Signed-in turns, account-specific model catalogs and provider network behavior require separate verification.
