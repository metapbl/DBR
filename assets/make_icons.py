"""버스 아이콘(일반·저상 32·64px)과 공공누리 마크를 만든다 (D051, D052).

실행: .venv/Scripts/python.exe assets/make_icons.py [Noto Sans KR 글꼴 경로]
- 일반: bus.png(512px)를 그 크기로 줄인다.
- 저상: 줄인 일반 아이콘의 유리창을 정수 픽셀 흰 사각형으로 칠하고, 가운데에 "저상"을
  그 크기에서 정수 픽셀 크기·위치로 직접 그린다 (번지지 않게, D073)
  (Noto Sans KR 굵기 800, SIL OFL 1.1 — licenses/OFL-NotoSansKR.txt).
- 공공누리 마크: 파이썬 원본의 GG_IMG_B64를 그대로 파일로 꺼낸다.
같은 입력이면 같은 바이트가 나온다.
"""

import base64
import os
import re
import sys

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import (
    QColor,
    QFont,
    QFontDatabase,
    QFontMetricsF,
    QGuiApplication,
    QImage,
    QPainter,
)

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
FONT = sys.argv[1] if len(sys.argv) > 1 else "C:/Windows/Fonts/NotoSansKR-VF.ttf"
WINDSHIELD = (72, 55, 439, 290)  # bus.png(512px)의 흰 유리창 (x0, y0, x1, y1)
TEXT = "저상"
TEXT_COLOR = QColor(0, 0, 0)
WEIGHT = 800
SIZES = (32, 64)


def scaled_bus(src: QImage, n: int) -> QImage:
    return src.scaled(n, n, Qt.IgnoreAspectRatio, Qt.SmoothTransformation).convertToFormat(
        QImage.Format_ARGB32
    )


def draw_low(img: QImage, family: str) -> None:
    n = img.width()
    x0, y0, x1, y1 = (v * n / 512 for v in WINDSHIELD)
    box = QRectF(x0, y0, x1 - x0, y1 - y0)
    font = QFont(family)
    font.setVariableAxis(QFont.Tag("wght"), WEIGHT)
    font.setHintingPreference(QFont.PreferFullHinting)
    # 유리창 폭 92%·높이 85% 안에 드는 가장 큰 정수 픽셀 크기
    px = int(box.height())
    while True:
        font.setPixelSize(px)
        r = QFontMetricsF(font, img).tightBoundingRect(TEXT)
        if r.width() <= box.width() * 0.92 and r.height() <= box.height() * 0.85:
            break
        px -= 1
    p = QPainter(img)
    # 줄인 유리창 가장자리의 회색 픽셀을 흰색으로 덮는다
    p.fillRect(
        QRectF(round(x0), round(y0), round(x1) - round(x0), round(y1) - round(y0)),
        QColor(255, 255, 255),
    )
    p.setRenderHint(QPainter.Antialiasing)
    p.setRenderHint(QPainter.TextAntialiasing)
    p.setFont(font)
    p.setPen(TEXT_COLOR)
    c = box.center()
    p.drawText(QPointF(round(c.x() - r.center().x()), round(c.y() - r.center().y())), TEXT)
    p.end()
    print(f"bus_low_{n}: 글자 {px}px, 유리창 {box.width():.1f}x{box.height():.1f}")


def main() -> None:
    QGuiApplication([])
    fid = QFontDatabase.addApplicationFont(FONT)
    if fid < 0:
        sys.exit(f"글꼴을 못 읽음: {FONT}")
    family = QFontDatabase.applicationFontFamilies(fid)[0]
    src = QImage(os.path.join(HERE, "bus.png"))
    for n in SIZES:
        img = scaled_bus(src, n)
        img.save(os.path.join(HERE, f"bus_{n}.png"))
        draw_low(img, family)
        img.save(os.path.join(HERE, f"bus_low_{n}.png"))

    py = open(os.path.join(ROOT, "DJ_Bus_Drive_Recorder_v1_60.py"), encoding="utf-8").read()
    mark = base64.b64decode(re.search(r'GG_IMG_B64\s*=\s*"([^"]+)"', py).group(1))
    with open(os.path.join(HERE, "kogl.png"), "wb") as f:
        f.write(mark)


if __name__ == "__main__":
    main()
