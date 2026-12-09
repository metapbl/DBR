"""판정 기준 데이터 기록: 서울시 API 응답을 갱신마다 저장하면서 파이썬판 v1.60 판정을 그대로 돌린다 (계획 1 작업 8, D043).

사용 (Daejin 폴더에서, .venv 파이썬으로):
    .venv\\Scripts\\python.exe tools\\capture_api.py --hours 2
  인증키는 메인·보조 둘 다 클립보드로 받는다(화면·명령 기록에 남지 않음): 차례로 "복사하고 Enter"를 묻고,
  읽을 때마다 클립보드를 비운다. 둘 중 하나라도 없으면 끝낸다. 환경 변수 DBR_API_KEY·DBR_API_KEY2가 있으면 그 값을 쓴다.

- 노선: --routes (기본 110A고려대·110B국민대·143·162·1020·1113, ini를 읽지 않는다). 갱신 주기: --interval (기본 25초, 원본 기본값)
- 출력: crates/dbr-core/tests/fixtures/judge/capture_YYYYMMDD_HHMMSS.jsonl.gz
  (한 줄에 한 갱신: 시각과 그때의 requests.get 호출·응답. 마지막 줄은 실시간 판정 기록 행)
- 인증키는 파일·화면에 남기지 않는다: 호출 인자에서 ServiceKey를 빼고 저장하고, 응답에 키가 들어 있으면 KEY_REDACTED로 바꾼다.
  오류는 종류 이름만 남긴다(requests 오류 메시지에는 키가 든 URL이 들어 있다).
- Ctrl+C로 멈추면 그때까지 기록하고 끝낸다. 끝나면 replay_python_judge.py로 같은 기록이 나오는지 확인한다.
"""

import argparse
import getpass
import gzip
import json
import os
import sys
import time
from datetime import datetime
from urllib.parse import quote, unquote

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from replay_python_judge import ROOT, Clock, load_recorder, make_judge  # noqa: E402

OUT_DIR = os.path.join(ROOT, "crates", "dbr-core", "tests", "fixtures", "judge")


