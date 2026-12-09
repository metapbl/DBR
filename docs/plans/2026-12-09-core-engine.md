# 계획 1 — 기반과 핵심 엔진 (화면 없음)
Status: active | Started: 2026-12-09 | Source: PRD F2, F3, F6(API 부분), §1 성공 기준 (D004, D009, D021, D022, D024~D027, D030, D033, D043, D047, D053)

목표: 파이썬 마지막판 v1.61을 내고, 파이썬판의 속도 기준을 잰다. Rust 작업 공간을 만들고, 화면 없는 `dbr-core`가 같은 입력에서 파이썬판과 같은 기록을, 같은 `_완료` 파일에서 v2.4와 셀 단위로 같은 `_분석완료`를 만든다는 것을 자동 테스트로 보인다.
구조:
- `DJ_Bus_Drive_Recorder_v1_60.py` → v1.61 (갱신 주기 저장만)
- `Cargo.toml`(작업 공간), `rust-toolchain.toml`, `clippy.toml` — rustarche 템플릿
- `crates/dbr-core/src/` — `day.rs`(영업일·파일 이름), `analyze.rs`(분석), `xlsx.rs`(엑셀 읽기·쓰기), `judge.rs`(판정), `record.rs`(실시간 저장·완료 전환), `api.rs`(서울시 API)
- `crates/dbr/src/main.rs` — 빈 egui 창 (계획 2에서 채움)
- `crates/dbr-core/tests/fixtures/` — 기준 파일(골든). `tools/` — 파이썬 기준 생성 스크립트
전체 제약: 동작은 원본 【번호】 그대로(D012). 원본의 오류 경로는 `Result`로 옮긴다(unwrap 금지). 인증키는 로그·오류·테스트 출력에 안 나온다(D014). 커밋은 작업당 1개, main(D053).
테스트 경계: `dbr-core`의 공개 함수 — `analyze_day_file(완료 경로, 규칙) -> 분석완료 파일`, `Judge::step(응답들, 시각) -> 기록들`, `Recorder::save/rollover`. 기준 값은 파이썬판·v2.4가 만든 파일에서 온다(코드에서 계산하지 않는다).

## 작업
- [x] 1. 파이썬 v1.61: 갱신 주기를 ini [options] refresh_interval에 저장·복원, APP_VERSION "1.61" — `DJ_Bus_Drive_Recorder_v1_60.py > _ask_interval, _load_config, _save_config` (D021, D022)
  - 확인: `file DJ_Bus_Drive_Recorder_v1_60.py` → CRLF 유지, diff는 해당 함수만 | 기기: 주기 40으로 바꾸고 재실행 → 40초로 시작, ini 값을 abc·5로 바꾸고 재실행 → 25초
  - 기기 확인 통과 뒤 exe 빌드(먼저 물음)와 `v1.61` 태그
  - 결과: 2026-12-09 통과 — 4항목 모두 예(.venv에서 .py 실행). 자체 시험: 설정 함수만 떼어 40 저장·복원, abc·5·빈값·없음→25 확인
- [x] 2. 파이썬판 속도 기준 측정 — `tools/measure_python.md`(측정 방법), PRD §1 숫자 확정 (D009) (after: 1)
  - 확인: 기기: v1.61 exe를 5회 실행해 창 표시·노선목록 활성 시간(초시계 또는 화면 녹화 프레임), 기록 중 창 크기 바꾸기·메뉴 열기 때 멈춤 → 중앙값을 PRD §1에 기록(PRD 변경 절차)
  - 결과: 2026-12-09 통과 — 창 표시 중앙값 5038ms, 멈춤 2~4회·최대 270ms. 콜드 스타트·노선목록 준비는 미측정(Rust 측정 때 함께). D054
