"""Questions that the app asks."""

from __future__ import annotations

from pathlib import PurePosixPath

from PySide6.QtCore import Qt
from PySide6.QtWidgets import QCheckBox, QLineEdit, QRadioButton, QScrollArea, QWidget

from ..gamebanana import ModFile, parse_link
from ..service import Package
from ..vpk import describe
from .widgets import Dialog, button, column, date_text, label, row, size_text


class Ask(Dialog):
    """A question with named answers. result_ is the key of the answer, or ""."""

    def __init__(self, parent, title: str, text: str, answers: list[tuple[str, str, bool]]):
        super().__init__(parent)
        self.setWindowTitle(title)
        self.result_ = ""
        self.setMinimumWidth(460)
        buttons = row(None, spacing=10)
        for key, name, main in answers:
            b = button(name, lambda key=key: self._answer(key), "main" if main else "")
            buttons.addWidget(b)
            if main:
                b.setDefault(True)
                b.setFocus()
        self.setLayout(column(label(title, "section", wrap=True), 6, label(text, "muted", wrap=True), 22, buttons,
                              margins=(26, 22, 26, 20)))

    def _answer(self, key: str) -> None:
        self.result_ = key
        self.accept()

    @classmethod
    def ask(cls, *args) -> str:
        d = cls(*args)
        d.exec()
        return d.result_


class ChooseVpks(Dialog):
    """Shown when a download holds more than one mod file."""

    def __init__(self, parent, package: Package, suggested: list[int]):
        super().__init__(parent)
        self.setWindowTitle(package.card.name)
        self.setMinimumWidth(600)
        self.package = package
        self.checks: list[QCheckBox] = []
        body = column(margins=(0, 0, 10, 0))
        for i, s in enumerate(package.sets):
            c = QCheckBox(s.name)
            c.setChecked(i in suggested)
            c.toggled.connect(lambda _on: self._changed())
            self.checks.append(c)
            about = describe(s.files)
            body.addWidget(c)
            body.addLayout(row(31, label(f"{size_text(s.size)}{', ' + about if about else ''}", "muted", wrap=True)))
            body.addSpacing(9)
        body.addStretch(1)
        inner = QWidget()
        inner.setObjectName("plain")
        inner.setLayout(body)
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        scroll.setWidget(inner)
        scroll.setMinimumHeight(min(400, 62 * len(package.sets) + 12))
        self.warning = label("", "muted", wrap=True)
        self.warning.setMinimumHeight(42)
        self.ok = button("Install", self.accept, "main")
        self.ok.setDefault(True)
        self.setLayout(column(
            label("Choose what to install", "section"), 4,
            label("This download has more than one mod file. Some of them can be versions of the same mod.", "muted", wrap=True), 14,
            scroll, 6, self.warning, 8, row(None, button("Cancel", self.reject), self.ok, spacing=10),
            margins=(26, 22, 26, 20)))
        self._changed()

    def chosen(self) -> list[int]:
        return [i for i, c in enumerate(self.checks) if c.isChecked()]

    def _changed(self) -> None:
        chosen, clash = self.chosen(), ""
        for n, i in enumerate(chosen):
            for j in chosen[:n]:
                if self.package.sets[i].files & self.package.sets[j].files:
                    a, b = (PurePosixPath(self.package.sets[k].name) for k in (j, i))
                    clash = f"{a} and {b} change the same files, so only the first one will show. Choose one of them."
                    break
        self.warning.setText(clash)
        self.warning.setObjectName("problem" if clash else "muted")
        self.warning.style().polish(self.warning)
        self.ok.setEnabled(bool(chosen))


class ChooseFile(Dialog):
    """Shown when an update has several files and the right one is not clear."""

    def __init__(self, parent, name: str, had: str, files: list[ModFile]):
        super().__init__(parent)
        self.setWindowTitle(name)
        self.setMinimumWidth(560)
        self.files, self.radios = files, []
        box = column(label("Choose the new file", "section"), 4,
                     label(f"You have: {had}", "muted", wrap=True), 14, margins=(26, 22, 26, 20))
        for f in files:
            r = QRadioButton(f.description or f.name)
            r.toggled.connect(lambda _on: self.ok.setEnabled(True))
            self.radios.append(r)
            box.addWidget(r)
            facts = [f.name if f.description else "", f"version {f.version}" if f.version else "", size_text(f.size), date_text(f.added)]
            box.addLayout(row(31, label(", ".join(x for x in facts if x), "muted", wrap=True)))
            box.addSpacing(8)
        self.ok = button("Install", self.accept, "main")
        self.ok.setEnabled(False)
        box.addSpacing(12)
        box.addLayout(row(None, button("Cancel", self.reject), self.ok, spacing=10))
        self.setLayout(box)

    def choice(self) -> ModFile | None:
        return next((f for f, r in zip(self.files, self.radios) if r.isChecked()), None)


class LinkDialog(Dialog):
    def __init__(self, parent, name: str):
        super().__init__(parent)
        self.setWindowTitle("Link a GameBanana page")
        self.setMinimumWidth(520)
        self.link: tuple[str, int, int] | None = None
        self.field = QLineEdit()
        self.field.setPlaceholderText("https://gamebanana.com/mods/")
        self.field.textChanged.connect(self._changed)
        self.ok = button("Link the page", self.accept, "main")
        self.ok.setDefault(True)
        self.ok.setEnabled(False)
        self.setLayout(column(
            label("Link a GameBanana page", "section"), 4,
            label(f"Paste the link of the page for {name}. The app then saves its name, author and picture.", "muted", wrap=True), 14,
            self.field, 18, row(None, button("Cancel", self.reject), self.ok, spacing=10), margins=(26, 22, 26, 20)))

    def _changed(self, text: str) -> None:
        self.link = parse_link(text)
        self.ok.setEnabled(self.link is not None)
