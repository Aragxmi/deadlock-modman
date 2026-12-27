"""Draw the app icon: the same bolt as in the app, on a green door plate."""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from PySide6.QtCore import QRectF, Qt
from PySide6.QtGui import QColor, QGuiApplication, QImage, QPainter, QPen
from deadbolt.ui import theme as t
from deadbolt.ui.widgets import paint_bolt

app = QGuiApplication(sys.argv)
img = QImage(256, 256, QImage.Format_ARGB32_Premultiplied)
img.fill(Qt.transparent)
p = QPainter(img)
p.setRenderHint(QPainter.Antialiasing)
p.setPen(QPen(QColor(t.GROOVE), 5))
p.setBrush(QColor(t.DOOR))
p.drawRoundedRect(QRectF(10.5, 10.5, 235, 235), 40, 40)
paint_bolt(p, QRectF(34, 76, 188, 104), 1.0)
p.end()
img.save(str(Path(__file__).resolve().parent.parent / "deadbolt/assets/icon.png"))
