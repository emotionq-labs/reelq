# Changelog

**English** · [한국어](CHANGELOG.ko.md)

The format follows [Keep a Changelog](https://keepachangelog.com/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2027-01-01

### Added
- `reelq`: every generation, editing, post-production and translation operation of the LTX API (V2).
- Cost estimate and confirmation before paid requests; `--dry-run`, `--json`, exit codes.
- Job records with idempotency keys: `reelq jobs list|status|wait|download`.
- `scripts/check_spec.py`: compares requests and prices with the published API description.
