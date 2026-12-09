"""분석 기준 파일(골든) 생성: 대진여객운행분석기 v2.4의 분석 함수를 화면 없이 불러 _분석완료를 만든다 (계획 1 작업 4, D004).

사용 (Daejin 폴더에서, pandas·openpyxl이 있는 파이썬으로):
    .venv\\Scripts\\python.exe tools\\make_analysis_golden.py

- 입력: crates/dbr-core/tests/fixtures/analysis/*_완료.xlsx
- 출력: 같은 폴더에 *_분석완료.xlsx
- 분석기 경로: ../대진여객운행분석기v2.4.py (BUS 폴더). 다르면 환경 변수 DBR_ANALYZER로 지정
- 같은 입력으로 두 번 만들어 셀 값·수식·서식·열 폭·조건부 서식이 같은지 확인하고, 다르면 실패한다
"""

import glob
import importlib.util
import os
import sys
import tempfile
import types

from openpyxl import load_workbook

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FIXTURES = os.path.join(ROOT, "crates", "dbr-core", "tests", "fixtures", "analysis")
ANALYZER = os.environ.get("DBR_ANALYZER", os.path.join(os.path.dirname(ROOT), "대진여객운행분석기v2.4.py"))


def load_analyzer():
    # 화면 라이브러리(tkinterdnd2)는 분석에 쓰이지 않으므로 빈 모듈로 대신한다
    sys.modules.setdefault("tkinterdnd2", types.SimpleNamespace(DND_FILES=None, TkinterDnD=None))
    spec = importlib.util.spec_from_file_location("analyzer_v24", ANALYZER)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return object.__new__(mod.ExcelProcessorApp)


def snapshot(path):
    """비교용: 시트별 셀 값·수식·서식, 열 폭, 조건부 서식 규칙."""
    wb = load_workbook(path)
    out = {}
    for ws in wb.worksheets:
        cells = {}
        for row in ws.iter_rows():
            for c in row:
                if c.value is not None or c.has_style:
                    cells[c.coordinate] = (c.value, c.number_format, repr(c.font), repr(c.fill),
                                           repr(c.border), repr(c.alignment))
        widths = {k: v.width for k, v in ws.column_dimensions.items()}
        cf = [(str(r.sqref), [repr(x) for x in r.rules]) for r in ws.conditional_formatting]
        out[ws.title] = (cells, widths, cf)
    return wb.sheetnames, out


def main():
    app = load_analyzer()
    inputs = sorted(glob.glob(os.path.join(FIXTURES, "*_완료.xlsx")))
    if not inputs:
        sys.exit(f"입력 파일이 없습니다: {FIXTURES}")
    for src in inputs:
        dst = src.replace("_완료.xlsx", "_분석완료.xlsx")
        with tempfile.TemporaryDirectory() as tmp:
            again = os.path.join(tmp, "again.xlsx")
            app.process_excel(src, dst)
            app.process_excel(src, again)
            if snapshot(dst) != snapshot(again):
                sys.exit(f"같은 입력인데 결과가 다릅니다: {os.path.basename(src)}")
        print(f"OK {os.path.basename(dst)} (두 번 만들어 같음)")


if __name__ == "__main__":
    main()