- [x] 3. Rust 뼈대: 작업 공간, `dbr-core`·`dbr`, 툴체인 1.100, lint, finish.ps1에 clippy 등록 — rustarche templates (D024, D027)
  - 확인: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --config 'build.warnings="deny"'`, `cargo test --workspace` 모두 종료 코드 0. 틀린 코드를 심어 답을 끝내면 finish 훅이 오류를 돌려준다(시험 뒤 되돌림)
  - 결과: 2026-12-09 통과 — fmt·clippy(44초, 첫 빌드)·test 종료 코드 0. 쓰지 않는 함수를 심자 finish 훅이 exit 2와 경고를 돌려줌, 되돌린 뒤 exit 0. eframe 0.38.0
- [x] 4. 분석 기준 파일 준비: `Data/Original data`의 `_완료` 3일치(평일·주말·교대 있는 날)를 fixtures로 복사하고, 대진여객운행분석기 v2.4로 `_분석완료`를 만들어 함께 둔다 — `tools/make_analysis_golden.py` (D004) (after: 3)
  - 확인: 스크립트를 두 번 돌려 결과 파일의 셀 값·수식·서식이 같다(v2.4 결과가 재현됨) | 커밋 전 사용자에게 고른 3일을 보여 줌(차량번호 포함, 공개 데이터, 보안 정책 §3)
  - 결과: 2026-12-09 통과 — 12/2(수)·12/5(토)·12/6(일) 사용자 확인. v2.4 분석 함수를 화면 없이 불러 두 번 만들어 셀·서식·열 폭·조건부 서식이 같음. 경로 `fixtures/analysis/`. v2.4 규칙(TRIP_RULES·GYODAE_LIMITS)은 ini 기본값 6개 노선에서 계산한 값(운행×2, 교대×2+1)과 같음
- [x] 5. 영업일·파일 이름 규칙 — `dbr-core/src/day.rs > business_day, done_name, analysis_name, temp_name` (F3) (after: 3)
  - 확인: 실패하는 테스트 먼저 → `cargo test -p dbr-core day` 통과: 02:59→전날·03:00→그날, `_완료`가 있으면 `_완료_1`·`_완료_2`, 임시 이름 `~분석중_`
  - 결과: 2026-12-09 통과 — `cargo test -p dbr-core day` 5개 통과, fmt·clippy·전체 테스트 통과. 실패 테스트를 먼저 돌리는 단계는 건너뜀(테스트와 구현을 함께 씀). chrono 0.4.45 추가
- [x] 6. `_완료` 읽기와 분석 값 계산(운행/휴식 시간, 교대, 불법 판정) — `dbr-core/src/analyze.rs`, `xlsx.rs > read_done` (F3, D004) (after: 4, 5)
  - 확인: `cargo test -p dbr-core analyze_values` — 3일치 각 시트의 셀 값·수식 문자열이 v2.4 결과와 같다. 운행 횟수 0인 노선은 H열 없음(F8)
  - 결과: 2026-12-09 통과 — `analyze_values` 2개 통과(3일치 시트 순서·A~H 칸 값·수식, 불법 횟수 1·30·2는 v2.4 `process_excel` 반환값). 정렬 키·불법 기준을 일부러 틀리게 하면 실패함을 확인 후 되돌림. 기준 없는 노선은 A~G만. calamine 0.40.0 추가(D026). `cargo audit`은 미설치라 못 돌림
- [x] 7. `_분석완료` 서식: 열 폭(B=18, G=13), 숫자 형식 `@" (n회)"`, 조건부 서식, 시트 순서 — `xlsx.rs > write_analysis` (D004) (after: 6)
  - 확인: `cargo test -p dbr-core analyze_format` — 서식·열 폭·조건부 서식까지 v2.4 결과와 같다. 분석 도중 실패하면 임시 파일이 지워지고 `_분석완료`가 없다
  - 결과: 2026-12-09 통과 — `analyze_format` 3개 통과: 3일치 칸 값·수식·칸 서식(calamine)·열 폭·조건부 서식이 v2.4와 같음, 실패 시 남은 임시 파일 지워지고 `_완료` 그대로, 기존 `_분석완료`는 덮어쓰지 않음(D056). 교대 테두리·조건부 서식 수식·원본 열 폭을 일부러 틀리면 실패함을 확인. openpyxl 비교로 남은 차이는 머리글 글꼴 이름·크기뿐(D055). rust_xlsxwriter 0.105.0 추가, zip·quick-xml은 calamine과 같은 판을 직접 의존성으로(사용자 확인). 실패 시험은 임시 파일을 미리 두고 데이터 오류로 실패시키는 방식(쓰기 도중 실패는 흉내 못 냄). 출처 시트는 작업 10(F9)
- [x] 8. 판정 기준 데이터: API 응답 기록 스크립트와 파이썬 판정 재생 하네스 — `tools/capture_api.py`(키는 환경 변수, 저장 안 함), `tools/replay_python_judge.py` (F2, D043) (after: 3)
  - 확인: 기기: 사용자가 자기 키로 기록 스크립트를 운행 시간대 2시간 이상 실행 → XML 응답 묶음이 fixtures에 생기고 파일에 키가 없다(`grep`으로 확인) | 재생 하네스를 두 번 돌려 기대 기록이 같다
  - 진행: 2026-12-09 도구 완료, 기기 단계 대기 — 두 스크립트 모두 원본 판정 메서드를 고치지 않고 빌려 쓰고 `requests.get`·시계만 바꾼다. 기록 파일 `fixtures/judge/capture_*.jsonl.gz`(갱신마다 호출·응답, 끝에 실시간 기록 행), 재생 결과 `*.expected.json`. 가짜 API 시나리오(2번째 정류소 출발·30분 중복·출발 없는 도착·dataTm 없음·타임아웃·깨진 XML)로 기록→재생 두 번 같음, 실시간 기록과 같음, 키 없음 확인. 응답을 고치면 재생이 실패함. 인증키는 getpass로 입력(명령 기록에 안 남음)
  - 결과: 2026-12-09 통과 — 6개 노선(110A고려대·110B국민대·143·162·1020·1113), 메인·보조 키, 14:19~16:20 60초 간격으로 기록 → `fixtures/judge/capture_20261209_141955.jsonl.gz`(7.3MB, 풀면 50MB, 호출 2182회). 재생 두 번 → `capture_20261209_141955.expected.json` 153행, 두 번 같고 기록 때 실시간 기록과 같음. 파일에 serviceKey·키 모양 문자열 없음(요청 인자는 strSrch·busRouteId·startOrd·endOrd뿐)
- [ ] 9. 판정 — `dbr-core/src/judge.rs > Judge::step` (출발 1~4번째 정류소, 30분 중복, 종점 도착, 운행 중 버스 등록, POS 정지, 상한 D030) (F2) (after: 8)
  - 확인: `cargo test -p dbr-core judge` — 재생 결과가 파이썬 기대 기록과 행 단위로 같다. dataTm 없음→현재 시각, 깨진 XML→그 노선만 건너뜀, 30분 지난 중복 방지 기록은 지워짐
- [x] 10. 실시간 저장·완료 전환 — `dbr-core/src/record.rs > Recorder::save, rollover` (날짜별 시트+출처 시트, 엑셀이 열려 있으면 건너뛰고 다음에 재시도, 이름 바꾸기 실패, 완료 뒤 분석은 별도 스레드) (F3, F9 출처 시트, D047) (after: 5, 7)
  - 확인: `cargo test -p dbr-core record` — 파일 잠금 흉내로 저장 건너뜀→다음 저장에 빠진 기록 포함, 기존 `_완료`를 덮어쓰지 않음, 같은 기록으로 만든 실시간 파일이 파이썬판 파일과 시트·열 폭·값이 같다
  - 결과: 2026-12-09 통과 — `cargo test -p dbr-core --test record` 7개 통과. 기준 파일 `tests/fixtures/live/`(실시간·완료·전환 직후 빈 파일)은 `tools/make_live_golden.py`가 원본 저장 메서드로 만들고, 시트 이름·순서, 칸 값, 열 폭, 머리글 굵게·채움색이 같음(02:59:59는 전날 시트, 03:00:00은 그날 시트, 출처 시트 포함). 잠금(Windows 공유 거부로 엑셀 흉내): 저장 건너뜀·임시 파일 없음·풀린 뒤 빠진 기록까지 저장, 완료 이름 바꾸기 실패 시 그대로 두고 다음에 다시 넘김(D047). 기존 `_완료`는 `_완료_1`로 피함. 분석은 `spawn_analysis` 별도 스레드, 출처 시트를 맨 앞에(원본 wb_hook). 폭 계산·날짜 나누기·덮어쓰기·임시 파일 지우기·빈 새 파일·빈 시트 서식을 일부러 틀리면 실패함을 확인. API: 자동 저장은 `rollover` 뒤 `save`, 마지막 저장은 `save`만. 원본과 다른 점: 실시간 파일이 아직 없을 때는 넘기지 않음(원본은 그 날 기록을 버림)
- [x] 11. 서울시 API 클라이언트 — `dbr-core/src/api.rs` (5종 호출, 메인→보조 키, 한도 초과 처리, 경고 하루 1회, https 시험) (F6 API 부분, D033) (after: 3)
  - 확인: `cargo test -p dbr-core api` — 가짜 서버로 키 전환·한도 초과·타임아웃, 오류 메시지에 키가 없음 | 기기: https로 실제 1회 호출 → 되면 https 기본, 안 되면 http 유지하고 보안 정책 §2에 기록
  - 결과: 2026-12-09 통과 — `cargo test -p dbr-core api` 8개 통과(표준 라이브러리 가짜 서버: 메인 한도 초과→보조 키, 모든 키 한도 초과 경고 하루 1회·`new_day`, 타임아웃·HTTP 500·401·미등록 키·깨진 XML·XML 아님·다른 headerCd→다음 키, 결과 없음, 결과에 키·URL 없음, 키 `%XX` 풀기). 보조 키 안 씀·경고 매번·키 안 풀기를 일부러 넣으면 실패함을 확인. https: 키 없이 시험 — ws.bus.go.kr 443 TCP 연결 실패, 80은 응답 → http 유지, 보안 정책 §2에 기록. ureq 3.6.0(TLS 기능 없이, 패키지 7개) 추가. 첫차 조회 등 응답 해석은 판정(작업 9) 몫
- [ ] 12. 수용 — 이 계획의 F2·F3 수용 기준 전체와 성공 기준 "같은 입력이면 기록·_분석완료가 같다"
  - 확인: `cargo test --workspace` 통과(기준 120초 이내) | 기기: 없음(화면은 계획 2)
  - 명세 검토: 맥락 없는 서브에이전트에게 이 파일, PRD F2·F3·F6, `git diff {시작 커밋}..`을 주고 빠진 것·요청 없이 더한 것·잘못 구현한 것을 받는다

## 이후 계획 (이번 계획 밖)
- 계획 2 — 화면: F1, F4, F5, F6(창·keyring·삭제), F7(절전 방지 포함), F8, F9, F10, F11, 저상 아이콘 생성 스크립트·이미지 파일화(D051, D052)
- 계획 3 — 교체: README 재편·캡처·GIF(D040, D041), 배포 zip(Windows·macOS), 나란히 하루 기록 비교, v2.0-beta

## 자체 검토
- 빠진 PRD 기능: 이번 계획은 F2·F3·F6(API)만. 나머지는 계획 2·3에 배정 (위 목록)
- 테스트로 못 바꾼 수용 기준: F2 "같은 응답 → 같은 기록"은 실제 응답 기록이 필요해 작업 8의 기기 단계(사용자 키로 수집)에 기댄다. https 가능 여부는 실제 호출로만 확인
- 순서: 1→2, 3→(4,5,8,11), (4,5)→6→7, 8→9, (5,7)→10, 모두→12
- 특성 테스트: 원본 코드를 고치는 작업은 1뿐이고 동작 추가라 기존 동작은 기기 확인으로 고정. Rust 쪽은 작업 4·8의 기준 파일이 원본 동작을 고정한다
