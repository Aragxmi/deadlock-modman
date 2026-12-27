"""The page with the installed mods and the state of gameinfo.gi."""

from __future__ import annotations

from PySide6.QtCore import QPoint, QPointF, QRectF, QSize, Qt, QTimer, Signal
from PySide6.QtGui import QColor, QPainter, QPainterPath
from PySide6.QtWidgets import (QFrame, QGridLayout, QHBoxLayout, QLineEdit, QMenu, QScrollArea, QVBoxLayout,
                               QWidget)

from ..library import Mod
from ..vpk import describe
from . import theme as t
from .widgets import (Bolt, Dialog, Elided, Grip, button, clear, column, date_text, label, line, plural, row, size_text)

THUMB = QSize(108, 61)


class Thumb(QWidget):
    def __init__(self, window, mod: Mod, size: QSize = THUMB):
        super().__init__()
        self.window_, self.mod = window, mod
        self.setFixedSize(size)
        window.images.ready.connect(self._ready)

    def _ready(self, key: str) -> None:
        if self.mod.thumb and self.mod.thumb in key:
            self.update()

    def paintEvent(self, _e) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        path = QPainterPath()
        path.addRoundedRect(QRectF(self.rect()), 3, 3)
        p.setClipPath(path)
        p.fillRect(self.rect(), QColor(t.WELL))
        lib = self.window_.service.library
        source = lib.thumb_path(self.mod) if lib else None
        blur = self.mod.mature and not self.window_.service.settings["show_mature"]
        pix = self.window_.images.get(source, self.size() * self.devicePixelRatio(), blur)
        if pix:
            p.setOpacity(1.0 if self.mod.enabled else 0.45)
            p.drawPixmap(self.rect(), pix)
        else:
            paint_no_image(p, QRectF(self.rect()), self.mod.model == "Sound", self.mod.mod_id or hash(self.mod.id))


def paint_no_image(p: QPainter, r: QRectF, sound: bool, seed: int) -> None:
    """Sounds get a waveform. Mods without a picture get a file outline."""
    p.setRenderHint(QPainter.Antialiasing)
    p.setPen(Qt.NoPen)
    p.setBrush(QColor(t.GROOVE))
    if sound:
        n, step = 21, r.width() * 0.7 / 21
        value = seed * 2654435761 % 2**32
        for i in range(n):
            value = (value * 1103515245 + 12345) % 2**31
            tall = r.height() * (0.10 + 0.5 * (value % 1000) / 1000 * (1 - abs(i - n / 2) / n))
            p.drawRoundedRect(QRectF(r.left() + r.width() * 0.15 + i * step, r.center().y() - tall / 2, step * 0.55, tall), 1, 1)
    else:
        s = r.height() * 0.42
        box = QRectF(r.center().x() - s * 0.6, r.center().y() - s * 0.5, s * 1.2, s)
        p.drawRoundedRect(box, 2, 2)
        p.setBrush(QColor(t.WELL))
        p.drawRect(QRectF(box.left(), box.top() + s * 0.24, box.width(), max(1.5, s * 0.07)))
        p.drawRect(QRectF(box.center().x() - s * 0.13, box.top() + s * 0.24, s * 0.26, s * 0.2))


