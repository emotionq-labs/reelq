# 이력

[English](HISTORY.md) · **한국어**

## GitHub 저장소

공개 저장소는 EmotionQ Labs의 Git flow 정책을 따른다. 기본 브랜치는 `develop`이다. `main`과 `develop`에 병합하려면
pull request를 열고 대상 브랜치의 최신 변경을 반영한 뒤 Linux, macOS, Windows 테스트와 `branch-policy` 검사를
통과해야 한다. GitHub에서 pull request는 merge commit으로 병합한다.

## 실제 API로 확인한 것

아직 없음. 모든 기능은 가짜 서버 테스트와 `scripts/check_spec.py`로만 확인했다.

## 설계 메모

- **제출.** 기록(key, 경로, 본문)을 먼저 저장한다. timeout과 5xx는 같은 key와 같은 바이트로 재시도하고, 429는 `Retry-After`만큼 기다린다.
  그래도 실패하면 기록이 `submitting`으로 남고 `jobs wait`가 다시 보낸다. LTX는 작업 상태를 *최대* 24시간 보관하며 더 일찍 지울 수 있고, 그
  뒤에는 key가 새것으로 취급된다. 그래서 한 시간이 지나면 `jobs wait`가 다시 보내기 전에 확인받는다.
- **업로드.** 서명된 URL은 객체를 한 번만 만들 수 있어(`x-goog-if-generation-match: 0`) 재시도마다 새 URL을 받는다.
- **다운로드.** 결과 주소는 한 시간 뒤 만료된다. 다운로드가 실패하면 작업 상태를 다시 조회해 새 주소를 받는다. 이름 충돌은 결제 전에는 거절하고
  결제 후에는 번호를 붙인다. 결제한 결과는 버리지 않는다.
- **입력 제한**(프레임 수, 크기)은 LTX가 바꿀 수 있어 경고만 한다. 값이 정해진 옵션은 오류로 처리한다.
- **HDR 단가**는 2027-01-01부터 두 배가 된다. 가격표에 시간대가 없어 reelq는 00:00 UTC에 바꾼다.
- `REELQ_API_BASE`는 테스트용이며 `http://127.0.0.1:<port>`만 받는다.
