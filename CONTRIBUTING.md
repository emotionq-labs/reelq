# Contributing to reelq

**English** · [한국어](CONTRIBUTING.ko.md)

reelq follows **Git flow** and **Semantic Versioning**, with the same branch rules as masterq and lyricq.

| Branch | Branches from | Merges into |
|---|---|---|
| `main` (released code, tagged `vX.Y.Z`) | — | — |
| `develop` (open pull requests here) | `main` | — |
| `feature/<name>`, `bugfix/<name>` | `develop` | `develop` |
| `release/<X.Y.Z>` | `develop` | `main` and `develop` |
| `hotfix/<X.Y.Z>` | `main` | `main` and `develop` |

Before you push:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build && uv run scripts/check_spec.py   # needs ffmpeg and network; free
```

- Tests never use the real API. Anything tried there costs money: note it in `docs/HISTORY.md`.
- Price or model changes: update `pricing.rs` / `models.rs`, the `CHECKED` date and the tables in `check_spec.py`.
- Every document exists in English and Korean; change both together.
- Release: bump `version` in `Cargo.toml` on the release branch, add the version to both changelogs, merge into `main`,
  tag `vX.Y.Z`. The tag builds the archives and publishes the GitHub Release.

Contributions are dual licensed under MIT OR Apache-2.0.