class ModRow(QFrame):
    def __init__(self, window, mod: Mod, note: str, problem: str, can_drag: bool):
        super().__init__()
        self.mod, self.window_ = mod, window
        self.setObjectName("modrow")
        self.setStyleSheet(f"#modrow {{ border-bottom: 1px solid {t.GROOVE}; }}")
        self.setFixedHeight(88 if note or problem else 80)

        self.grip = Grip()
        self.grip.setEnabled(can_drag)
        self.grip.setVisible(can_drag)
        self.slot = label("")
        self.slot.setFont(t.title_font(28, 500))
        self.slot.setFixedWidth(34)
        self.slot.setAlignment(Qt.AlignCenter)
        self.show_slot()

        self.name = Elided(mod.name)
        self.name.setFont(t.title_font(23))
        about = mod.subcategory or mod.category
        if mod.known:
            text = f"{about} by {mod.author}" if about else f"by {mod.author}"
            if len(window.service.library.by_source(mod.model, mod.mod_id)) > 1 and mod.option:
                text = f"{mod.option}. {text}"  # tell the options of one page apart
        elif mod.file_name:
            text = f"Added from the file {mod.file_name}"
        else:
            idx = window.service.library.index(mod.paks[0])
            about = describe(idx.files) if idx else ""
            text = "Not identified. " + (f"It changes {about}." if about else "Link its GameBanana page from the More menu.")
        sub = Elided(text)
        sub.setObjectName("muted")
        middle = column(None, self.name, sub, margins=(0, 2, 0, 5), spacing=1)
        if problem or note:
            extra = Elided(problem or note)
            extra.setObjectName("problem" if problem else "muted")
            if not problem:
                extra.setFont(t.body_font(13))
            middle.addWidget(extra)
        middle.addStretch(1)

        self.version = Elided(mod.version, fixed=88)
        self.version.setObjectName("muted")
        self.version.setAlignment(Qt.AlignRight)
        size = label(size_text(mod.size), "muted")
        size.setFixedWidth(64)
        size.setAlignment(Qt.AlignRight | Qt.AlignVCenter)

        self.switch = Bolt(QSize(66, 26))
        self.switch.set_on(mod.enabled)
        self.switch.setEnabled(not mod.missing)
        self.switch.setAccessibleName(f"Turn {mod.name} on or off")
        self.switch.setToolTip("Turn this mod off" if mod.enabled else "Turn this mod on")
        self.switch.clicked.connect(lambda: window.toggle_mod(mod, self.switch.isChecked()))
        self.more = button("More", self.menu, tip="More actions for this mod")

        parts: list = [self.grip, self.slot, 10, Thumb(window, mod), 16]
        box = row(*parts, margins=(6, 0, 18, 0))
        box.addLayout(middle, 1)
        box.addSpacing(14)
        for w in (self.version, size):
            box.addWidget(w)
        box.addSpacing(20)
        if update := window.updates.get(mod.id):
            box.addWidget(button("Update" if update.pick else "Choose update", lambda: window.update_one(mod), "main"))
            box.addSpacing(10)
        elif mod.missing and mod.known:
            box.addWidget(button("Install again", lambda: window.reinstall(mod), "main"))
            box.addSpacing(10)
        box.addWidget(self.switch)
        box.addSpacing(10)
        box.addWidget(self.more)
        self.setLayout(box)

        color = t.BONE if mod.enabled else t.SAGE
        self.name.setStyleSheet(f"color: {color};")
        self.setContextMenuPolicy(Qt.CustomContextMenu)
        self.customContextMenuRequested.connect(lambda pos: self.menu(self.mapToGlobal(pos)))

    def show_slot(self) -> None:
        slots = self.mod.slots
        self.slot.setText(f"{slots[0]:02d}" if slots else "")
        self.slot.setStyleSheet(f"color: {t.SAGE};")
        self.slot.setToolTip("Loaded as " + ", ".join(f"pak{s:02d}_dir.vpk" for s in slots) if slots else "")

    def set_dragged(self, on: bool) -> None:
        color = t.RAISED if on else "transparent"
        self.setStyleSheet(f"#modrow {{ background: {color}; border-bottom: 1px solid {t.GROOVE}; }}")

    def menu(self, at: QPoint | None = None) -> None:
        w, mod = self.window_, self.mod
        m = QMenu(self)
        m.addAction("Show details", lambda: DetailsDialog(w, mod).exec())
        if mod.known:
            m.addAction("Open the mod page", lambda: w.open_mod(mod.model, mod.mod_id))
            m.addAction("Open in the web browser", lambda: w.open_external(mod.url))
        else:
            m.addAction("Link a GameBanana page", lambda: w.identify(mod))
        m.addSeparator()
        order = [x.id for x in w.service.library.mods]
        i = order.index(mod.id) if mod.id in order else 0
        for text, to, ok in (("Move to the top", 0, i > 0), ("Move up", i - 1, i > 0), ("Move down", i + 1, i < len(order) - 1)):
            m.addAction(text, lambda to=to: w.move_mod(mod, to)).setEnabled(ok)
        m.addSeparator()
        m.addAction("Remove", lambda: w.remove_mod(mod))
        m.exec(at or self.more.mapToGlobal(QPoint(0, self.more.height() + 2)))
        m.deleteLater()


