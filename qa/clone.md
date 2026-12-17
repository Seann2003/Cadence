# HTTPS project clones

Run these checks from the project root on macOS with the desktop build dependencies, Apple Git, Python 3 and OpenSSL installed.

The regular suite uses [a loopback HTTPS fixture](clone.py). It creates a synthetic Git repository, serves its Git metadata on 127.0.0.1 and trusts a temporary certificate only in the test's disposable Git configuration. TLS verification stays enabled.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release --offline --locked --bin cadence projects::tests
```

The optional live check makes an anonymous HTTPS clone of the public Cadence repository. Cargo's `--offline` flag applies to dependency resolution. This test still needs access to GitHub.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --release --offline --locked --bin cadence projects::tests::clone_public_github -- --exact --ignored --nocapture
```

Both [tests](../src-tauri/src/projects.rs) run the desktop clone, registration and worktree code in a child process with an isolated home, credential helpers cleared and prompts disabled. They check the canonical folder path, origin, clean checkout, README, Git project detection, selected project and a new task worktree. Reusing the same destination must leave its files intact. The loopback check also verifies that a missing repository leaves the new folder in place and reports where to inspect it.

## Observed on December 17, 2026

Both checks passed on Apple Git 2.50.1. The GitHub shorthand `Seann2003/Cadence` resolved to `https://github.com/Seann2003/Cadence.git` and checked out `81ba42dc2ecb0660f803b10e775f05c5ec37fce0`. The live check follows the current default branch.

These checks start after folder selection. They exclude native picker interaction, SSH, private repositories and saved credentials.
