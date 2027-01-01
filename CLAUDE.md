# reelq — project guidelines

Unofficial CLI for the LTX video API (Rust). Sibling of masterq and lyricq.

- `crates/reelq-core`: requests, uploads, job records, estimates, downloads. Never prints or asks.
- `crates/reelq-cli`: arguments, confirmation, output. All paid commands go through `commands::execute`.
- Read `docs/HISTORY.md` before changing how jobs are submitted, and `docs/ROADMAP.md` for what is next. A finished item
  moves from the roadmap to the history in the same change.

## Rules

- **Never call the real API without the owner's approval of the exact command and its estimated cost.** Use `--dry-run`,
  the tests, or `scripts/check_spec.py`.
- A job record is saved before its request is sent, and a retry repeats the same key and body. Keep it that way: this is
  what prevents double billing.
- The API key goes to `api.ltx.io` only. Never to signed URLs, records, messages or arguments.
- Documents are bilingual (`X.md` + `X.ko.md`), changed together. CLI text and code comments are English.
- Before a commit: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
  Workflow and releases: `CONTRIBUTING.md`.
