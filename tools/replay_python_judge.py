"""판정 기준 데이터 재생 하네스: 기록해 둔 API 응답을 파이썬판 v1.60 판정 코드에 다시 넣어 기대 기록을 만든다 (계획 1 작업 8, D043).

사용 (Daejin 폴더에서, .venv 파이썬으로):
    .venv\\Scripts\\python.exe tools\\replay_python_judge.py crates\\dbr-core\\tests\\fixtures\\judge\\capture_*.jsonl.gz

- 입력: tools/capture_api.py가 만든 기록 파일 (한 줄에 한 갱신: 그때의 시각과 requests.get 호출·응답들)
- 출력: 같은 이름의 *.expected.json — 판정 기록 행 [데이터시각, 운행시작/종료, 정류소(번호), 노선, 차량번호] 목록
- 원본 클래스의 판정 메서드(【6-19】 노선 준비, 【6-22】 fetch_api, 【6-34】 _process_routes, 【6-35】 _record)를 고치지 않고 그대로 쓴다.
  바꾸는 것은 네트워크(requests.get → 기록한 응답)와 시계(time.time·datetime.now → 기록한 갱신 시각)뿐이다.
- 기록 때 실시간으로 나온 기록 행과 재생 결과가 다르면 실패한다.
"""

import gzip
import importlib.util
import json
import os
import sys
import types
from datetime import datetime

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RECORDER = os.path.join(ROOT, "DJ_Bus_Drive_Recorder_v1_60.py")

# 판정에 쓰는 원본 메서드 (화면 없는 객체에 빌려 붙인다)
METHODS = ("fetch_api", "_fetch_first_time", "_init_routes", "_load_route_detail", "_process_routes", "_record")


class Clock:
    """갱신 하나 동안 멈춘 시계. t: time.time() 값, now: datetime.now() 값(기록한 PC의 현지 시각)."""

    def __init__(self):
        self.t = 0.0
        self.now = datetime(2000, 1, 1)

    def set(self, t, now):
        self.t, self.now = t, now


class AllRoutes(dict):
    """선택 노선: 조회된 대진여객 노선 전부 (ini를 읽지 않는다)."""

    def __contains__(self, key):
        return True


class NamedRoutes(dict):
    """선택 노선: 노선 이름으로 고른다. 노선 ID→이름은 노선 검색(SRCH) 응답을 보며 채운다."""

    def __init__(self, names):
        super().__init__()
        self.names, self.rid_names = set(names), {}

    def __contains__(self, rid):
        return self.rid_names.get(rid) in self.names


def load_recorder(clock, get):
    """원본 모듈을 불러 시계·네트워크만 바꾼다. get(url, params=..., timeout=...)는 requests.get 자리."""
    spec = importlib.util.spec_from_file_location("dbr_v160", RECORDER)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)

    class FrozenDatetime(datetime):
        @classmethod
        def now(cls, tz=None):
            return clock.now

    mod.datetime = FrozenDatetime
    mod.time = types.SimpleNamespace(time=lambda: clock.t)
    mod.requests = types.SimpleNamespace(get=get)
    return mod


