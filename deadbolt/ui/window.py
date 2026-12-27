"""The main window. It connects the pages to the service."""

from __future__ import annotations

import time
from dataclasses import dataclass
from pathlib import Path

from PySide6.QtCore import QByteArray, QFileSystemWatcher, Qt, QTimer
from PySide6.QtGui import QIcon, QKeySequence, QShortcut
from PySide6.QtWidgets import QButtonGroup, QFileDialog, QFrame, QMainWindow, QProgressBar, QPushButton, QStackedWidget, QWidget

from .. import APP_NAME, desktop, steam
from ..gamebanana import Cancelled, ModCard, ModFile
from ..gameinfo import GameInfoError
from ..library import LibraryError, Mod
from ..service import Package, Service, Update
from .browse import BrowsePage
from .dialogs import Ask, ChooseFile, ChooseVpks, LinkDialog
from .installed import InstalledPage
from .settings import SettingsPage
from .tasks import Images, Runner, trim_image_cache
from .widgets import Elided, button, column, plural, row, size_text


@dataclass(eq=False)
class Job:
    card: ModCard
    file: ModFile
    replace: Mod | None = None
    done: int = 0
    total: int = 0
    stage: str = "waiting"  # waiting, downloading, installing
    cancelled: bool = False
    ask: bool = False  # show the options again, also when the last choice is known


