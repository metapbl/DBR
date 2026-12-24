# REFERENCE — DBR
<!-- 필요할 때 검색한다. 절은 R§n, 코드는 파일 > 함수로 가리킨다. -->

## R§1 구조
- 흐름: 화면 스레드(egui) ↔ 채널 ↔ 작업 스레드(API 조회·판정·저장·분석). 화면 스레드는 그리기와 입력만 한다 (D024, D025)
- `crates/dbr-core` — 판정, 영업일, 파일 이름, 엑셀 쓰기·읽기, 분석(v2.4 규칙)
- `crates/dbr` — egui 화면, 메뉴, 지도, 대화상자, keyring, 절전 방지
- 원본 대응: 파이썬 주석의 【번호】(예: 【6-34】 판정, 【5-A】 분석, 【4】 지도)

## R§2 외부 사양과 제약
- 서울시 버스 API (ws.bus.go.kr): 활용가이드 `docs/서울특별시_버스위치정보조회_서비스_활용가이드_20230530.docx` 외 docs/의 docx·xlsx. 원본 URL 상수는 【2-5】
  - POS1 getBusPosByRtid, POS2 getBusPosByRouteSt, SLST getStaionByRoute, RINF getRouteInfo, SRCH getBusRouteList
  - 하루 한도는 서비스가 아니라 호출 명령(상세기능)마다 따로 적용된다 (2026-12-23 사용자 확인). 개발계정 1,000회. 갱신마다 노선 하나에 POS1·POS2·SLST를 1번씩 부르므로 04시~다음 날 02시(22시간, 사용자 기준) 25초 주기면 명령마다 노선당 3,168회. 1,000회 한도면 노선 1개만 80초 주기로 안내한다(990회, 사용자 결정)
  - 기록 시각은 응답의 dataTm (【3-7】 format_datetm)
- 노선 색: 간선 #0068B7, 지선 #53B332, 광역 #E60012, 순환 #F2B70A — 서울시 공식 값 아님 (출처: https://librewiki.net/wiki/틀:버스_노선색). 2025년 서울시 색 개편 추진 보도 있음, 확정되면 바꾼다 (D050)
- 저상 아이콘 글꼴: Noto Sans KR Black, SIL OFL 1.1 (D051)
- macOS 제약 (2026-12-09 검토, Mac에서 아직 확인 안 함 — 계획 3에서 확인). 직접 빌드한 앱(D110)은 격리 속성이 없어 아래 첫 실행 경고·App Translocation에 걸리지 않는다
  - 서명 없는 앱 첫 실행: macOS 15부터 "우클릭→열기"로 넘기지 못한다. 시스템 설정 → 개인정보 보호 및 보안 → "그래도 열기" (D029 안내 문구 영향)
  - App Translocation: 내려받아 격리 속성이 붙은 서명 없는 앱은 임의의 읽기 전용 경로에서 실행된다 → .app 옆에 파일을 못 쓸 수 있다. /Applications로 옮기면 풀리지만 관리자 권한이 필요할 수 있다 (D028 파일 위치 영향, 결정 필요)
  - 키체인: 서명이 없으면 새 판으로 바꿀 때마다 키체인 접근 허용 창이 뜰 수 있다 (D032, 안내만)
  - 글꼴: SF(`SFNS.ttf`)는 가변 글꼴, 경로는 기억에 기댄 값 (D058, `app.rs` shortcut 주석)
  - 시험 환경: GitHub 빌드 서버 `macos-26`·`macos-15`(Apple 칩), `macos-26-intel`·`macos-15-intel` (2026-12-22 확인, `macos-14`는 없음). 애플 개발 도구·Rust가 이미 깔려 있어 처음 설치 흐름은 VM에서 본다. VMware의 macOS는 Metal 가속이 없어 화면이 안 뜰 수 있다(기억에 기댄 값, 확인 필요)
  - 문제없음: 창 위치 복원(eframe, D064), 절전 방지(keepawake), Cmd 단축키, `open -R`
