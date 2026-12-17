# macOS Dictation check

Build the frontend and run the [native lifecycle test](lifecycle.md) in a logged-in macOS desktop session.

```sh
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features tauri/custom-protocol --test lifecycle
```

The [test](../src-tauri/src/lifecycle_qa.rs) restores an unsent draft in a hidden WebKit window, selects part of it, then activates the microphone button. The test build declines recording without requesting access and opens the Dictation fallback. The [native command](../src-tauri/src/dictation.rs) asks AppKit whether a responder exists for `startDictation:`. Test builds compile out action dispatch and force the unavailable-action path. The test checks that the shortcut guidance appears, focus returns to the editor, the selection and draft survive, and the original approval remains pending.

The [frontend smoke test](desktop.cjs) uses a mock command. It checks partial transcripts, stop, cancellation, discarded late events, chat switching and the denied microphone fallback. It clicks the fallback button, then retries with Enter. It verifies that the command sees the same selected text on both attempts and that a successful retry clears the warning without opening the send dialog.

## Observed December 17, 2026

The frontend smoke test passed. Some intermediate native builds timed out before reaching the Dictation step, first while waiting for approval and later while waiting for the initial composer. The harness now waits for the composer before starting a turn and reports the synthetic WebKit page state on failure. The cause of the earlier timeouts is unresolved. After rebuilding with the updated provider code, four consecutive runs passed on Apple Silicon. AppKit reported an available target in the unfocused test window on all four runs.

Neither test accesses a microphone, requests system permissions, changes settings or checks live transcription. A responder can be present even when Dictation is disabled. To check transcription manually in the packaged app, place the caret in a disposable draft, click Record prompt, grant microphone and speech access, speak a short phrase, and press Stop recording. Check the insertion point and confirm that the draft stays unsent.
