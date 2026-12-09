"""버스 아이콘(일반·저상 32·64px)과 공공누리 마크를 만든다 (D051, D052).

실행: .venv/Scripts/python.exe assets/make_icons.py [Noto Sans KR 글꼴 경로]
- 일반: bus.png(512px)를 그 크기로 줄인다.
- 저상: 줄인 일반 아이콘의 유리창 가운데에 "저상"을 그 크기에서 직접 그린다
  (Noto Sans KR Black, SIL OFL 1.1 — licenses/OFL-NotoSansKR.txt).
- 공공누리 마크: 파이썬 원본의 GG_IMG_B64를 그대로 파일로 꺼낸다.
같은 입력이면 같은 바이트가 나온다.
"""

import base64
import os
import re
import sys

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtCore import QRectF, Qt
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
TEXT_COLOR = QColor(16, 40, 80)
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
    font.setWeight(QFont.Black)
    font.setVariableAxis(QFont.Tag("wght"), 900)
    font.setHintingPreference(QFont.PreferNoHinting)
    # 유리창 폭 88%·높이 80% 안에 드는 가장 큰 크기 (0.25px 단위, QImage 96dpi라 pt = px * 0.75)
    px = box.height()
    while True:
        font.setPointSizeF(px * 0.75)
        r = QFontMetricsF(font, img).tightBoundingRect(TEXT)
        if r.width() <= box.width() * 0.88 and r.height() <= box.height() * 0.80:
            break
        px -= 0.25
    p = QPainter(img)
    p.setRenderHint(QPainter.Antialiasing)
    p.setRenderHint(QPainter.TextAntialiasing)
    p.setFont(font)
    p.setPen(TEXT_COLOR)
    c = box.center()
    p.drawText(c.x() - r.center().x(), c.y() - r.center().y(), TEXT)
    p.end()
    print(f"bus_low_{n}: 글자 {px:.2f}px, 유리창 {box.width():.1f}x{box.height():.1f}")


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