class InstalledPage(QWidget):
    reordered = Signal(list)

    def __init__(self, window):
        super().__init__()
        self.window_ = window
        self.setObjectName("page")
        self.rows: list[ModRow] = []
        self._dragged: ModRow | None = None

        # The strip: the big bolt is the state of gameinfo.gi.
        self.bolt = Bolt(QSize(196, 70))
        self.bolt.setAccessibleName("Turn all mods on or off")
        self.bolt.clicked.connect(lambda: window.set_mods_on(self.bolt.isChecked()))
        self.state = label("", "title")
        self.detail = label("", "muted", wrap=True)
        self.fix = button("Update gameinfo.gi", window.update_gameinfo,
                          tip="Write the mod lines in the correct place in gameinfo.gi")
        self.update_all = button("Update mods", window.update_mods, "main",
                                 "Update gameinfo.gi, then install new mod versions from GameBanana")
        strip = QFrame()
        strip.setObjectName("strip")
        text = column(None, self.state, self.detail, None, spacing=0)
        box = row(self.bolt, 22, margins=(24, 18, 24, 18))
        box.addLayout(text, 1)
        box.addSpacing(20)
        box.addWidget(self.fix)
        box.addSpacing(10)
        box.addWidget(self.update_all)
        strip.setLayout(box)

        self.count = label("", "muted")
        self.filter = QLineEdit()
        self.filter.setPlaceholderText("Filter by name, author or hero")
        self.filter.setClearButtonEnabled(True)
        self.filter.setMaximumWidth(290)
        self.filter.textChanged.connect(lambda _t: self.rebuild())
        self.tools = QWidget()
        tools = row(self.count, None, margins=(24, 14, 18, 10), spacing=10)
        tools.addWidget(self.filter, 2)
        tools.addWidget(button("Add a file", window.add_file, tip="Install a mod from a file on this computer"))
        tools.addWidget(button("Open the folder", window.open_addons))
        self.tools.setLayout(tools)

        self.list = QWidget()
        self.list.setObjectName("plain")
        self.box = QVBoxLayout(self.list)
        self.box.setContentsMargins(12, 0, 6, 24)
        self.box.setSpacing(0)
        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.scroll.setWidget(self.list)

        outer = column(strip, self.tools)
        outer.addWidget(self.scroll, 1)
        self.setLayout(outer)
        self.show_state(None, "")

    # State of gameinfo.gi

    def show_state(self, ok: bool | None, detail: str) -> None:
        on = self.window_.service.settings["mods_on"]
        has_game = self.window_.service.library is not None
        self.bolt.set_on(bool(on and ok))
        self.bolt.setEnabled(has_game)
        self.fix.setEnabled(has_game)
        if not has_game:
            title = "Deadlock was not found"
        elif ok is None:
            title = "gameinfo.gi has a problem"
        elif not on:
            title = "Mods are off"
        else:
            title = "Mods are on" if ok else "gameinfo.gi needs an update"
        self.state.setText(title)
        self.detail.setText(detail)

    # The list

    def rebuild(self) -> None:
        lib = self.window_.service.library
        mods = list(lib.mods) if lib else []
        words = self.filter.text().lower().split()
        shown = [m for m in mods if all(w in f"{m.name} {m.author} {m.category} {m.subcategory}".lower() for w in words)]
        names = {m.id: m.name for m in mods}
        top = self.scroll.verticalScrollBar().value()
        clear(self.box)
        self.rows = []

        on = sum(m.enabled and not m.missing for m in mods)
        self.count.setText(f"{plural(len(mods), 'mod')}, {on} on" if mods else "")
        self.filter.setVisible(len(mods) > 5 or bool(words))
        self.update_all.setEnabled(lib is not None)
        for mod in shown:
            note = problem = ""
            if mod.missing:
                problem = "The files are missing from the addons folder."
            elif hits := self.window_.overlaps.get(mod.id):
                other, n = max(hits, key=lambda h: h[1])
                more = f" and {plural(len(hits) - 1, 'other mod')}" if len(hits) > 1 else ""
                note = f"Shares {plural(n, 'file')} with {names.get(other, 'another mod')}{more}. The mod higher in the list wins."
            r = ModRow(self.window_, mod, note, problem, can_drag=not words and len(mods) > 1)
            r.grip.pressed.connect(lambda r=r: self._grab(r))
            r.grip.moved.connect(self._drag)
            r.grip.released.connect(self._drop)
            self.rows.append(r)
            self.box.addWidget(r)
        if not shown:
            self.box.addWidget(self._empty(lib is not None, bool(mods)))
        self.box.addStretch(1)
        QTimer.singleShot(0, lambda: self.scroll.verticalScrollBar().setValue(top))

    def _empty(self, has_game: bool, filtered: bool) -> QWidget:
        w = QWidget()
        if not has_game:
            title, text = "Choose the Deadlock folder", (
                "The app looked in your Steam libraries and did not find the game. "
                "The folder is usually steamapps/common/Deadlock.")
            action = button("Choose the folder", self.window_.choose_game, "main")
        elif filtered:
            title, text = "No mod matches the filter", "Change the text, or clear it."
            action = button("Clear the filter", self.filter.clear)
        else:
            title, text = "No mods yet", "Browse GameBanana to find one. The app downloads it and turns it on."
            action = button("Browse mods", lambda: self.window_.show_page("browse"), "main")
        body = label(text, "muted", wrap=True)
        body.setMaximumWidth(480)
        w.setLayout(column(50, label(title, "section"), 4, body, 16, row(action, None), margins=(18, 0, 0, 0)))
        return w

    # Change the order with the mouse

    def _grab(self, r: ModRow) -> None:
        self._dragged = r
        r.set_dragged(True)
        r.raise_()

    def _drag(self, pos: QPointF) -> None:
        if not self._dragged:
            return
        y = self.list.mapFromGlobal(pos.toPoint()).y()
        now = self.rows.index(self._dragged)
        to = now
        for i, r in enumerate(self.rows):
            if r is not self._dragged and (i < now and y < r.geometry().center().y() or i > now and y > r.geometry().center().y()):
                to = i
                if i < now:
                    break
        if to != now:
            self.rows.insert(to, self.rows.pop(now))
            self.box.removeWidget(self._dragged)
            self.box.insertWidget(to, self._dragged)
        view = self.scroll.viewport().mapFromGlobal(pos.toPoint()).y()
        bar = self.scroll.verticalScrollBar()
        if view < 30:
            bar.setValue(bar.value() - 14)
        elif view > self.scroll.viewport().height() - 30:
            bar.setValue(bar.value() + 14)

    def _drop(self) -> None:
        if self._dragged:
            self._dragged.set_dragged(False)
            self._dragged = None
            order = [r.mod.id for r in self.rows]
            if order != [m.id for m in self.window_.service.library.mods]:
                self.reordered.emit(order)


