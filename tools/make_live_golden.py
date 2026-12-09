"""실시간 저장 기준 파일(골든) 생성: 파이썬판 v1.60의 저장 메서드를 화면 없이 빌려 실시간·완료 파일을 만든다 (계획 1 작업 10).

사용 (Daejin 폴더에서, .venv 파이썬으로):
    .venv\\Scripts\\python.exe tools\\make_live_golden.py

- 원본 메서드(_core_excel_save·_rotate_live_file·_write_source_sheet·_axs)를 고치지 않고 쓰고, 시계만 고정한다.
  완료 뒤 분석(_start_day_analysis)은 부르지 않는다 (분석은 작업 7에서 v2.4와 비교함).
- 출력: crates/dbr-core/tests/fixtures/live/
    live.xlsx        02:59:59와 03:00:00 기록이 있는 실시간 파일 (시트: 출처, 2026-12-08, 2026-12-09)
    done.xlsx        완료 전환으로 이름이 바뀐 파일 (12-08 영업일 기록만)
    live_empty.xlsx  완료 전환 직후 새 실시간 파일 (기록 없음 → 오늘 날짜 빈 시트)
- 기록 행은 crates/dbr-core/tests/record.rs의 RECORDS와 같아야 한다.
"""

import glob
import importlib.util
import os
import shutil
import tempfile
import types
from datetime import datetime

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RECORDER = os.path.join(ROOT, "DJ_Bus_Drive_Recorder_v1_60.py")
OUT = os.path.join(ROOT, "crates", "dbr-core", "tests", "fixtures", "live")

RECORDS = [
    ("2026-12-08 04:10:05", "운행시작", "정릉산장아파트 (08161)", "143", "서울74사1967"),
    ("2026-12-08 22:30:00", "운행종료", "대진여객차고지 (08344)", "143", "서울74사1967"),
    ("2026-12-09 02:59:59", "운행종료", "대진여객차고지 (08344)", "1113", "서울74사2001"),
    ("2026-12-09 03:00:00", "운행시작", "정릉북한산국립공원입구 (08160)", "110A고려대", "서울74사2068"),
]
ROUTES = ["110A고려대", "143", "1113"]
METHODS = ("_core_excel_save", "_rotate_live_file", "_write_source_sheet", "_axs")


def load():
    clock = types.SimpleNamespace(now=datetime(2000, 1, 1))
    spec = importlib.util.spec_from_file_location("dbr_v160", RECORDER)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)

    class FrozenDatetime(datetime):
        @classmethod
        def now(cls, tz=None):
            return clock.now

    mod.datetime = FrozenDatetime
    return mod, clock


def saver(mod, folder, logs):
    s = types.SimpleNamespace()
    for name in METHODS:
        setattr(s, name, types.MethodType(getattr(mod.DJBusRecorder, name), s))
    s.current_dir = folder
    s.auto_save_path = os.path.join(folder, f"대진여객운행기록_{mod.datetime.now():%Y%m%d_%H%M%S}.xlsx")
    s.recorded_data, s._completed_dates_saved, s._saved_record_count = [], set(), 0
    s.opt_source_sheet = True
    s.routes = [{"rnm": r} for r in ROUTES]
    s.log = logs.append
    s._start_day_analysis = lambda path: None
    return s


def main():
    mod, clock = load()
    os.makedirs(OUT, exist_ok=True)
    logs = []
    with tempfile.TemporaryDirectory() as tmp:
        a = os.path.join(tmp, "a")
        os.mkdir(a)
        clock.now = datetime(2026, 12, 9, 3, 30, 0)
        s = saver(mod, a, logs)
        s.recorded_data = list(RECORDS)
        s._core_excel_save(s.auto_save_path, False)
        shutil.copy(s.auto_save_path, os.path.join(OUT, "live.xlsx"))

        b = os.path.join(tmp, "b")
        os.mkdir(b)
        clock.now = datetime(2026, 12, 9, 10, 0, 0)
        s = saver(mod, b, logs)
        s.recorded_data = list(RECORDS[:3])
        s._core_excel_save(s.auto_save_path, False)
        clock.now = datetime(2026, 12, 9, 10, 0, 5)
        s._core_excel_save(s.auto_save_path, True)
        (done,) = glob.glob(os.path.join(b, "*_완료.xlsx"))
        shutil.copy(done, os.path.join(OUT, "done.xlsx"))
        shutil.copy(s.auto_save_path, os.path.join(OUT, "live_empty.xlsx"))
        print("\n".join(logs))
        print(sorted(os.listdir(b)))
    print("만듦:", sorted(os.listdir(OUT)))


if __name__ == "__main__":
    main()