def make_judge(mod, key_count, logs, route_names=None):
    """화면 없이 판정만 하는 객체. 인증키 자리에는 개수만 맞춘 가짜 값을 둔다(재생) — 기록 때는 호출한 쪽이 바꾼다.
    route_names: 기록할 노선 이름들 (None이면 조회되는 노선 전부)."""
    judge = types.SimpleNamespace()
    cls = mod.DJBusRecorder
    for name in METHODS:
        setattr(judge, name, types.MethodType(getattr(cls, name), judge))
    keys = [f"KEY{i}" for i in range(1, key_count + 1)] + ["", ""]
    judge.api_key_main, judge.api_key_back = keys[0], keys[1]
    judge.routes, judge.route_list = [], []
    judge.selected_routes = AllRoutes() if route_names is None else NamedRoutes(route_names)
    if route_names is not None:
        fetch = judge.fetch_api

        def fetch_api(url, params):
            rs = fetch(url, params)
            if url == mod.URL_SRCH and rs is not None and not isinstance(rs, tuple):
                for it in rs.findall(".//itemList"):
                    rid = (it.findtext("busRouteId") or "").strip()
                    judge.selected_routes.rid_names[rid] = (it.findtext("busRouteNm") or rid).strip()
            return rs

        judge.fetch_api = fetch_api
    judge.last_arrival_logs, judge.departed_vehicles = {}, {}
    judge.pos_suspend_until, judge.pos_resume_logged = {}, set()
    judge.temp_pos1_data, judge.temp_pos2_data = {}, {}
    judge._key_limit_notified = False
    judge._last_date = mod.datetime.now().date()
    judge.api_stats_today = {"POS1": 0, "POS2": 0, "SLST": 0, "RINF": 0, "SRCH": 0, "기타": 0}
    judge.api_stats_yesterday = dict(judge.api_stats_today)
    judge.route_map_panels = {}
    judge.recorded_data = []
    judge.log = logs.append
    judge._perform_auto_save = lambda: None
    quiet = types.SimpleNamespace(emit=lambda *a: None)
    judge.sig_clear_map = judge.sig_sect_speeds = judge.sig_update_map = judge.sig_record = quiet

    def init_panels(route_list, routes):
        judge.route_list, judge.routes = route_list, routes

    judge.sig_init_panels = types.SimpleNamespace(emit=init_panels)
    return judge


def read_capture(path):
    with gzip.open(path, "rt", encoding="utf-8") as f:
        return [json.loads(line) for line in f]


def replay(path):
    """기록 파일을 재생해 (기록 행들, 기록 때 실시간 기록 행들 또는 None)을 돌려준다."""
    lines = read_capture(path)
    meta = lines[0]
    if meta.get("type") != "meta":
        raise SystemExit(f"기록 파일 첫 줄이 meta가 아닙니다: {path}")
    clock = Clock()
    pending = []

    def get(url, params=None, timeout=None):
        p = {k: v for k, v in (params or {}).items() if k != "ServiceKey"}
        if not pending:
            raise SystemExit(f"기록에 없는 호출: {url} {p}")
        call = pending.pop(0)
        if call["url"] != url or call["params"] != p:
            raise SystemExit(f"호출 순서가 기록과 다릅니다: {url} {p} ≠ {call['url']} {call['params']}")
        if "error" in call:
            raise ConnectionError(call["error"])  # fetch_api는 모든 예외를 같게 처리한다
        return types.SimpleNamespace(status_code=call["status"], text=call["text"])

    mod = load_recorder(clock, get)
    logs = []
    judge = None
    live = None
    for line in lines[1:]:
        if line["type"] == "records":
            live = [list(r) for r in line["records"]]
            continue
        clock.set(line["t"], datetime.fromisoformat(line["now"]))
        if judge is None:
            judge = make_judge(mod, meta["keys"], logs, meta.get("routes"))
        pending[:] = line["calls"]
        if line["type"] == "init":
            judge._init_routes()
        else:
            judge._process_routes()
        if pending:
            raise SystemExit(f"{line['now']} 갱신에서 기록된 호출 {len(pending)}개가 쓰이지 않았습니다")
    return [list(r) for r in judge.recorded_data], live


def main():
    paths = sys.argv[1:]
    if not paths:
        raise SystemExit(__doc__)
    for path in paths:
        records, live = replay(path)
        if live is not None and live != records:
            raise SystemExit(f"재생 결과가 기록 때와 다릅니다: {os.path.basename(path)} ({len(records)}행 / 기록 때 {len(live)}행)")
        out = path.removesuffix(".jsonl.gz") + ".expected.json"
        with open(out, "w", encoding="utf-8", newline="\n") as f:
            f.write("[\n" + ",\n".join(json.dumps(r, ensure_ascii=False) for r in records) + "\n]\n")
        same = "기록 때와 같음" if live is not None else "기록 때 결과 없음(중간에 끊긴 기록)"
        print(f"OK {os.path.basename(out)}: {len(records)}행, {same}")


if __name__ == "__main__":
    main()
