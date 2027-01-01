# reelq 기여 가이드

[English](CONTRIBUTING.md) · **한국어**

reelq는 **Git flow**와 **Semantic Versioning**을 따르며, 브랜치 규칙은 masterq·lyricq와 같습니다.

| 브랜치 | 분기 | 병합 대상 |
|---|---|---|
| `main` (릴리스된 코드, `vX.Y.Z` 태그) | — | — |
| `develop` (pull request 대상) | `main` | — |
| `feature/<name>`, `bugfix/<name>` | `develop` | `develop` |
| `release/<X.Y.Z>` | `develop` | `main`, `develop` |
| `hotfix/<X.Y.Z>` | `main` | `main`, `develop` |

push 전에:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build && uv run scripts/check_spec.py   # ffmpeg와 네트워크 필요, 무료
```

- 테스트는 실제 API를 쓰지 않습니다. 실제 API로 시험하면 비용이 들며, 그 내용은 `docs/HISTORY.ko.md`에 적습니다.
- 가격이나 모델이 바뀌면 `pricing.rs` / `models.rs`, `CHECKED` 날짜, `check_spec.py`의 표를 함께 고칩니다.
- 모든 문서는 영어와 한국어로 있으며 함께 고칩니다.
- 릴리스: 릴리스 브랜치에서 `Cargo.toml`의 `version`을 올리고 두 changelog에 버전을 추가한 뒤 `main`에 병합하고 `vX.Y.Z` 태그를
  붙입니다. 태그가 압축 파일을 빌드하고 GitHub Release를 게시합니다.

기여물은 MIT OR Apache-2.0 이중 라이선스로 제공됩니다.
