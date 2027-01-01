# reelq

[English](README.md) · **한국어**

[LTX 영상 API](https://docs.ltx.io/)를 쓰는 명령줄 도구입니다. 터미널, 스크립트, AI 에이전트에서 영상을 생성·편집·후반 작업·번역합니다.
[masterq](https://github.com/emotionq-labs/masterq), [lyricq](https://github.com/emotionq-labs/lyricq)와 같은 계열입니다. 비공식
도구이며 Lightricks가 만들거나 보증하지 않습니다.

- **비용을 먼저 보여 줍니다.** 과금되는 명령은 모두 예상 비용을 표시하고 확인을 받습니다. 스크립트에서는 `--yes`가 있어야 합니다.
- **두 번 결제하지 않습니다.** 요청을 보내기 전에 기록하고 같은 idempotency key로 재시도하므로, 중단된 명령은 `reelq jobs wait`로
  이어갈 수 있습니다.
- **스크립트에 맞췄습니다.** `--json`은 객체 하나를 출력하고, 종료 코드로 실패 원인을 구분하며, `--dry-run`은 아무것도 보내지 않습니다.

> 요청은 공개된 API 명세와 가짜 서버로 검사했습니다. 실제 API로 확인한 범위는 [docs/HISTORY.ko.md](docs/HISTORY.ko.md)에 있습니다.

## 설치

[GitHub Releases](https://github.com/emotionq-labs/reelq/releases)에서 바이너리를 받거나 Rust stable로 소스에서 설치할 수 있습니다.
예상 비용을 계산할 때 `ffprobe`(ffmpeg에 포함)로 입력을 측정합니다.

```bash
cargo install --path crates/reelq-cli
reelq auth set        # https://console.ltx.io/ 에서 만든 key 붙여넣기(화면에 표시되지 않음)
```

환경변수 `LTX_API_KEY`(또는 `LTXV_API_KEY`)가 저장된 key보다 우선합니다.

## 사용

```bash
reelq text "A lighthouse at dusk, slow push-in" -m ltx-2-3-fast -o lighthouse.mp4
reelq image cover.png "The hair moves in the wind" -r 1080p
reelq audio chorus.wav -i singer.png -p "She sings to the camera"
reelq extend clip.mp4 -d 5 --context 3
reelq reframe clip.mp4 -r 1080x1920
reelq translate run talk.mp4 --to ko,en
reelq jobs list
```

| 명령 | 결과 |
|---|---|
| `text`, `image`, `audio` | 프롬프트, 첫(그리고 마지막) 프레임, 음원으로 만든 새 영상 |
| `retake`, `extend`, `reframe`, `upscale` | 구간 재생성, 길이 연장, 화면비 변경, 해상도 향상 |
| `hdr`, `matte`, `composite`, `shot-edit`, `render` | EXR + HLG, 알파 매트 + 컷아웃, 합성 요소 블렌딩, 스틸 수정을 샷 전체에 적용, 3D 레이아웃 렌더 |
| `translate run` | 요청 한 번으로 번역 영상과 자막 생성 |
| `translate project` / `transcript` / `generate` | 같은 작업을 하되 중간에 대사를 JSON으로 내보내 수정하고 반영 |
| `jobs list` / `status` / `wait` / `download` | 이 컴퓨터에서 시작한 작업 |
| `models` | 해상도, 길이, 단가(오프라인) |

옵션은 `reelq <command> --help`에 있습니다. 입력은 로컬 파일, `https://`, `ltx://` 주소입니다. **로컬 파일은 LTX로 업로드**되며
LTX가 24시간 보관합니다.

### 비용

예상 비용은 프로그램에 들어 있는 [가격표](https://docs.ltx.io/pricing)로 계산합니다. 기준 날짜는 `reelq models`에 나옵니다. 실제 청구액은
LTX가 정합니다. 비용을 예상할 수 없을 때(원격 입력, `ffprobe` 없음)는 `--yes`만으로는 부족하고 `--allow-unknown-cost`도 필요합니다.

### 중단된 작업

터미널을 닫아도 작업은 멈추지 않습니다. LTX의 응답을 받기 전에 연결이 끊긴 경우에도 `reelq jobs wait <이름>`으로 이어갑니다. 결과는 최대
24시간 동안만 받을 수 있습니다. 같은 명령을 다시 실행하면 새 작업이 되므로 주의하세요.

### 종료 코드

| 코드 | 뜻 |
|---|---|
| 0 | 완료 |
| 1 | 그 밖의 오류(네트워크, 거절된 요청) |
| 2 | 잘못된 인자 |
| 3 | API key가 없거나 거절됨 |
| 4 | 작업 실패, 또는 일부 언어 번역 실패 |
| 5 | credit 부족 |
| 6 | 확인 필요(`--yes`) |
| 7 | 대기 시간 초과. 작업은 계속 진행됨 |

### 파일과 환경변수

작업 기록(프롬프트 포함)과 key는 `~/Library/Application Support/reelq`(macOS), `~/.local/share/reelq`(Linux),
`%APPDATA%\reelq`(Windows)에 저장합니다. macOS와 Linux에서는 본인 계정만 읽을 수 있습니다.

| 변수 | 뜻 |
|---|---|
| `REELQ_HOME` | 기록과 key를 둘 다른 폴더 |
| `REELQ_FFPROBE` | `ffprobe` 경로 |

## 라이선스

코드와 기여물에 적용할 라이선스는 [MIT License](LICENSE-MIT)와 [Apache License 2.0](LICENSE-APACHE) 중 선택할 수 있습니다.
LTX 서비스와 모델에는 별도 약관이 적용됩니다.