- eframe/egui 0.38.0 (App 트레이트는 `fn ui(&mut self, ui, frame)`, 간단한 창은 `eframe::run_ui_native`). chrono 0.4.45(clock, std). keepawake 0.6.1(`Builder::default().idle(true)…create()`, 놓으면 풀림, Windows `SetThreadExecutionState`라 부른 스레드에 걸림). keyring 4.2.0(`v1`: `Entry::new(서비스, 사용자)`·`get_password`·`set_password`·`delete_credential`, 없으면 `Error::NoEntry`). 나머지 크레이트는 추가할 때 적는다
- 서울시 API 미등록 키 (2026-12-09 확인): HTTP 401 + JSON `{"error":"Unauthorized","message":"유효하지 않은 서비스키입니다: 등록되지 않은 서비스키","status":401}` (D065)

## R§3 설계 근거
<!-- 결정 본문은 docs/discovery/DECISIONS.md. 여기는 목록만. -->
- D001 — 대진 기록 프로그램을 Rust로 옮긴다
- D002 — 절차는 metarche, Rust 값은 rustarche, 화면은 designarche
- D003 — 대진여객운행분석기 v2.4
- D004 — `_분석완료.xlsx`는 v2.4와 셀 단위로 같아야 한다
- D005 — 포팅 목적은 첫 구동 시간 단축과 실행 중 GUI 반응성 개선이다.
- D006 — 사용자는 본인 외에 다른 사람도 포함한다
- D007 — 다른 사용자는 동료 기사·노조 관계자
- D008 — 지원 OS는 Windows 11과 macOS 필수, 다른 OS는 가능하면 지원.
- D009 — 완료 기준:
- D010 — 기한 없음
- D011 — 서울시내버스판
- D012 — 기능 범위는 v1.60 전부 그대로
- D013 — 호환: ini의 노선 선택·route_rules·옵션은 그대로 읽는다
- D014 — 절대 안 됨: 기록 손실, _완료·_분석완료 손상·덮어쓰기, 인증키 평문 노출
- D015 — 제약: MIT 유지, 공공누리 제1유형 출처 표시
- D016 — 운행 중인 버스는 출발 기록 여부와 상관없이 출발 목록에 올리고, 종점 도착 시 운행종료를 기록한다
- D018 — 글꼴은 OS 시스템 글꼴을 쓰고 OS 글자 크기 설정을 따른다.
- D019 — 로그는 지금처럼 화면에만
- D020 — 고대비 지원은 하지 않는다
- D021 — 갱신 주기를 바꿀 때마다 ini [options] refresh_interval에 저장하고 다음 실행 때 읽는다
- D022 — 파이썬판에도 D021 갱신 주기 저장을 넣어 파이썬 마지막 버전 v1.61로 남긴다
- D023 — 화면 프레임워크는 egui
- D024 — 크레이트 구성: crates/dbr-core
- D025 — 동시 처리는 async 없이 std 스레드
- D026 — 엑셀: 쓰기 rust_xlsxwriter, 읽기 calamine
- D027 — edition 2024, rust-version·toolchain 1.100, unsafe_code forbid.
- D028 — 기록·설정 파일 위치는 실행 파일 폴더
- D029 — 배포: Windows는 exe+licenses zip, macOS는 직접 빌드(D110).
- D030 — 하루 종일 커지는 자료 구조에 상한을 둔다: 중복 방지 기록
- D031 — 보안 등급은 기본
- D032 — 인증키는 OS 보관소
- D033 — API 주소는 https를 먼저 시험해 되면 https, 안 되면 http 유지하고 위험을 보안 정책에 기록.
- D034 — Cargo.lock 커밋, 의존성 취약점은 cargo audit으로 점검.
- D035 — 자동 테스트: 판정·영업일·파일 이름·분석완료 셀 비교
- D036 — 전체 테스트 cargo test --workspace, 기준 120초
- D037 — 먼저 물을 명령: cargo update/clean/build --release/install, git push, 기록 엑셀 
- D038(대체됨) — 작업당 커밋 1개, 한국어 한 줄 메시지
- D039 — 작업 에이전트는 Claude Code만.
- D040 — 저장소 metapbl/DBR 공개 유지
- D041 — README 시각 자료: 실제 작동 GIF, 라이트·다크 화면 캡처, _분석완료 엑셀 내용 캡처
- D042 — 기존 ini [keys]의 Fernet 값은 Rust판이 읽지도 지우지도 않는다
- D043 — 판정 방식과 기록 시각
- D044 — 기록 중에는 OS에 절전 방지 요청
- D045 — [인증키 입력] 창에 [삭제] 버튼: OS 보관소의 Rust판 키를 지운다.
- D046 — OS 보관소 저장·읽기 실패 시 안내창을 띄우고 키는 이번 실행 동안 메모리에만 둔다
- D047 — 원본에 정의되지 않은 오류
- D049 — 화면 개선
- D050 — 지도 선은 두 겹: 아래 노선 색 3px
- D051 — 버스 아이콘은 일반·저상 두 종류 이미지 파일
- D052 — base64 내장 이미지
- D053 — 작업당 커밋 1개, main에서 작업, 파이썬 마지막판은 v1.61 태그

