# 변경 이력

[English](CHANGELOG.md) · **한국어**

형식은 [Keep a Changelog](https://keepachangelog.com/)를 따르고 [Semantic Versioning](https://semver.org/)을 사용합니다.

## [Unreleased]

## [0.1.0] - 2027-01-01

### 추가
- `reelq`: LTX API(V2)의 생성·편집·후반 작업·번역 기능 전체.
- 과금 요청 전 예상 비용 표시와 확인, `--dry-run`, `--json`, 종료 코드.
- idempotency key를 담은 작업 기록: `reelq jobs list|status|wait|download`.
- `scripts/check_spec.py`: 요청과 가격을 공개된 API 명세와 비교.
