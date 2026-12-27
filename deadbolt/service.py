"""What the app does, without any interface code."""

from __future__ import annotations

import shutil
import tempfile
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath

from . import gameinfo, steam
from .archive import VpkSet, default_choice, extract_vpks
from .config import Settings, backup_dir, cache_dir
from .gamebanana import GameBanana, GameBananaError, ModCard, ModFile, find_update, same_variant
from .library import Library, Mod


@dataclass
class Package:
    """A download that is unpacked and ready to install."""

    card: ModCard
    file: ModFile
    sets: list[VpkSet]
    folder: Path
    thumb: bytes | None = None

    def discard(self) -> None:
        shutil.rmtree(self.folder, ignore_errors=True)


@dataclass
class Update:
    mod: Mod
    options: list[ModFile]
    pick: ModFile | None  # None if the user must choose


@dataclass
class UpdateReport:
    updates: list[Update] = field(default_factory=list)
    failed: list[tuple[str, str]] = field(default_factory=list)
    checked: int = 0


class Service:
    def __init__(self, settings: Settings | None = None):
        self.settings = settings or Settings()
        self.gb = GameBanana()
        self.library: Library | None = None
        saved = self.settings["game_dir"]
        game = Path(saved) if steam.is_game_dir(saved) else steam.find_game()
        if game:
            self.set_game(game)

    @property
    def game_dir(self) -> Path | None:
        return self.library.game_dir if self.library else None

    def set_game(self, path: Path) -> None:
        self.library = Library(path)
        self.settings["game_dir"] = str(path)

    # gameinfo.gi

    @property
    def gameinfo_path(self) -> Path:
        if not self.library:
            raise gameinfo.GameInfoError("The Deadlock folder was not found. Choose it in Settings.")
        return self.library.game_dir / "gameinfo.gi"

    def gameinfo_ok(self) -> bool:
        return gameinfo.check_file(self.gameinfo_path, self.settings["mods_on"])

    def update_gameinfo(self) -> gameinfo.Result:
        """Put the right lines in the right place. Does nothing if they are there."""
        return gameinfo.update_file(self.gameinfo_path, backup_dir(), self.settings["mods_on"])

    def set_mods_on(self, on: bool) -> gameinfo.Result:
        result = gameinfo.update_file(self.gameinfo_path, backup_dir(), on)
        self.settings["mods_on"] = on
        return result

    # Install

    def clear_work(self) -> None:
        """Remove what an interrupted install left behind. Call it only at the start."""
        shutil.rmtree(cache_dir() / "work", ignore_errors=True)
        if self.library:
            self.library.clear_partial_copies()

    @staticmethod
    def _workdir() -> Path:
        root = cache_dir() / "work"
        root.mkdir(parents=True, exist_ok=True)
        return Path(tempfile.mkdtemp(dir=root))

    def fetch(self, card: ModCard, file: ModFile, progress=lambda d, t: None, cancelled=lambda: False) -> Package:
        folder = self._workdir()
        try:
            archive = folder / "download"
            self.gb.download(file, archive, progress, cancelled)
            sets = extract_vpks(archive, file.name, folder)
            archive.unlink(missing_ok=True)
            thumb = None
            if card.thumb:
                try:
                    thumb = self.gb.image(card.thumb)
                except GameBananaError:
                    pass
            return Package(card, file, sets, folder, thumb)
        except BaseException:
            shutil.rmtree(folder, ignore_errors=True)
            raise

    def open_local(self, path: Path) -> Package:
        folder = self._workdir()
        try:
            sets = extract_vpks(path, path.name, folder)
            st = path.stat()
            name = path.stem.removesuffix("_dir")
            card = ModCard("", 0, name, "", "", "", "", "", 0, 0, 0, 0, False, "")
            file = ModFile(0, path.name, st.st_size, int(st.st_mtime), 0, "", "", "", "", True, False)
            return Package(card, file, sets, folder)
        except BaseException:
            shutil.rmtree(folder, ignore_errors=True)
            raise

    def install(self, package: Package, chosen: list[int], replace: Mod | None = None) -> Mod:
        """Install the chosen VPK files, then make sure that gameinfo.gi loads them."""
        try:
            mod = self.library.add(package.card, package.file, [package.sets[i] for i in chosen],
                                   package.thumb, replace)
        finally:
            package.discard()
        self.update_gameinfo()
        return mod

    # Update

    def find_updates(self, progress=lambda done, total: None) -> UpdateReport:
        mods = [m for m in self.library.mods if m.known and m.file_id]
        report = UpdateReport(checked=len(mods))

        def check(mod: Mod):
            try:
                files = self.gb.files(mod.model, mod.mod_id)
            except GameBananaError as e:
                return mod, e
            options, replaced = find_update(files, mod.file_id, mod.file_added, mod.version)
            if not options:
                return mod, None
            return mod, Update(mod, options, same_variant(options, replaced, mod.file_name, mod.file_description))

        with ThreadPoolExecutor(4) as pool:
            for i, (mod, found) in enumerate(pool.map(check, mods), 1):
                progress(i, len(mods))
                if isinstance(found, GameBananaError):
                    report.failed.append((mod.name, str(found)))
                elif found:
                    report.updates.append(found)
        return report

    @staticmethod
    def choice_for(package: Package, previous: Mod | None = None) -> list[int] | None:
        """Which VPK files to install. None means that the user must choose."""
        sets = package.sets
        if len(sets) == 1:
            return [0]
        if previous:
            # The full path first: options often have the same file name in different folders.
            for key in (str.lower, lambda name: PurePosixPath(name).name.lower()):
                names = sorted(key(p.name) for p in previous.paks)
                hits = [i for i, s in enumerate(sets) if key(s.name) in names]
                if sorted(key(sets[i].name) for i in hits) == names:
                    return hits
        return None

    @staticmethod
    def suggested(package: Package) -> list[int]:
        return default_choice(package.sets)