def capture(out_path, keys, interval, until, get, route_names, now=time.time, sleep=time.sleep):
    """until(시각)까지 interval초마다 갱신하며 기록한다. get은 requests.get 자리(시험 때 바꿈)."""
    secrets = {v for k in keys for v in (k, unquote(k), quote(unquote(k), safe=""))}
    clock = Clock()
    calls = []
    hidden = 0

    def recording_get(url, params=None, timeout=None):
        nonlocal hidden
        p = {k: v for k, v in (params or {}).items() if k != "ServiceKey"}
        try:
            resp = get(url, params=params, timeout=timeout)
        except Exception as e:
            calls.append({"url": url, "params": p, "error": type(e).__name__})
            raise
        text = resp.text
        for s in secrets:
            if s in text:
                hidden += 1
                text = text.replace(s, "KEY_REDACTED")
        calls.append({"url": url, "params": p, "status": resp.status_code, "text": text})
        return resp

    def log(msg):
        print(f"{datetime.now():%H:%M:%S} {msg}", flush=True)

    mod = load_recorder(clock, recording_get)
    t = now()
    clock.set(t, datetime.fromtimestamp(t))
    judge = make_judge(mod, len(keys), [], route_names)
    judge.log = log
    judge.api_key_main, judge.api_key_back = (list(keys) + [""])[:2]

    with gzip.open(out_path, "wt", encoding="utf-8") as f:
        def write(kind):
            line = {"type": kind, "t": clock.t, "now": clock.now.isoformat(), "calls": list(calls)}
            f.write(json.dumps(line, ensure_ascii=False) + "\n")
            f.flush()
            calls.clear()

        f.write(json.dumps({"type": "meta", "keys": len(keys), "interval": interval, "routes": route_names,
                            "recorder": "DJ_Bus_Drive_Recorder_v1_60.py"}) + "\n")
        judge._init_routes()
        first = calls[0] if calls else {}
        write("init")
        log(f"노선 {len(judge.routes)}개: {', '.join(r['rnm'] for r in judge.routes)}")
        missing = set(route_names) - {r["rnm"] for r in judge.routes}
        if missing:
            log(f"⚠ 조회되지 않은 노선: {', '.join(sorted(missing))}")
        ticks = int((until - now()) // interval) + 1
        # 갱신마다 노선당 위치(POS1)·정류소(SLST, 버스가 있을 때)·종점 구간(POS2) 3회, 버스 없으면 노선 정보(RINF)가 더해질 수 있다
        log(f"예상 호출: 최대 약 {len(judge.routes) * 3 * ticks:,}회 (갱신 {ticks}번 × 노선 {len(judge.routes)}개 × 3)")
        if not judge.routes:
            reply = first.get("error") or f"HTTP {first.get('status')} {first.get('text', '')[:200]}"
            log(f"⚠ 노선을 못 받았습니다. 첫 응답: {reply}")
            log(f"  입력한 키 길이: {', '.join(f'{len(k)}자' for k in keys)} (보통 64자). 기록 파일을 지우고 끝냅니다.")
            until = now()  # 기록하지 않고 끝낸다
        try:
            nc = now()
            while now() < until:
                t = now()
                clock.set(t, datetime.fromtimestamp(t))
                judge._process_routes()
                write("tick")
                nc += interval
                st = nc - now()
                if st < 0:
                    nc, st = now(), 0
                sleep(st)
        except KeyboardInterrupt:
            log("중지 — 지금까지 기록을 저장합니다.")
        f.write(json.dumps({"type": "records", "records": judge.recorded_data}, ensure_ascii=False) + "\n")
    if not judge.routes:
        os.remove(out_path)
    if hidden:
        log(f"⚠ 응답 {hidden}개에 인증키가 있어 KEY_REDACTED로 바꿔 저장했습니다.")
    return judge.recorded_data


def key_from_clipboard():
    """클립보드 글자를 인증키로 읽고 클립보드를 비운다 (터미널 붙여넣기가 숨긴 입력에 안 들어가는 환경용)."""
    from PySide6.QtGui import QGuiApplication

    app = QGuiApplication.instance() or QGuiApplication([])
    clipboard = app.clipboard()
    key = clipboard.text().strip()
    clipboard.clear()
    return key


def main():
    ap = argparse.ArgumentParser(description="서울시 API 응답 기록 (판정 기준 데이터)")
    ap.add_argument("--hours", type=float, default=2.0, help="기록 시간 (기본 2)")
    ap.add_argument("--routes", default="110A고려대,110B국민대,143,162,1020,1113",
                    help="기록할 노선 이름, 쉼표로 (기본 6개)")
    ap.add_argument("--interval", type=int, default=25, help="갱신 주기 초 (기본 25, 10 이상)")
    args = ap.parse_args()
    keys = []
    for env, label in (("DBR_API_KEY", "메인"), ("DBR_API_KEY2", "보조")):
        key = os.environ.get(env)
        if key is None:
            getpass.getpass(f"{label} 인증키를 복사하고 Enter (붙여넣지 말 것, 입력은 안 보임): ")  # 실수로 붙여넣어도 화면에 남지 않게
            key = key_from_clipboard()
        if not key:
            raise SystemExit(f"{label} 인증키가 클립보드에 없습니다. 다시 실행하세요.")
        keys.append(key)
    if keys[0] == keys[1]:
        raise SystemExit("메인과 보조 인증키가 같습니다. 다시 실행하세요.")
    print(f"인증키 {len(keys)}개 ({', '.join(f'{len(k)}자' for k in keys)}, 보통 64자)", flush=True)
    if args.interval < 10:
        raise SystemExit("--interval은 10초 이상이어야 합니다.")
    import requests

    os.makedirs(OUT_DIR, exist_ok=True)
    out = os.path.join(OUT_DIR, f"capture_{datetime.now():%Y%m%d_%H%M%S}.jsonl.gz")
    print(f"기록 파일: {out}\n{args.hours}시간, {args.interval}초마다. 멈추려면 Ctrl+C", flush=True)
    route_names = [n.strip() for n in args.routes.split(",") if n.strip()]
    records = capture(out, keys, args.interval, time.time() + args.hours * 3600, requests.get, route_names)
    print(f"끝: 기록 {len(records)}행 → {out}")


if __name__ == "__main__":
    main()
