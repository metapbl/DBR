<!-- metarche -->
# DBR — 대진여객 버스 운행기록 수집 프로그램

대진여객 노선 버스의 출발·종료 시각을 서울시 API로 기록해 엑셀과 분석 파일을 만드는 데스크톱 프로그램. 파이썬 v1.60을 Rust로 옮기는 중. 자세한 것은 docs/PRD.md.

## 구조
- `crates/dbr-core/` — 판정·저장·분석 (화면 없음, 자동 테스트 대상)
- `crates/dbr/` — egui 화면과 실행 파일
- `assets/` — 실행 파일에 넣는 아이콘·이미지(include_bytes!)와 원본 디자인 파일
- `docs/images/` — README용 캡처·GIF (실행 파일에 안 들어감)
- `DJ_Bus_Drive_Recorder_v1_60.py` — 파이썬 원본, 동작의 기준. 주석의 【번호】로 위치를 찾는다
- `dbr.example.ini` — 설정 파일 형식 (실제 ini는 읽지 않는다)

## 명령
- 전체 테스트: `cargo test --workspace` (작업마다, 기준 120초)
- 빠른 확인: `cargo check -p dbr-core` · 테스트 하나: `cargo test -p dbr-core {이름 일부}`
- 파일별 점검: 편집 뒤 `.metarche/hooks/check.ps1`이 실행 (`rustfmt --check --edition 2024`)
- 끝 점검: `cargo clippy --workspace --all-targets --config 'build.warnings="deny"'` (`.metarche/hooks/finish.ps1`이 답을 끝낼 때 실행)
- 서식: `cargo fmt --all` (설정 파일은 바꾸지 않는다)
- 의존성 취약점: `cargo audit`
- 먼저 묻고 실행: `cargo update`, `cargo clean`, `cargo build --release`, `cargo install`, `git push`, 기록 엑셀 삭제·덮어쓰기 (D037)

## 이 프로젝트 규칙
- 파이썬 `.py`는 CRLF다. `sed -i`로 고치지 말고 Edit 도구나 `newline=""`로 쓰고 `file`로 확인한다. (R§4 T1)
- 동작을 옮기거나 바꿀 때는 원본의 해당 【번호】를 먼저 읽는다. 문서에 없는 세부는 원본이 정의다. (PRD §2.1)
- `_완료`의 노선 분석 탭은 바퀴당 한 행(D103)이고, 바퀴별 운행·휴식·교대·판정과 불법 횟수는 대진여객운행분석기 v2.4와 같아야 한다(교대 회차가 없는 노선은 예외로 판정하지 않는다, D136). v2.4 배치(`RouteSheet::cells`)는 기준 파일 비교 테스트로 남기고, 판정을 바꾸면 두 테스트로 확인한다. (D004, D092, D093, D103)
- `_완료`는 덮어쓰지 않는다. 쓰기는 임시 이름에 쓴 뒤 이름 바꾸기. (D014)
- 인증키는 로그·파일·화면·오류 메시지(URL 포함)에 남기지 않는다. 보관은 keyring만. (D014, D032)
- 핵심 로직은 `dbr-core`에, 화면 코드는 `dbr`에. 화면 스레드에서 네트워크·파일 작업을 하지 않는다. (D024, D025)
- `assets/`의 `bus.png`·`bus.psd`·`img_opentype01.jpg`는 사용자 원본이다. 고치지 않는다.
- 의존성 추가, `cargo update`, feature 변경은 먼저 말한다. 추가는 `cargo add`. lockfile은 `cargo update -p {crate} --precise {버전}`으로만. (D034)
- `RUSTFLAGS`·feature·profile을 셸에서 바꾸지 않는다. release 빌드는 요청받을 때만.
- crate API는 docs.rs나 `cargo doc --no-deps`로 확인한다. 기억한 시그니처를 믿지 않는다.
- 경고나 실패하는 테스트가 원래 있었다고 가정하지 않는다.
- 예상되는 실패(IO·입력·네트워크)는 `Result`로. 실행 파일은 `anyhow`+`.context()`, 라이브러리 경계는 타입 있는 오류. 로그는 처리하는 곳에서만.
- 빌림 오류는 구조부터 고친다(소유자 정리, 인덱스, 빌림 나누기, `mem::take`). clone은 의도할 때만.
- lint는 원인을 고친다. 꼭 막아야 하면 `#[expect(clippy::{lint}, reason = "...")]`. 죽은 코드는 지운다.
- async·unsafe·`#[inline]`·LTO·할당자 변경은 근거(측정)가 있을 때만. (D025, D027)
- 주석과 문서는 최종 상태만 적는다.

## 문서 지도
- `docs/PRD.md` — 무엇을 왜 (승인됨. 바꾸려면 metarche `discover`)
- `docs/SECURITY_POLICY.md` — 데이터 등급·경계 (승인됨). 인증키·파일·네트워크 작업 전에 해당 절을 읽는다
- `docs/PROGRESS.md` — 상태와 다음 단계 (세션 시작 때 머리가 들어온다)
- `docs/REFERENCE.md` — 근거·외부 사양·함정 기록. 필요한 절만 검색
- `docs/plans/` — 작업 계획(체크박스)
- `README.md`의 `수집 출처와 판정 기준` — 사용자용 불법 판정 기준. 판정을 바꾸면 `_완료`의 `수집 출처 및 판정 기준` 탭과 함께 고친다
- `docs/discovery/` — DECISIONS로 결정 확인, QA_LOG는 검색만

## 작업 기록
- 작업이 끝나면 계획의 체크박스를 고친다. 세션이 끝날 때 PROGRESS 머리를 고치고 metarche `wrap`을 제안한다.
- 커밋은 작업당 1개, 한국어 한 줄, main에서. 커밋·푸시 전에 묻는다. 파이썬 마지막판은 v1.61 태그. (D053)
- 새 결정은 DECISIONS에, 반복된 실수의 원인은 REFERENCE 함정 기록에.
- PRD가 `Status: changing`이면 docs/ 밖을 고치지 않는다.
- 비밀 파일을 읽지 않는다: `.env`, `.env.*`(`.env.example` 제외), `*.pem`, `*.key`, `dbr.ini`(옛 이름 `DJ_Bus_Config.ini`).

## 압축 때 남길 것
- 진행 중인 계획 파일 경로, 고친 파일 목록, 점검 명령.