class Window(QMainWindow):
    def __init__(self, service: Service):
        super().__init__()
        self.service = service
        self.setWindowTitle(APP_NAME)
        self.setWindowIcon(QIcon(str(Path(__file__).parent.parent / "assets/icon.png")))
        self.setMinimumSize(920, 600)
        self.resize(1180, 780)
        self.runner = Runner(self)
        self.downloads = Runner(self, threads=2)
        self.files_runner = Runner(self, threads=1)
        self.images = Images(service.gb, self)
        self.jobs: list[Job] = []
        self.updates: dict[str, Update] = {}
        self.overlaps: dict[str, list[tuple[str, int]]] = {}
        self._overlap_ask = 0
        self._check_text = ""
        self._batch: dict | None = None

        # Header
        self.nav = QButtonGroup(self)
        header = QFrame()
        header.setObjectName("header")
        bar = row(margins=(11, 0, 18, 0))
        self.pages = QStackedWidget()
        self.installed = InstalledPage(self)
        self.browse = BrowsePage(self)
        self.settings = SettingsPage(self)
        self._names = {}
        for i, (key, text, page) in enumerate((("installed", "Installed", self.installed), ("browse", "Browse", self.browse),
                                               ("settings", "Settings", self.settings))):
            b = QPushButton(text)
            b.setObjectName("nav")
            b.setCheckable(True)
            b.setCursor(Qt.PointingHandCursor)
            b.setFixedHeight(58)
            b.setFocusPolicy(Qt.TabFocus)
            b.clicked.connect(lambda _c, key=key: self._nav(key))
            self.nav.addButton(b, i)
            self._names[key] = i
            bar.addWidget(b)
            self.pages.addWidget(page)
            QShortcut(QKeySequence(f"Ctrl+{i + 1}"), self, lambda key=key: self.show_page(key))
        bar.addStretch(1)
        self.play_button = button("Play Deadlock", self.play, tip="Update gameinfo.gi, then start the game in Steam")
        bar.addWidget(self.play_button)
        header.setLayout(bar)

        # Dock: downloads and messages
        self.dock = QFrame()
        self.dock.setObjectName("dock")
        self.dock_text = Elided()
        self.dock_bar = QProgressBar()
        self.dock_bar.setTextVisible(False)
        self.dock_bar.setFixedWidth(280)
        self.dock_button = button("Cancel", self._dock_clicked)
        d = row(margins=(24, 10, 18, 10), spacing=16)
        d.addWidget(self.dock_text, 1)
        d.addWidget(self.dock_bar)
        d.addWidget(self.dock_button)
        self.dock.setLayout(d)
        self.dock.setFixedHeight(58)
        self.dock.hide()
        self._message = ("", False)
        self._message_timer = QTimer(self, singleShot=True)
        self._message_timer.timeout.connect(self._clear_message)

        body = QWidget()
        body.setObjectName("page")
        outer = column(header)
        outer.addWidget(self.pages, 1)
        outer.addWidget(self.dock)
        body.setLayout(outer)
        self.setCentralWidget(body)
        QShortcut(QKeySequence("Ctrl+F"), self, self._focus_search)
        QShortcut(QKeySequence("Escape"), self, lambda: self.browse.setCurrentIndex(0))

        self.installed.reordered.connect(self._reorder)
        self.watcher = QFileSystemWatcher(self)
        self._changed = QTimer(self, singleShot=True, interval=900)
        self.watcher.fileChanged.connect(lambda _p: self._changed.start())
        self.watcher.directoryChanged.connect(lambda _p: self._changed.start())
        self._changed.timeout.connect(self._disk_changed)

        if service.settings["window"]:
            self.restoreGeometry(QByteArray.fromBase64(service.settings["window"].encode()))
        self.show_page("installed")
        self.pages.setFocusPolicy(Qt.ClickFocus)
        self.pages.setFocus()
        QTimer.singleShot(0, self._begin)

    def _begin(self) -> None:
        self.service.clear_work()
        self._load_game(quiet=True)
        s = self.service
        gi = s.gameinfo_path if s.library else None
        self.runner.run(lambda: desktop.refresh_paths(s.settings["one_click"], gi, s.settings["background_fix"]))
        self.runner.run(trim_image_cache)

    def closeEvent(self, e) -> None:
        for job in self.jobs:
            job.cancelled = True
        self.service.settings["window"] = bytes(self.saveGeometry().toBase64()).decode()
        for r in (self.runner, self.downloads, self.files_runner, self.images.runner):
            r.pool.clear()
        self.files_runner.pool.waitForDone(15000)
        super().closeEvent(e)

    # Pages

    def _nav(self, key: str) -> None:
        if key == "browse" and self.pages.currentWidget() is self.browse:
            self.browse.setCurrentIndex(0)  # a second click goes back to the list
        self.show_page(key)

    def show_page(self, key: str) -> None:
        i = self._names[key]
        self.nav.button(i).setChecked(True)
        self.pages.setCurrentIndex(i)
        if key == "browse":
            self.browse.start()
        elif key == "settings":
            self.settings.refresh()

    def _focus_search(self) -> None:
        if self.pages.currentWidget() is self.installed and self.installed.filter.isVisible():
            self.installed.filter.setFocus()
        else:
            self.show_page("browse")
            self.browse.setCurrentIndex(0)
            self.browse.search.setFocus()

    def open_mod(self, model: str, mod_id: int, card: ModCard | None = None) -> None:
        self.show_page("browse")
        self.browse.detail.load(model, mod_id, card)
        self.browse.setCurrentIndex(1)

    def open_external(self, target: str) -> None:
        if not desktop.open_external(target):
            self.say("The link could not be opened.", problem=True)

    def redraw(self) -> None:
        for w in (self.browse.grid.viewport(), self.browse.detail.gallery):
            w.update()
        self.rebuild()

    def rebuild(self) -> None:
        self.installed.rebuild()
        self.browse.grid.viewport().update()
        self.browse.detail.show_files()

    # Messages and progress

    def say(self, text: str, problem: bool = False) -> None:
        self._message = (text, problem)
        self._message_timer.start(20000 if problem else 7000)
        self._draw_dock()

    def _clear_message(self) -> None:
        self._message = ("", False)
        self._message_timer.stop()
        self._draw_dock()

    def _draw_dock(self) -> None:
        text, problem = self._message
        job = next((j for j in self.jobs if j.stage != "waiting"), self.jobs[0] if self.jobs else None)
        show_job = job is not None and not problem
        if show_job:
            rest = len(self.jobs) - 1
            tail = f". {plural(rest, 'more download')}" if rest else ""
            if job.stage == "installing":
                text = f"Installing {job.card.name}{tail}"
                self.dock_bar.setRange(0, 0)
            elif job.stage == "waiting" or not job.total:
                text = f"Starting the download of {job.card.name}{tail}"
                self.dock_bar.setRange(0, 0)
            else:
                text = f"Downloading {job.card.name}, {size_text(job.done)} of {size_text(job.total)}{tail}"
                self.dock_bar.setRange(0, 1000)
                self.dock_bar.setValue(int(1000 * min(job.done, job.total) / job.total))
        elif not text:
            text = self._check_text
            self.dock_bar.setRange(0, 0)
        self.dock_bar.setVisible(show_job or (bool(self._check_text) and text == self._check_text))
        self.dock_button.setText("Cancel" if show_job else "Close")
        self.dock_button.setVisible(show_job and job.stage != "installing" or bool(self._message[0]) and not show_job)
        self.dock_text.setText(text)
        self.dock_text.setObjectName("problem" if problem else "")
        self.dock_text.style().polish(self.dock_text)
        self.dock.setVisible(bool(text))

    def _dock_clicked(self) -> None:
        job = next((j for j in self.jobs if j.stage != "waiting"), self.jobs[0] if self.jobs else None)
        if job is not None and not self._message[1]:
            job.cancelled = True
            if job.stage == "waiting":
                self._end(job)
        else:
            self._clear_message()

    # The game folder

    def _load_game(self, quiet: bool = False) -> None:
        lib = self.service.library
        if watched := self.watcher.files() + self.watcher.directories():
            self.watcher.removePaths(watched)
        self.play_button.setEnabled(lib is not None)
        if lib:
            try:
                lib.scan()
            except OSError as e:
                self.say(f"The addons folder could not be read: {e.strerror}.", problem=True)
            self._watch()
            self.update_gameinfo(quiet=quiet, insert=False)
        else:
            self.installed.show_state(None, "Choose the folder, so that the app can install mods.")
        self.changed()
        self.settings.refresh()

    def _watch(self) -> None:
        lib = self.service.library
        if lib:
            want = [str(p) for p in (lib.game_dir / "gameinfo.gi", lib.game_dir, lib.addons) if p.exists()]
            have = set(self.watcher.files() + self.watcher.directories())
            if new := [p for p in want if p not in have]:
                self.watcher.addPaths(new)

    def _disk_changed(self) -> None:
        lib = self.service.library
        if not lib:
            return
        self._watch()
        try:
            if not self.service.gameinfo_ok():
                self.service.update_gameinfo()
                self.say("Another program changed gameinfo.gi. The app put the mod lines back.")
            self._state()
        except GameInfoError:
            self._state()  # an update can be in progress; the next change starts this again
        if not any(j.stage == "installing" for j in self.jobs) and not self.installed._dragged:
            try:
                if lib.scan():
                    self.changed()
            except OSError:
                pass

    def choose_game(self) -> None:
        start = str(self.service.game_dir or Path.home())
        picked = QFileDialog.getExistingDirectory(self, "Choose the Deadlock folder", start)
        if not picked:
            return
        game = steam.normalize(picked)
        if not game:
            self.say("This folder has no game/citadel/gameinfo.gi. Choose the folder named Deadlock.", problem=True)
            return
        self.service.set_game(game)
        self._load_game()
        self.say(f"The app now uses {game}.")

    def find_game(self) -> None:
        if game := steam.find_game():
            self.service.set_game(game)
            self._load_game()
            self.say(f"Found Deadlock in {game}.")
        else:
            self.say("The app did not find Deadlock in your Steam libraries. Choose the folder yourself.", problem=True)

    def open_addons(self) -> None:
        if lib := self.service.library:
            lib.addons.mkdir(parents=True, exist_ok=True)
            self.open_external(str(lib.addons))

    # gameinfo.gi

    def _state(self) -> None:
        try:
            ok = self.service.gameinfo_ok()
            on = self.service.settings["mods_on"]
            text = ("gameinfo.gi loads the addons folder." if on else "gameinfo.gi does not load the addons folder. Your mods stay installed.") \
                if ok else "The mod lines are not in the right place."
            self.installed.show_state(ok, f"{text} Checked at {time.strftime('%H:%M')}.")
        except GameInfoError as e:
            self.installed.show_state(None, str(e))

    def update_gameinfo(self, quiet: bool = False, insert: bool = True) -> bool:
        """Write the lines into gameinfo.gi and show the result.

        With insert, the lines always go in, also when the user turned mods off.
        """
        try:
            result = self.service.set_mods_on(True) if insert else self.service.update_gameinfo()
        except GameInfoError as e:
            self._state()
            self.say(str(e), problem=True)
            return False
        self._state()
        self.settings.show_lines()
        self._watch()
        if result.changed:
            self.say("gameinfo.gi is updated. The mod lines are in the right place.")
        elif not quiet:
            self.say("gameinfo.gi already has the right lines in the right place.")
        return True

    def set_mods_on(self, on: bool) -> None:
        try:
            self.service.set_mods_on(on)
        except GameInfoError as e:
            self.say(str(e), problem=True)
        else:
            self.say(("Mods are on." if on else "Mods are off.") + self._restart_note())
        self._state()
        self.settings.show_lines()

    def play(self) -> None:
        if self.update_gameinfo(quiet=True, insert=False):
            if desktop.play():
                self.say("Steam is starting Deadlock.")
            else:
                self.say("Steam could not be started from here. Start Deadlock in Steam.", problem=True)

    @staticmethod
    def _restart_note() -> str:
        return " Restart Deadlock to see the change." if desktop.game_running() else ""

    # The list of mods

    def changed(self) -> None:
        """The list is different: draw it, then look for shared files."""
        self.rebuild()
        lib = self.service.library
        if not lib:
            return
        self._overlap_ask += 1
        ask = self._overlap_ask

        def show(result) -> None:
            if ask == self._overlap_ask and result != self.overlaps:
                self.overlaps = result
                self.installed.rebuild()

        self.runner.run(lib.overlaps, show, lambda _e: None)

    def is_installed(self, card: ModCard) -> bool:
        return bool(self.service.library and self.service.library.by_source(*card.key))

    def _try(self, work, ok: str = "") -> bool:
        try:
            work()
        except (LibraryError, OSError) as e:
            self.say(str(e), problem=True)
            self.changed()
            return False
        if ok:
            self.say(ok + self._restart_note())
        self.changed()
        return True

    def toggle_mod(self, mod: Mod, on: bool) -> None:
        # Let the bolt finish its slide before the list is drawn again.
        def work() -> None:
            off: list[Mod] = []

            def switch() -> None:
                off.extend(self.service.library.set_enabled(mod.id, on))

            if self._try(switch):
                text = f"{mod.name} is {'on' if on else 'off'}."
                if off:
                    names = ", ".join(m.option or m.name for m in off)
                    text = f"{mod.option or mod.name} is on. The app turned off {names}."
                self.say(text + self._restart_note())

        QTimer.singleShot(180, work)

    def _reorder(self, order: list[str]) -> None:
        self._try(lambda: self.service.library.reorder(order), "The new order is saved.")

    def move_mod(self, mod: Mod, to: int) -> None:
        order = [m.id for m in self.service.library.mods if m.id != mod.id]
        order.insert(to, mod.id)
        self._reorder(order)

    def remove_mod(self, mod: Mod) -> None:
        if Ask.ask(self, f"Remove {mod.name}?", "The app deletes the mod files from the addons folder. You can download the mod again only if its page is still online."
                   if mod.known else "The app deletes the mod files from the addons folder. This mod has no GameBanana page, "
                   "so you cannot download it again from here.", [("", "Cancel", False), ("remove", "Remove", True)]) == "remove":
            self.updates.pop(mod.id, None)
            self._try(lambda: self.service.library.remove(mod.id), f"{mod.name} is removed.")

    def identify(self, mod: Mod) -> None:
        d = LinkDialog(self, mod.name)
        if not d.exec() or not d.link:
            return
        model, mod_id, _ = d.link

        def fetch():
            page = self.service.gb.page(model, mod_id)
            try:
                thumb = self.service.gb.image(page.card.thumb) if page.card.thumb else None
            except Exception:
                thumb = None
            return page.card, thumb

        def save(result) -> None:
            card, thumb = result
            self._try(lambda: self.service.library.identify(mod.id, card, thumb), f"{mod.name} is now linked to {card.name}.")

        self.runner.run(fetch, save, lambda e: self.say(str(e), problem=True))

    # Install

    def is_downloading(self, file_id: int) -> bool:
        return any(j.file.id == file_id for j in self.jobs if file_id)

    def install(self, card: ModCard, file: ModFile) -> None:
        lib = self.service.library
        if not lib:
            self.say("Choose the Deadlock folder first.", problem=True)
            return
        if self.is_downloading(file.id):
            return
        replace = None
        if have := lib.by_source(*card.key):
            replace = next((m for m in have if m.file_id == file.id), None)
            if replace is None:
                old = next((m for m in have if m.enabled), have[0])
                names = [m.option or m.version or m.name for m in have]
                answer = Ask.ask(self, f"You already have {card.name}",
                                 f"Installed: {', '.join(names)}.\n"
                                 f"New: {file.description or file.name}.\n\n"
                                 f"Replace removes {names[have.index(old)]}. If you keep them, you can switch between them "
                                 "in the list. If they change the same files, only one of them can be on.",
                                 [("", "Cancel", False), ("both", "Keep both" if len(have) == 1 else "Keep all", False), ("replace", "Replace", True)])
                if not answer:
                    return
                replace = old if answer == "replace" else None
        self._start(Job(card, file, replace, ask=True))

    def _start(self, job: Job) -> None:
        self.jobs.append(job)
        self._message = ("", False)
        last = 0.0

        def fetch(progress):
            nonlocal last
            if job.cancelled:
                raise Cancelled()
            job.stage = "downloading"

            def tell(done: int, total: int) -> None:
                nonlocal last
                job.done, job.total = done, total
                if time.monotonic() - last > 0.1 or done >= total:
                    last = time.monotonic()
                    progress(done, total)

            return self.service.fetch(job.card, job.file, tell, lambda: job.cancelled)

        self.downloads.run(fetch, lambda package: self._fetched(job, package), lambda e: self._job_failed(job, e),
                           lambda _d, _t: self._draw_dock())
        self._draw_dock()
        self.browse.detail.show_files()

    def _fetched(self, job: Job, package: Package) -> None:
        if job.cancelled:
            package.discard()
            self._end(job)
            return
        last = self.service.choice_for(package, job.replace)
        chosen = last if len(package.sets) == 1 or not job.ask else None
        if chosen is None:
            d = ChooseVpks(self, package, last or self.service.suggested(package))
            if not d.exec():
                package.discard()
                self._end(job)
                return
            chosen = d.chosen()
        job.stage = "installing"
        self._draw_dock()
        self.files_runner.run(lambda: self.service.install(package, chosen, job.replace),
                              lambda mod: self._installed(job, mod), lambda e: self._job_failed(job, e))

    def _installed(self, job: Job, mod: Mod) -> None:
        self.updates.pop(mod.id, None)
        alone = self._batch is None or job not in self._batch["jobs"]
        if not alone:
            self._batch["ok"] += 1
        self._watch()
        self._end(job)
        if alone:
            what = "is updated" if job.replace else "is installed and on"
            self.say(f"{mod.name} {what}.{self._restart_note()}")
        self._state()

    def _job_failed(self, job: Job, error: Exception) -> None:
        self._end(job)
        if not isinstance(error, Cancelled):
            self.say(f"{job.card.name}: {error}", problem=True)
        self._state()

    def _end(self, job: Job) -> None:
        if job in self.jobs:
            self.jobs.remove(job)
        if self._batch is not None:
            self._batch["jobs"].discard(job)
            self._finish_batch()
        self._draw_dock()
        self.changed()

    def add_file(self) -> None:
        if not self.service.library:
            self.say("Choose the Deadlock folder first.", problem=True)
            return
        picked, _ = QFileDialog.getOpenFileName(self, "Choose a mod file", str(Path.home()),
                                                "Mods (*.vpk *.zip *.rar *.7z);;All files (*)")
        if picked:
            self._add_path(Path(picked))

    def _add_path(self, path: Path) -> None:
        def opened(package: Package) -> None:
            job = Job(package.card, package.file)
            self.jobs.append(job)
            self._fetched(job, package)

        self.runner.run(lambda: self.service.open_local(path), opened, lambda e: self.say(str(e), problem=True))

    def reinstall(self, mod: Mod) -> None:
        """Download the files of a mod again."""
        def found(page) -> None:
            file = next((f for f in page.files if f.id == mod.file_id), None)
            if file:
                self._start(Job(page.card, file, mod))
            else:
                self.open_mod(mod.model, mod.mod_id)
                self.say("The installed file is not on the page any more. Choose one of the current files.")

        self.runner.run(lambda: self.service.gb.page(mod.model, mod.mod_id), found, lambda e: self.say(str(e), problem=True))

    def open_link(self, link: tuple[str, int, int]) -> None:
        """A pasted link opens the page. A 1-Click link installs its file."""
        model, mod_id, file_id = link
        self.open_mod(model, mod_id)
        if not file_id:
            return

        def found(page) -> None:
            file = next((f for f in page.files if f.id == file_id), None)
            if file:
                self.install(page.card, file)
            else:
                self.say("This file is not on the page any more. Choose one of the current files.", problem=True)

        self.runner.run(lambda: self.service.gb.page(model, mod_id), found, lambda e: self.say(str(e), problem=True))

    # Update

    def update_mods(self) -> None:
        """The "Update mods" button: gameinfo.gi first, then new versions."""
        lib = self.service.library
        if not lib or self._batch is not None or self._check_text:
            return
        self._clear_message()
        fixed = self.update_gameinfo(quiet=True)
        try:
            lib.scan()
            lib.apply()
        except (LibraryError, OSError) as e:
            self.say(str(e), problem=True)
        self.changed()
        self.installed.update_all.setEnabled(False)
        self._check_text = "Looking for new versions on GameBanana"
        self._draw_dock()

        def progress(done: int, total: int) -> None:
            self._check_text = f"Looking for new versions on GameBanana, {done} of {total}"
            self._draw_dock()

        def failed(e: Exception) -> None:
            self._check_text = ""
            self.installed.update_all.setEnabled(True)
            self.say(str(e), problem=True)

        def found(report) -> None:
            self._check_text = ""
            self.updates = {u.mod.id: u for u in report.updates}
            self.installed.update_all.setEnabled(True)
            self._batch = {"jobs": set(), "ok": 0, "report": report, "fixed": fixed}
            ready = [u for u in report.updates if u.pick]
            for u in ready:
                self._batch["jobs"].add(self._update_job(u))
            for job in list(self._batch["jobs"]):
                self._start(job)
            self.installed.rebuild()
            self._finish_batch()

        self.runner.run(self.service.find_updates, found, failed, progress)

    @staticmethod
    def _update_job(u: Update, file: ModFile | None = None) -> Job:
        m = u.mod
        # The page is not loaded here, so keep the saved details and take the new version.
        card = ModCard(m.model, m.mod_id, m.name, m.author, m.author_url, m.category, m.subcategory,
                       (file or u.pick).version or m.version, 0, 0, 0, 0, m.mature, "")
        return Job(card, file or u.pick, m)

    def _finish_batch(self) -> None:
        b = self._batch
        if b is None or b["jobs"]:
            return
        self._batch = None
        ok, waiting = b["ok"], sum(1 for u in b["report"].updates if u.pick is None)
        parts = []
        if ok:
            parts.append(f"{plural(ok, 'mod')} updated.")
        if waiting:
            parts.append(f"{plural(waiting, 'mod')} {'needs' if waiting == 1 else 'need'} you to choose a file.")
        if failed := b["report"].failed:
            parts.append(f"{plural(len(failed), 'mod')} could not be checked: {failed[0][1]}")
        if not parts:
            parts.append("All mods are up to date." if b["report"].checked else "There are no GameBanana mods to update.")
        if b["fixed"]:
            parts.append("gameinfo.gi has the right lines.")
        problem = self._message[1]
        if not problem:
            self.say(" ".join(parts) + (self._restart_note() if ok else ""), problem=bool(failed) and not ok)

    def update_one(self, mod: Mod) -> None:
        u = self.updates.get(mod.id)
        if not u or any(j.replace is mod for j in self.jobs):
            return
        pick = u.pick
        if pick is None:
            d = ChooseFile(self, mod.name, mod.file_description or mod.file_name, u.options)
            if not d.exec():
                return
            pick = d.choice()
        if pick:
            self.update_gameinfo(quiet=True)
            self._start(self._update_job(u, pick))