class DetailsDialog(Dialog):
    """Everything that the app knows about one mod."""

    def __init__(self, window, mod: Mod):
        super().__init__(window)
        self.setWindowTitle(mod.name)
        self.setMinimumWidth(560)
        lib = window.service.library
        head = label(mod.name, "section", wrap=True)
        grid = QGridLayout()
        grid.setHorizontalSpacing(22)
        grid.setVerticalSpacing(8)
        grid.setColumnStretch(1, 1)
        facts = [
            ("Author", mod.author), ("Category", ", ".join(x for x in (mod.category, mod.subcategory) if x)),
            ("Version", mod.version), ("Page", mod.url),
            ("Download", mod.file_name), ("Note from the author", mod.file_description),
            ("Released", date_text(mod.file_added) if mod.file_added and mod.known else ""),
            ("Installed", date_text(mod.installed_at)),
            ("Updated", date_text(mod.updated_at) if mod.updated_at > mod.installed_at else ""),
            ("Size", size_text(mod.size)),
        ]
        for i, (key, value) in enumerate((k, v) for k, v in facts if v):
            grid.addWidget(label(key, "muted"), i, 0, Qt.AlignTop)
            grid.addWidget(label(value, wrap=True, select=True), i, 1)
        box = column(head, 14, grid, 18, line(), 14, label("Mod files", "section"), 6, margins=(26, 22, 26, 20))
        for pak in mod.paks:
            idx = lib.index(pak) if lib and not pak.missing else None
            where = pak.files(lib.addons)[0][0].name if lib else ""
            text = f"{pak.name}  is stored as  {where}" if pak.name != where else pak.name
            box.addWidget(label(text, wrap=True, select=True))
            about = "The file is missing." if pak.missing else (
                f"{plural(len(idx.files), 'file')}. {describe(idx.files)}".rstrip(". ") + "." if idx else "The file cannot be read.")
            box.addWidget(label(about, "muted", wrap=True))
            box.addSpacing(8)
        box.addSpacing(10)
        box.addLayout(row(None, button("Close", self.accept)))
        self.setLayout(box)
