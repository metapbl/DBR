"""ini 설정 기준 파일(골든) 생성: 파이썬판 v1.60의 _load_config·_save_config를 화면 없이 빌려 쓴다 (계획 2 작업 1).

사용 (Daejin 폴더에서, .venv 파이썬으로):
    .venv\\Scripts\\python.exe tools\\make_config_golden.py

- 원본 메서드를 고치지 않고 쓴다. 인증키 암호화(_enc_key·_dec_key)만 그대로 돌려주게 바꿔 [keys] 값이 바뀌지 않게 한다
  (Rust판은 [keys]를 읽지도 쓰지도 않는다, D042).
- 출력: crates/dbr-core/tests/fixtures/config/
    {이름}.ini         입력 ini (CASES 바이트 그대로)
    loaded.json        이름별로 원본이 읽은 값 (파일 없음은 "missing")
    {이름}.saved.ini   SAVE_CASES: 읽은 뒤 CHANGES를 적용하고 원본이 저장한 파일 (Windows에서 만들면 CRLF)
"""

import json
import os
import shutil
import tempfile
import types

from make_live_golden import load

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "crates", "dbr-core", "tests", "fixtures", "config")

with open(os.path.join(ROOT, "DJ_Bus_Config.example.ini"), "rb") as f:
    EXAMPLE = f.read()

CASES = {
    "example": EXAMPLE,
    "values": (
        "[keys]\nmain_key = gAAAAABkeyvalue==\nback_key = \n\n"
        "[options]\nautostart = TRUE\nsource_sheet = no\nrefresh_interval = 40\ntheme = dark\nlog_file = off\nwindow = 10,20,1350,1000\n\n"
        "[routes]\nselected =  100100001:110A고려대 , ,bad,100100002:143,100100001:110A새이름\n\n"
        "[route_rules]\n143 = 4, 2\n1020 = 10\n110A고려대 = 6,3\n"
    ).encode("utf-8"),
    "interval_abc": b"[options]\nrefresh_interval = abc\nautostart = on\n",
    "interval_5": b"[options]\nrefresh_interval = 5\nsource_sheet = off\n",
    "rules_bad": "[routes]\nselected = 1:143\n[route_rules]\n143 = 4,2\n1020 = x,5\n1113 = 14,7\n".encode("utf-8"),
    "dup_key": b"[options]\nautostart = on\nautostart = off\nrefresh_interval = 40\n",
    "dup_section": b"[options]\nrefresh_interval = 40\n[options]\nautostart = on\n",
    "no_header":b"autostart = on\n[options]\nrefresh_interval = 40\n",
    "bom": "\ufeff[options]\nrefresh_interval = 40\n".encode("utf-8"),
    "syntax": (
        "[options]\n# 주석\n  ; 들여 쓴 주석\nrefresh_interval: 30\ntheme = light\nlog_file = on\nwindow = 1,2,3\n\n"
        "[Options]\nautostart = on\n\n"
        "[routes]\nselected = 1:a,\n  2:b\n\n[etc]\nx = 1\n  y\n\n[keys]\nmain_key =\nback_key =\n"
    ).encode("utf-8"),
    "crlf": b"[options]\r\nautostart = yes\r\nrefresh_interval = 15\r\n",
}

# 저장 비교: 입력에 [keys]·theme·log_file이 있어야 원본(없으면 [keys]를 새로 만들고 theme·log_file을 모름)과 Rust판([keys]를 안 만들고 theme·log_file을 늘 씀)의 결과가 같다
SAVE_CASES = ("values", "syntax")
CHANGES = {"refresh_interval": 60, "autostart": True, "add_route": ("100100099", "1113"), "rule": ("1113", (14, 7))}


def recorder(mod, path):
    s = types.SimpleNamespace()
    for name in ("_load_config", "_save_config"):
        setattr(s, name, types.MethodType(getattr(mod.DJBusRecorder, name), s))
    s._enc_key = s._dec_key = lambda v: v
    s._CFG_FILE = path
    s.api_key_main = s.api_key_back = ""
    s.opt_autostart, s.opt_source_sheet, s.refresh_interval = False, mod.EXCEL_SOURCE_SHEET, 25
    s.selected_routes, s.route_rules = {}, dict(mod.DEFAULT_ROUTE_RULES)
    return s


def values(s):
    return {
        "autostart": s.opt_autostart,
        "source_sheet": s.opt_source_sheet,
        "refresh_interval": s.refresh_interval,
        "selected": [[rid, rnm] for rid, rnm in s.selected_routes.items()],
        "rules": [[rnm, t, sh] for rnm, (t, sh) in s.route_rules.items()],
    }


def main():
    mod, _ = load()
    os.makedirs(OUT, exist_ok=True)
    loaded = {}
    tmp = tempfile.mkdtemp()
    try:
        s = recorder(mod, os.path.join(tmp, "missing.ini"))
        s._load_config()
        loaded["missing"] = values(s)
        for name, data in CASES.items():
            with open(os.path.join(OUT, f"{name}.ini"), "wb") as f:
                f.write(data)
            path = os.path.join(tmp, f"{name}.ini")
            with open(path, "wb") as f:
                f.write(data)
            s = recorder(mod, path)
            s._load_config()
            loaded[name] = values(s)
            if name in SAVE_CASES:
                s.refresh_interval = CHANGES["refresh_interval"]
                s.opt_autostart = CHANGES["autostart"]
                rid, rnm = CHANGES["add_route"]
                s.selected_routes[rid] = rnm
                rnm, rule = CHANGES["rule"]
                s.route_rules[rnm] = rule
                s._save_config()
                shutil.copyfile(path, os.path.join(OUT, f"{name}.saved.ini"))
    finally:
        shutil.rmtree(tmp)
    with open(os.path.join(OUT, "loaded.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump({"changes": CHANGES, "loaded": loaded}, f, ensure_ascii=False, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main()
