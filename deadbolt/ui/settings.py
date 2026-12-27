"""The settings page."""

from __future__ import annotations

from PySide6.QtCore import Qt
from PySide6.QtGui import QFontDatabase, QGuiApplication
from PySide6.QtWidgets import QCheckBox, QScrollArea, QWidget

from .. import APP_NAME, VERSION, desktop, gameinfo
from ..config import backup_dir
from .widgets import button, column, label, line, row


class SettingsPage(QWidget):
    def __init__(self, window):
        super().__init__()
        self.window_ = window
        self.setObjectName("page")
        mono = QFontDatabase.systemFont(QFontDatabase.FixedFont)
        mono.setPixelSize(14)

        self.folder = label("", wrap=True, select=True)
        self.lines = label("", "code", select=True)
        self.lines.setFont(mono)
        self.option = label(desktop.launch_option(), "code", wrap=True, select=True)
        self.option.setFont(mono)

        self.background = self._check("Repair gameinfo.gi in the background", self._background)
        self.one_click = self._check("Open the 1-Click buttons on gamebanana.com with this app", self._one_click)
        self.menu = self._check("Show the app in the application menu", self._menu)
        self.mature = self._check("Show pictures of mature content", self._mature)

        def note(text: str) -> QWidget:
            return label(text, "muted", wrap=True)

        inner = QWidget()
        inner.setObjectName("plain")
        inner.setMaximumWidth(800)
        inner.setLayout(column(
            label("Deadlock folder", "section"), 4, self.folder, 12,
            row(button("Choose the folder", window.choose_game), button("Find it again", window.find_game), None, spacing=10), 24,
            line(), 18,
            label("gameinfo.gi", "section"), 4,
            note("These lines are in the SearchPaths block of your file now. The app writes them again when it starts, "
                 "when it launches the game, when it installs a mod, and each time you click Update mods or Update gameinfo.gi."), 10,
            self.lines, 12,
            row(button("Update gameinfo.gi", window.update_gameinfo), button("Open the backups", self._backups), None, spacing=10), 24,
            line(), 18,
            label("When you start Deadlock from Steam", "section"), 4,
            note("A game update can replace gameinfo.gi while this app is closed. Choose one of these two ways to repair it."), 14,
            self.background,
            note("A small systemd service watches the file. It writes the lines again each time the file changes."), 14,
            note("Or paste this text in Steam, under Deadlock, Properties, Launch options. It repairs the file before each start. "
                 "If you have other launch options, put them after the semicolon, around %command%."), 8,
            self.option, 10,
            row(button("Copy the text", self._copy), None), 24,
            line(), 18,
            label("GameBanana", "section"), 8,
            self.one_click,
            note("The button on the website says Deadlock Mod Manager, because GameBanana uses the link type of that app. "
                 "While this setting is on, the link opens here instead."), 12,
            self.mature, 24,
            line(), 18,
            label("Application", "section"), 8,
            self.menu, 12,
            note(f"{APP_NAME} {VERSION}. It is not made by Valve or GameBanana. It includes 7-Zip and the Sofia Sans fonts."),
            None, margins=(24, 20, 24, 40)))

        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        holder = QWidget()
        holder.setObjectName("plain")
        holder.setLayout(row(inner, None))
        holder.layout().setStretch(0, 100)
        scroll.setWidget(holder)
        self.setLayout(column(scroll))

    def _check(self, text: str, changed) -> QCheckBox:
        c = QCheckBox(text)
        c.setCursor(Qt.PointingHandCursor)
        c.clicked.connect(changed)
        return c

    def refresh(self) -> None:
        s = self.window_.service
        self.folder.setText(str(s.game_dir) if s.library else "The app did not find Deadlock.")
        self.mature.setChecked(s.settings["show_mature"])
        self.background.setChecked(s.settings["background_fix"])
        self.background.setEnabled(s.library is not None)
        self.one_click.setChecked(s.settings["one_click"])
        self.menu.setChecked(desktop.menu_entry_exists())
        self.show_lines()

    def show_lines(self) -> None:
        try:
            text = self.window_.service.gameinfo_path.read_text("utf-8", "replace")
            entries = gameinfo.read_entries(text)
            self.lines.setText("\n".join(f"{e.key:<20}{e.value}" for e in entries))
        except (OSError, gameinfo.GameInfoError) as e:
            self.lines.setText(str(e))

    def _backups(self) -> None:
        backup_dir().mkdir(parents=True, exist_ok=True)
        self.window_.open_external(str(backup_dir()))

    def _copy(self) -> None:
        QGuiApplication.clipboard().setText(self.option.text())
        self.window_.say("Copied. Paste it in the Launch options of Deadlock in Steam.")

    def _mature(self, on: bool) -> None:
        self.window_.service.settings["show_mature"] = on
        self.window_.redraw()

    def _guard(self, key: str, on: bool, work, ok: str) -> None:
        """Do desktop work. If it fails, put the switch back."""
        try:
            work()
        except (desktop.DesktopError, OSError) as e:
            self.window_.say(str(e), problem=True)
            on = not on
        else:
            self.window_.say(ok)
        if key:
            self.window_.service.settings[key] = on
        self.refresh()

    def _background(self, on: bool) -> None:
        path = self.window_.service.gameinfo_path if self.window_.service.library else None
        self._guard("background_fix", on, lambda: desktop.set_background_fix(on, path),
                    "Background repair is on." if on else "Background repair is off.")

    def _one_click(self, on: bool) -> None:
        self._guard("one_click", on, lambda: desktop.set_one_click(on),
                    "1-Click buttons on gamebanana.com now open this app." if on else "1-Click buttons no longer open this app.")

    def _menu(self, on: bool) -> None:
        one_click = self.window_.service.settings["one_click"]
        if on:
            self._guard("", on, lambda: desktop.write_menu_entry(one_click), "The app is in the application menu.")
        else:
            # The 1-Click links need the menu entry, so both go off together.
            self.window_.service.settings["one_click"] = False
            self._guard("", on, desktop.remove_menu_entry, "The app is not in the application menu any more.")