## R§4 함정 기록
| ID | 증상 | 원인 | 처방 | 출처 |
|---|---|---|---|---|
| T1 | 파이썬 파일 줄끝이 섞여 diff가 전체 줄로 잡힘 | CRLF 파일을 `sed -i`나 기본 텍스트 쓰기로 고침 | Edit 도구나 `newline=""`, `file`로 CRLF 확인 | 파이썬판 작업 |
| T2 | 파이썬판이 가끔 접근 위반으로 종료 | GC가 다른 스레드에서 Qt 객체를 해제 | 파이썬판은 gc 끄고 주기적 수집. Rust판은 해당 없음, 화면 객체는 화면 스레드만 만진다 | Q029 |
| T3 | 파이썬 도구에서 클립보드를 읽으면 0xC0000005로 종료 | 이 PC에서 tkinter 클립보드가 죽음 | PySide6 `QGuiApplication.clipboard()`로 읽고 읽은 뒤 비운다 (`tools/capture_api.py > key_from_clipboard`) | 작업 8 |
| T4 | 인증키가 터미널 화면에 그대로 남음 | `input()` 자리에 키를 붙여 넣음 | 키는 클립보드로 받고 프롬프트는 `getpass`(입력 안 보임). 남았으면 `cls`, 재발급 검토 | 작업 8 |
| T5 | `cargo remove` 뒤 루트 Cargo.toml의 빈 `[workspace.dependencies]`가 사라짐 | cargo가 빈 표를 지움 | 의존성 바꾼 뒤 `git diff Cargo.toml` 확인, 사라졌으면 되돌린다 | 작업 11 |
| T6 | 파이썬 스크립트로 Rust·문서를 고치자 `\r`·`\t`·`\u{…}`가 줄바꿈·탭·오류로 바뀜 | heredoc 속 파이썬 문자열이 백슬래시를 해석 | 백슬래시가 든 글은 Edit 도구로 고치거나 `chr(92)`로 만들고, 고친 뒤 `grep -P '\t'`로 확인 | 계획 2 작업 12·지도 탭 |
| T7 | `measure_window.py` 출력을 파이프로 `tail`에 넘기면 끝나지 않음 | 띄운 dbr.exe가 파이썬의 출력 파이프를 물려받아 파이프가 안 닫힘 | 출력은 파일로 받고(`> 파일`) 읽는다 (`tools/measure_python.md` Rust판 절) | 계획 2 작업 12 |
| T8 | CRLF인 `.rs`의 diff가 파일 전체로 잡힘 | `cargo fmt`가 고친 파일을 LF로 다시 씀 | fmt 뒤 고친 파일을 CRLF로 다시 쓰고 `file`로 확인 | 계획 2 작업 13 |
| T9 | egui 메뉴에서 체크하면 메뉴가 닫히고, 꺼진 체크 상자가 안 보임 | 메뉴 기본값 `PopupCloseBehavior::CloseOnClick`, `menu_style`이 위젯 테두리(`bg_stroke`)를 지움 | 여러 번 고르는 메뉴는 `MenuConfig`에 `CloseOnClickOutside`, 체크 상자는 직접 그린다(`app::tick`, D075) | 계획 2 작업 13 |
| T10 | macOS에서 켜진 앱을 `pgrep -f`로 못 찾음 (설치 스크립트가 켜진 앱을 막지 못함) | 찾는 말에 한글 경로가 들어 있음 | 영문 부분(`Contents/MacOS/DJ_Bus_Drive_Recorder`)만으로 찾는다 | 계획 3 작업 4 |
| T11 | 창을 최소화하면 로그 파일의 시각이 늦고 절전 방지가 풀림 | eframe은 창이 최소화되면 `App::ui`를 부르지 않는다 | 그리지 않는 일(알림 처리, 로그 저장, 절전 방지)은 `App::logic`에 둔다 (D123) | 계획 3 작업 5 준비 |
| T12 | 한 노선의 모든 버스가 갱신마다 `종점도착 누락`과 출발로 다시 적힘 (2026-12-24 08:22~08:25 BusR 143) | 1번째 정류소 버스의 남은 시간(`lastStTm`)을 그대로 한 바퀴 시간으로 쓴다(D094 ③). 그 값이 갱신 주기보다 짧으면 모든 버스가 "한 바퀴보다 오래 안 보임"이 된다. 그날의 실제 응답 값은 남아 있지 않다. 2026-12-25 08:49에는 143의 1번째 정류소 버스(74사2239) 값이 실제로 0초로 왔다(0은 판정에서 건너뜀). 45초로 만든 시험에서 60초 갱신은 재현, 30초 갱신은 정상 | 한 바퀴 시간을 30분보다 짧게 보지 않는다(D134). BusR은 따로 고쳐야 함 | 계획 3 작업 6 |

