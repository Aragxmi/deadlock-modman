"""Small shared widgets."""

from __future__ import annotations

import time

from PySide6.QtCore import QEasingCurve, QPointF, QRectF, QSize, Qt, QVariantAnimation, Signal
from PySide6.QtGui import QColor, QFontMetrics, QLinearGradient, QPainter, QPen
from PySide6.QtWidgets import (QAbstractButton, QDialog, QFrame, QHBoxLayout, QLabel, QLayout, QPushButton, QSizePolicy,
                               QVBoxLayout, QWidget)

from . import theme as t


def paint_bolt(p: QPainter, r: QRectF, travel: float, enabled: bool = True, hover: bool = False) -> None:
    """A deadbolt seen from the front. travel is 0 (open) to 1 (locked)."""
    p.setRenderHint(QPainter.Antialiasing)
    h = r.height()
    strike_w = h * 0.52
    gap = max(3.0, h * 0.16)
    case = QRectF(r.left(), r.top(), r.width() - strike_w - gap, h)
    strike = QRectF(r.right() - strike_w, r.top(), strike_w, h)
    radius = max(2.0, h * 0.10)

    p.setPen(QPen(QColor(t.SAGE if hover else t.GROOVE), 1))
    p.setBrush(QColor(t.RAISED))
    p.drawRoundedRect(case.adjusted(0.5, 0.5, -0.5, -0.5), radius, radius)
    p.drawRoundedRect(strike.adjusted(0.5, 0.5, -0.5, -0.5), radius, radius)

    # The slot that the bolt runs in.
    slot_h = h * 0.46
    top = r.center().y() - slot_h / 2
    p.setPen(Qt.NoPen)
    p.setBrush(QColor(t.WELL))
    p.drawRect(QRectF(case.left() + h * 0.2, top, case.width() - h * 0.2, slot_h))
    p.drawRect(QRectF(strike.left(), top, strike_w * 0.62, slot_h))

    bolt_h = slot_h * 0.8
    length = case.width() * 0.62
    start = case.left() + h * 0.24
    end = strike.left() + strike_w * 0.5 - length
    x = start + (end - start) * travel
    bolt = QRectF(x, r.center().y() - bolt_h / 2, length, bolt_h)
    mix = travel if enabled else travel * 0.35
    light, dark = _mix("#8DA398", "#F1C566", mix), _mix("#5F756B", "#B98A2F", mix)
    g = QLinearGradient(bolt.topLeft(), bolt.bottomLeft())
    g.setColorAt(0, light)
    g.setColorAt(0.45, _mix("#7C9287", t.BRASS, mix))
    g.setColorAt(1, dark)
    p.setBrush(g)
    p.drawRoundedRect(bolt, bolt_h * 0.18, bolt_h * 0.18)

    # The knob.
    knob_w = max(3.0, h * 0.15)
    knob = QRectF(bolt.left() + length * 0.24, r.center().y() - h * 0.36, knob_w, h * 0.72)
    p.setBrush(light)
    p.setPen(QPen(dark, max(1.0, h * 0.02)))
    p.drawRoundedRect(knob, knob_w * 0.45, knob_w * 0.45)


def _mix(a: str, b: str, amount: float) -> QColor:
    x, y = QColor(a), QColor(b)
    return QColor(*(round(p + (q - p) * amount) for p, q in
                    ((x.red(), y.red()), (x.green(), y.green()), (x.blue(), y.blue()))))


class Bolt(QAbstractButton):
    """An on/off switch in the form of a deadbolt."""

    def __init__(self, size: QSize, parent: QWidget | None = None):
        super().__init__(parent)
        self.setCheckable(True)
        self.setCursor(Qt.PointingHandCursor)
        self.setFixedSize(size + QSize(8, 8))
        self._travel = 0.0
        self._anim = QVariantAnimation(self)
        self._anim.setDuration(170)
        self._anim.setEasingCurve(QEasingCurve.OutCubic)
        self._anim.valueChanged.connect(self._move)
        self.toggled.connect(self._slide)

    def set_on(self, on: bool) -> None:
        """Set the position with no signal."""
        if on == self.isChecked() and self._anim.state() != QVariantAnimation.Running:
            self._travel = float(on)
            self.update()
            return
        self.blockSignals(True)
        self.setChecked(on)
        self.blockSignals(False)
        self._slide(on)

    def _slide(self, on: bool) -> None:
        self._anim.stop()
        if not self.isVisible():
            self._move(float(on))
            return
        self._anim.setStartValue(self._travel)
        self._anim.setEndValue(float(on))
        self._anim.start()

    def _move(self, value: float) -> None:
        self._travel = value
        self.update()

    def enterEvent(self, e) -> None:
        self.update()

    def leaveEvent(self, e) -> None:
        self.update()

    def paintEvent(self, _e) -> None:
        p = QPainter(self)
        paint_bolt(p, QRectF(self.rect()).adjusted(4, 4, -4, -4), self._travel, self.isEnabled(), self.underMouse())
        if self.hasFocus():
            p.setBrush(Qt.NoBrush)
            p.setPen(QPen(QColor(t.BRASS), 2))
            p.drawRoundedRect(QRectF(self.rect()).adjusted(1, 1, -1, -1), 4, 4)


