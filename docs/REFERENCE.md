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
  - 기록 시각은 응답의 dataTm (【3-7】 format_datetm)
- 노선 색: 간선 #0068B7, 지선 #53B332, 광역 #E60012, 순환 #F2B70A — 서울시 공식 값 아님 (출처: https://librewiki.net/wiki/틀:버스_노선색). 2025년 서울시 색 개편 추진 보도 있음, 확정되면 바꾼다 (D050)
- 저상 아이콘 글꼴: Noto Sans KR Black, SIL OFL 1.1 (D051)
- eframe/egui 0.38.0 (App 트레이트는 `fn ui(&mut self, ui, frame)`, 간단한 창은 `eframe::run_ui_native`). chrono 0.4.45(clock, std). 나머지 크레이트는 추가할 때 적는다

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
- D029 — 배포: Windows는 exe+licenses zip, macOS는 서명 없는 .app zip+첫 실행 "우클릭→열기" 안내.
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

## R§5 환경과 도구
- Windows 11, pwsh 7, rustup·cargo·rustfmt 설치됨. Rust 1.100 (rust-toolchain.toml로 고정, 뼈대 작업)
- macOS 빌드·확인은 사용자 Mac에서 (D008)