## R§5 환경과 도구
- Windows 11, pwsh 7, rustup·cargo·rustfmt 설치됨. Rust 1.100 (rust-toolchain.toml로 고정, 뼈대 작업)
- macOS 빌드·확인은 GitHub 빌드 서버(26·15)와 사용자 VM(14·15)에서 (D008, D110)
- 분석 기준 파일(`crates/dbr-core/tests/fixtures/analysis/`, 실제 기록이라 git 제외·이 PC에만 있음): 12-02·05·06 `_완료`는 출발→출발 누락이 있던 차량 6대(1202: 서울74사1602·서울75사2804·서울74사2205, 1205: 서울75사2802·서울70사6525, 1206: 서울75사2982)를 뺀 누락 없는 판이고 `_분석완료`는 그것을 v2.4로 다시 만든 것(`tools/make_analysis_golden.py`, 2026-12-16). 원본은 `missing/`에 두고 누락 행 시험(D093)에 쓴다

## R§6 계획 2 인계 (화면이 코어를 쓰는 법, 2026-12-09 계획 1 끝, 계획 2 작업 2·3·4 반영)
- 알림 → 로그 문구는 `crates/dbr/src/log.rs`가 정본(작업 4, 컬러 이모지는 D060·D063 대체표로). 아래 문구표는 원본 기호 그대로 적은 근거
- 작업 스레드 하나가 `api::Client`(키 두 개, `BASE_URL`, `TIMEOUT`)·`judge::Judge`·`record::Recorder`를 가진다. 화면과는 채널로만 주고받는다 (R§1)
- 시작: `Judge::new(now)` → `init_routes(&mut client, 선택 노선 (ID, 이름))`. 노선 목록 메뉴는 `route_list()`, 판정 노선은 `routes()`. 인증키 저장 뒤에도 다시 부른다 (원본 【6-19】)
- 갱신마다: `judge.step(&mut client, now)` → `Event::Record`마다 `recorder.push(record)` → 기록이 늘었으면 `recorder.rollover(now, 규칙)` 뒤 `recorder.save(now)` (원본 【6-33】). `rollover`는 분석까지 해서 `_완료` 한 파일을 쓰고 `Some(Done{path, analysis})`를 돌려준다(D092, 원본은 분석 스레드로 `_분석완료`). 기록 중지·창 닫기 때는 열린 바퀴를 닫고(`Judge::finish`) `save`
- 날짜 바뀜은 `step`이 처리한다(`client.new_day()` 포함). API 호출 현황 창은 `client.stats_today`·`stats_yesterday` (`Endpoint::ALL` 순서, 이름은 `Endpoint::name`)
- 코어는 로그 문구를 만들지 않는다. 화면이 원본 문구로 바꾼다:
  - `Record{record, status}` → `★ {노선} {차량} → {status}` (【6-35】), 기록 표에도 추가
  - `Suspended{route, first}` → `💤 {route} 운행 종료 → 첫차 {first} 5분 전까지 POS 정지`
  - `LimitWarning` → `⚠ 모든 인증키의 호출 한도가 초과되었습니다.` / `NewDay` → `📅 날짜가 바뀌었습니다. 통계를 초기화합니다.`
  - `RouteListFailed` → `⚠ 노선목록 조회 실패 → 저장된 선택 노선만 표시합니다.` / `RoutesGone(names)` → `⚠ 조회되지 않는 선택 노선 제외: {이름들}` / `NoStations{route}` → `⚠ [{route}] 정류소 목록 API 실패 → 출발·도착 판정 비활성`
  - `Skipped{route}` → 원본에 없는 경고(PRD F2). 문구와 반복 표시는 D059
  - `RoutesFound(names)` → `대진여객 노선 {N}개 확인: {이름들 ", "}` / `RouteLoaded(route)` → `  [{name}] 첫: {first_stop 이름}({번호}) / 종점: {last_stop 이름}({번호}) / 운수사: {corp} / 첫차: {first_bus} / 막차: {last_bus}` (원본은 첫차·막차가 없으면 `None`을 찍는다), 지도 패널도 이것으로 만든다(`stations`·`rtype`·`length`)
  - `Map{route, speeds, buses}` → 지도 갱신(원본 `sig_sect_speeds`·`sig_update_map`, `buses`는 POS1 항목 그대로라 빈 값 기본값은 지도가 원본 【6-34】 `bfm`처럼 채운다) / `MapCleared{route}` → 지도에서 버스 지우기
  - 저장: `SaveError`의 Display는 원본 문구에서 앞 기호만 뺀 것 — 화면이 `Locked`에 `⚠ `, `Write`에 `❌ `를 붙인다(`⚠ 엑셀 파일이 열려 있어 저장을 건너뜁니다.`, `❌ 저장 오류: …`). 전환 성공 `📁 완료 전환: {파일}`·`📁 실시간 기록파일 변경: {파일}`, 실패 `⚠ 완료 전환 실패(파일 사용 중) …`(Rust는 다음 저장 때 다시 시도, D047). 분석은 전환 줄 사이에 `[분석] 노선 분석 탭 추가 (불법 {n}회)`·`[경고] 분석 실패: … → 완료 파일에는 원자료만 남습니다.`