class Elided(QLabel):
    """One line of text that ends in "..." if there is no room."""

    clicked = Signal()

    def __init__(self, text: str = "", fixed: int = 0):
        super().__init__()
        self._full = text
        self.setTextFormat(Qt.PlainText)
        if fixed:
            self.setFixedWidth(fixed)
        else:
            self.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)
            self.setMinimumWidth(40)

    def setText(self, text: str) -> None:
        self._full = text
        self.update()

    def text(self) -> str:
        return self._full

    def sizeHint(self) -> QSize:
        fm = QFontMetrics(self.font())
        return QSize(fm.horizontalAdvance(self._full) + 4, fm.height())

    def paintEvent(self, _e) -> None:
        p = QPainter(self)
        p.setPen(self.palette().color(self.foregroundRole()))
        p.setFont(self.font())
        shown = self.fontMetrics().elidedText(self._full, Qt.ElideRight, self.width())
        p.drawText(self.rect(), int(self.alignment() | Qt.AlignVCenter), shown)
        self.setToolTip(self._full if shown != self._full else "")


class Grip(QWidget):
    """The handle that the user drags to change the order."""

    pressed = Signal()
    moved = Signal(QPointF)
    released = Signal()

    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.setFixedSize(22, 44)
        self.setCursor(Qt.OpenHandCursor)
        self.setToolTip("Drag to change the order")

    def paintEvent(self, _e) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        p.setPen(Qt.NoPen)
        p.setBrush(QColor(t.SAGE if self.underMouse() else "#6C877B"))
        for x in (8, 14):
            for y in (14, 21, 28):
                p.drawEllipse(QPointF(x, y), 1.7, 1.7)

    def enterEvent(self, e) -> None:
        self.update()

    def leaveEvent(self, e) -> None:
        self.update()

    def mousePressEvent(self, e) -> None:
        if e.button() == Qt.LeftButton:
            self.setCursor(Qt.ClosedHandCursor)
            self.pressed.emit()

    def mouseMoveEvent(self, e) -> None:
        if e.buttons() & Qt.LeftButton:
            self.moved.emit(e.globalPosition())

    def mouseReleaseEvent(self, e) -> None:
        self.setCursor(Qt.OpenHandCursor)
        self.released.emit()


class Dialog(QDialog):
    """A dialog that is tall enough for its wrapped text."""

    def showEvent(self, e) -> None:
        super().showEvent(e)
        self.ensurePolished()
        width, box = max(self.width(), self.minimumWidth()), self.layout()
        box.activate()
        tall = max(box.totalHeightForWidth(width), box.totalMinimumSize().height())
        self.setMinimumHeight(tall)
        self.resize(width, tall)


def label(text: str = "", name: str = "", wrap: bool = False, select: bool = False) -> QLabel:
    w = QLabel(text)
    w.setTextFormat(Qt.PlainText)
    if name:
        w.setObjectName(name)
    if wrap:
        w.setWordWrap(True)
    if select:
        w.setTextInteractionFlags(Qt.TextSelectableByMouse)
    return w


def button(text: str, on_click=None, name: str = "", tip: str = "") -> QPushButton:
    b = QPushButton(text)
    if name:
        b.setObjectName(name)
    if tip:
        b.setToolTip(tip)
    if on_click:
        b.clicked.connect(lambda: on_click())
    b.setCursor(Qt.PointingHandCursor)
    b.setAutoDefault(False)
    return b


def line() -> QFrame:
    f = QFrame()
    f.setObjectName("line")
    f.setFixedHeight(1)
    return f


def column(*items, margins=(0, 0, 0, 0), spacing: int = 0) -> QVBoxLayout:
    return _fill(QVBoxLayout(), items, margins, spacing)


def row(*items, margins=(0, 0, 0, 0), spacing: int = 0) -> QHBoxLayout:
    return _fill(QHBoxLayout(), items, margins, spacing)


def _fill(box, items, margins, spacing):
    box.setContentsMargins(*margins)
    box.setSpacing(spacing)
    for item in items:
        if item is None:
            box.addStretch(1)
        elif isinstance(item, int):
            box.addSpacing(item)
        elif isinstance(item, QLayout):
            box.addLayout(item)
        else:
            box.addWidget(item)
    return box


def clear(layout) -> None:
    while layout.count():
        item = layout.takeAt(0)
        if item.widget():
            item.widget().hide()
            item.widget().deleteLater()
        elif item.layout():
            clear(item.layout())


def size_text(n: int) -> str:
    if n >= 1024**3:
        return f"{n / 1024**3:.1f} GB"
    if n >= 1024**2:
        return f"{n / 1024**2:.0f} MB" if n >= 10 * 1024**2 else f"{n / 1024**2:.1f} MB"
    return f"{max(1, n // 1024)} KB" if n else "0 KB"


def date_text(ts: int) -> str:
    if not ts:
        return "unknown"
    d = time.localtime(ts)
    return f"{d.tm_mday} {'Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec'.split()[d.tm_mon - 1]} {d.tm_year}"


def count_text(n: int) -> str:
    if n >= 1_000_000:
        return f"{n / 1_000_000:.1f}M"
    if n >= 10_000:
        return f"{n // 1000}K"
    return f"{n:,}"


def plural(n: int, one: str, many: str = "") -> str:
    return f"{n} {one if n == 1 else many or one + 's'}"