- 인증키 검증(【6-18】)은 작업 스레드에서 `client.check_key(키)` → `KeyCheck`: `Valid`·`Limit`(유효) / `Rejected` → `등록되지 않은 인증키` / `Code(c)` → `오류코드: {c}` / `Error` → 원본은 예외 문구를 보이지만 키가 든 URL이 섞여 내용 없이 알린다(D014). 메인 키 다음 보조 키(비었으면 건너뜀) 순서와 표시 우선순위는 원본 `_on_verified`
- 작업 스레드는 `session::Session` (작업 3): `Session::new(Client, Settings{dir, program, interval, source_sheet, rules}, 시계, 알림 받는 함수)` → `spawn(명령 Receiver)`. 알림 함수는 채널에 넣고 화면을 다시 그리게(`request_repaint`) 한다. 위 순서(노선 준비·갱신·저장·완료 전환·분석 `join`)는 세션이 한다. 화면은 확인 창과 로그 문구만
  - 명령: 시작 때 `LoadRoutes(선택 노선)`(인증키가 없어도 원본처럼 부른다), 인증키 저장 뒤 `SetKeys` + `LoadRoutes`, [노선목록] 체크 `AddRoute`·해제 `RemoveRoute`, `Start`(시작 예약 취소 포함, "이전 기록 있음"·"예약 확인" 창은 화면이 먼저), `Stop`(중지 예약 취소 포함, 확인 창과 `■ 기록을 중지합니다.`·`⏰ 중지 예약이 취소되고 …`는 화면), `SetInterval`·`SetSourceSheet`·`SetRules`(ini 저장도 화면), `ScheduleStart(Some/None)`·`ScheduleStop(Some/None)`(예약·취소 로그는 화면), 창 닫기 `Quit` 뒤 스레드 `join`
  - 알림 → 원본 문구: `RoutesReady{list, selected}` → `노선 초기화 완료: {selected 수}개 노선 선택됨`(없으면 ` — [노선목록]에서 노선을 체크하세요.`), 이때 원본처럼 `selected`를 ini에 저장, 자동 기록 시작(【6-28】)은 첫 `RoutesReady` 뒤 1회 / `Started{path, interval}` → `자동 저장 파일: {path}`, `▶ 자동 기록을 시작합니다. (주기: {interval}초)`와 절전 안내(D044) / `NotReady`·`NoRoutes`·`StartFailed(e)` → 원본 알림창 `노선 정보 초기화가 완료되지 않았습니다.`·`선택된 노선이 없습니다. [노선목록]에서 노선을 체크하세요.`(자동 시작이면 `⚠ [옵션] 자동 기록시작 생략 — 선택된 노선이 없습니다.`)·`엑셀 파일 생성 실패: {e}` / `Completed{done, live, analysis}` → `📁 완료 전환: {done 이름}`, 분석 줄, `📁 실시간 기록파일 변경: {live 이름}` / `CompleteFailed(e)` → 원본 `⚠ 완료 전환 실패(파일 사용 중) …`(Rust는 다음 저장 때 다시 시도하므로 뒷부분 문구는 작업 4에서) / `Woke{minutes}` → `PC 절전으로 {minutes}분 기록 공백`(D044) / `ScheduleReached{start, applied}` → `⏰ 예약 시각이 되었습니다. 기록을 시작합니다.`·`… 이미 기록 중이므로 시작 예약을 해제합니다.`·`… 기록을 중지합니다.`·`… 이미 기록이 중지되어 중지 예약을 해제합니다.`
  - 원본과 다른 점: 노선 검색 10회는 동시에(D025, 결과는 검색어 순서로 처리해 같음). 저장은 기록마다가 아니라 갱신 한 번에 한 번(최종 파일 같음). 시작 때 만드는 빈 실시간 파일의 시트가 원본은 `Sheet1`, Rust판은 오늘 영업일 이름(기록이 하나라도 생기면 같음). 갱신 주기는 하루로 자름
- 기준 데이터: `tests/fixtures/judge/capture_20261209_141955.*`(6개 노선 2시간, 재생 153행). 다시 모으려면 `tools/capture_api.py`(키는 클립보드, T3·T4) → `tools/replay_python_judge.py`
