"""The list of installed mods, and the files behind it.

Enabled mods live in citadel/addons as pak01_dir.vpk, pak02_dir.vpk and so on.
A lower number wins when two mods change the same thing. Disabled mods live in
citadel/addons/disabled, where the game does not look. The metadata lives in
library.json in the user's data folder.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import threading
import time
import uuid
from dataclasses import asdict, dataclass, field
from pathlib import Path

from .archive import VpkSet, group_vpks
from .config import cache_dir, data_dir, write_json
from .gamebanana import ModCard, ModFile
from .vpk import VpkError, VpkIndex, read_index

MAX_PAKS = 99
_PAK = re.compile(r"pak(\d\d)", re.I)


class LibraryError(Exception):
    pass


@dataclass
class Pak:
    name: str  # name in the download, for the user to read
    stem: str  # current file name without "_dir.vpk"; "disabled/..." when off
    parts: list[str] = field(default_factory=list)  # "_000", "_001"
    single: bool = False  # the file on disk is "stem.vpk", not "stem_dir.vpk"
    size: int = 0
    mtime: int = 0  # of the main file, in nanoseconds
    sha256: str = ""
    missing: bool = False

    def files(self, addons: Path) -> list[tuple[Path, str]]:
        """(path, suffix) for the main file and each part."""
        main = "" if self.single else "_dir"
        return [(addons / f"{self.stem}{s}.vpk", s) for s in [main, *self.parts]]

    @property
    def slot(self) -> int:
        m = _PAK.fullmatch(self.stem)
        return int(m.group(1)) if m and not self.single else 0


@dataclass
class Mod:
    id: str
    name: str
    enabled: bool = True
    paks: list[Pak] = field(default_factory=list)
    # From GameBanana. Empty for a mod that was found in the folder.
    model: str = ""
    mod_id: int = 0
    file_id: int = 0
    file_name: str = ""
    file_description: str = ""
    file_added: int = 0
    md5: str = ""
    url: str = ""
    author: str = ""
    author_url: str = ""
    category: str = ""
    subcategory: str = ""
    version: str = ""
    mature: bool = False
    thumb: str = ""  # file name in the data folder
    installed_at: int = 0
    updated_at: int = 0

    @property
    def known(self) -> bool:
        return bool(self.mod_id)

    @property
    def missing(self) -> bool:
        return any(p.missing for p in self.paks)

    @property
    def size(self) -> int:
        return sum(p.size for p in self.paks)

    @property
    def slots(self) -> list[int]:
        return [p.slot for p in self.paks if p.slot]

    @property
    def option(self) -> str:
        """Which file of the page this is, for example one color of a skin."""
        return self.file_description or self.file_name if self.known else ""

    def set_metadata(self, card: ModCard, file: ModFile | None) -> None:
        self.name, self.model, self.mod_id, self.url = card.name, card.model, card.id, card.url
        self.author, self.author_url = card.author, card.author_url
        self.category, self.subcategory = card.category, card.subcategory
        self.mature = card.mature
        self.version = (file.version if file else "") or card.version
        if file:
            self.file_id, self.file_name = file.id, file.name
            self.file_description, self.file_added, self.md5 = file.description, file.added, file.md5


def _load_mod(raw: dict) -> Mod:
    names = Mod.__dataclass_fields__
    values = {k: v for k, v in raw.items() if k in names and k != "paks"}
    paks = [Pak(**{k: v for k, v in p.items() if k in Pak.__dataclass_fields__}) for p in raw.get("paks", [])]
    return Mod(**values, paks=paks)


def _sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def _slug(name: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")[:40] or "mod"


class Library:
    def __init__(self, game_dir: Path, root: Path | None = None):
        self.game_dir = Path(game_dir)
        self.root = root or data_dir()
        self.db = self.root / "library.json"
        self.journal = self.root / "moves.json"
        self.thumbs = self.root / "thumbnails"
        self.mods: list[Mod] = []
        self.lock = threading.RLock()
        self._indexes: dict[tuple[str, int, int], VpkIndex | None] = {}
        self._load()

    # Folders

    @property
    def addons(self) -> Path:
        """The addons folder. Wine ignores case, so an "Addons" folder also counts."""
        exact = self.game_dir / "addons"
        if not exact.is_dir() and self.game_dir.is_dir():
            for p in self.game_dir.iterdir():
                if p.name.lower() == "addons" and p.is_dir():
                    return p
        return exact

    # Saved list

    def _load(self) -> None:
        for path in (self.db, self.db.with_suffix(".bak")):
            try:
                raw = json.loads(path.read_text("utf-8"))
                self.mods = [_load_mod(m) for m in raw["mods"]]
                return
            except FileNotFoundError:
                continue
            except (OSError, ValueError, KeyError, TypeError, AttributeError):
                if path == self.db:
                    # Keep the damaged file so that nothing is lost.
                    shutil.copyfile(path, self.root / f"library-damaged-{int(time.time())}.json")
        self.mods = []

    def save(self) -> None:
        if self.db.exists():
            shutil.copyfile(self.db, self.db.with_suffix(".bak"))
        write_json(self.db, {"version": 1, "game_dir": str(self.game_dir), "mods": [asdict(m) for m in self.mods]})

    def get(self, uid: str) -> Mod:
        for m in self.mods:
            if m.id == uid:
                return m
        raise LibraryError("This mod is no longer in the list.")

    def by_source(self, model: str, mod_id: int) -> list[Mod]:
        return [m for m in self.mods if m.model == model and m.mod_id == mod_id]

    # Compare the list with the folder

    def scan(self) -> bool:
        """Match the list to the files on disk. Returns True if the list changed."""
        with self.lock:
            self._finish_moves()
            addons = self.addons
            before = json.dumps([asdict(m) for m in self.mods])
            on_disk: dict[str, VpkSet] = {}
            for folder in (addons, addons / "disabled"):
                for s in group_vpks(self._vpk_files(folder), addons):
                    on_disk[s.name.lower()] = s

            lost: list[tuple[Mod, Pak]] = []
            for mod in self.mods:
                for pak in mod.paks:
                    key = str(pak.files(addons)[0][0].relative_to(addons)).lower()
                    s = on_disk.get(key)
                    if s is not None and self._same(pak, s):
                        pak.missing = False
                        pak.parts = sorted(s.parts)
                        del on_disk[key]
                    else:
                        lost.append((mod, pak))

            # A file may have been renamed by hand. Look for the same content.
            for mod, pak in lost:
                match = next((k for k, s in on_disk.items() if s.size == pak.size and pak.sha256
                              and _sha256(s.main) == pak.sha256), None)
                if match is None:
                    pak.missing = True
                    continue
                self._point(pak, on_disk.pop(match), addons)
                mod.enabled = bool(pak.slot)

            # Anything left was put here by hand or by another tool.
            new = []
            for s in on_disk.values():
                pak = Pak(name=s.main.name, stem="")
                self._point(pak, s, addons)
                pak.size, pak.sha256 = s.size, _sha256(s.main)
                stem = re.sub(r"(_dir)?\.vpk$", "", s.main.name, flags=re.I)
                new.append(Mod(id=uuid.uuid4().hex, name=stem, enabled=bool(pak.slot), paks=[pak],
                               installed_at=int(s.main.stat().st_mtime)))
            for mod in sorted(new, key=lambda m: m.paks[0].slot or 100):
                slot = mod.paks[0].slot or 1000
                at = next((i for i, m in enumerate(self.mods) if m.slots and min(m.slots) > slot), len(self.mods))
                self.mods.insert(at, mod)

            changed = json.dumps([asdict(m) for m in self.mods]) != before
            if changed:
                self.save()
            return changed

    @staticmethod
    def _same(pak: Pak, s: VpkSet) -> bool:
        if s.size != pak.size:
            return False
        mtime = s.main.stat().st_mtime_ns
        if mtime != pak.mtime:
            if _sha256(s.main) != pak.sha256:
                return False
            pak.mtime = mtime
        return True

    @staticmethod
    def _vpk_files(folder: Path) -> list[Path]:
        """VPK files in one folder. Endings such as _DIR.VPK become lower case."""
        out = []
        for p in folder.glob("*") if folder.is_dir() else []:
            if p.suffix.lower() != ".vpk" or not p.is_file():
                continue
            fixed = p.with_name(re.sub(r"(_dir|_\d{3})?\.vpk$", lambda m: m.group(0).lower(), p.name, flags=re.I))
            if fixed != p and not fixed.exists():
                p = p.rename(fixed)
            out.append(p)
        return out

    @staticmethod
    def _point(pak: Pak, s: VpkSet, addons: Path) -> None:
        name = str(s.main.relative_to(addons))
        pak.single = not name.lower().endswith("_dir.vpk")
        pak.stem = name[: -len(".vpk")] if pak.single else name[: -len("_dir.vpk")]
        pak.parts = sorted(s.parts)
        pak.mtime = s.main.stat().st_mtime_ns
        pak.missing = False

    # Move files

    def apply(self) -> None:
        """Rename files so that they match the list: order and on/off."""
        with self.lock:
            addons = self.addons
            slot = 0
            plan: list[tuple[Path, Path]] = []
            changes: list[tuple[Pak, str]] = []
            for mod in self.mods:
                for i, pak in enumerate(mod.paks):
                    if pak.missing:
                        continue
                    if mod.enabled:
                        slot += 1
                        stem = f"pak{slot:02d}"
                    elif pak.stem.startswith("disabled/"):
                        continue
                    else:
                        stem = f"disabled/{_slug(mod.name)}-{mod.id[:6]}-{i + 1}"
                    if stem != pak.stem or pak.single:
                        for path, suffix in pak.files(addons):
                            suffix = suffix if re.fullmatch(r"_\d{3}", suffix) else "_dir"
                            plan.append((path, addons / f"{stem}{suffix}.vpk"))
                        changes.append((pak, stem))
            if slot > MAX_PAKS:
                raise LibraryError(f"Deadlock loads at most {MAX_PAKS} mod files. Turn off a mod first.")

            self._move(plan)
            for pak, stem in changes:
                pak.stem, pak.single = stem, False
            self.save()
            self.journal.unlink(missing_ok=True)

    def _move(self, plan: list[tuple[Path, Path]]) -> None:
        if not plan:
            return
        sources = {a for a, _ in plan}
        for a, b in plan:
            if not a.is_file():
                raise LibraryError(f"{a.name} is missing from the addons folder.")
            if b.exists() and b not in sources:
                raise LibraryError(f"{b.name} is already in the addons folder. Reload the list, then try again.")
        steps = [(a, a.with_name(f".deadbolt-{i}-{uuid.uuid4().hex[:6]}"), b) for i, (a, b) in enumerate(plan)]
        for _, _, b in steps:
            b.parent.mkdir(parents=True, exist_ok=True)

        # If the app stops in the middle, the next start uses the journal to undo the moves.
        self._write_journal(1, steps)
        try:
            for a, t, _ in steps:
                os.rename(a, t)
            self._write_journal(2, steps)
            for _, t, b in steps:
                os.rename(t, b)
        except OSError as e:
            self._finish_moves()
            raise LibraryError(f"The mod files could not be renamed: {e.strerror}.") from e

    def _write_journal(self, phase: int, steps) -> None:
        write_json(self.journal, {"phase": phase, "steps": [[str(p) for p in step] for step in steps]})

    def _finish_moves(self) -> None:
        """Undo a move that was interrupted. The saved list still has the old names."""
        try:
            raw = json.loads(self.journal.read_text("utf-8"))
            phase, steps = raw["phase"], [tuple(Path(p) for p in s) for s in raw["steps"]]
        except FileNotFoundError:
            return
        except (OSError, ValueError, TypeError, KeyError):
            self.journal.unlink(missing_ok=True)
            return
        if phase == 2:
            for _, t, b in steps:
                if not t.exists() and b.exists():
                    os.rename(b, t)
            self._write_journal(1, steps)
        for a, t, _ in steps:
            if t.exists():
                os.rename(t, a)
        self.journal.unlink(missing_ok=True)

    # Actions

    def add(self, card: ModCard, file: ModFile, sets: list[VpkSet], thumb: bytes | None = None,
            replace: Mod | None = None) -> Mod:
        """Copy the chosen VPK files in. With replace, keep its place in the order."""
        addons = self.addons
        with self.lock:
            self._check_room(len(sets), replace)
        token = uuid.uuid4().hex[:8]
        paks: list[Pak] = []
        copied: list[tuple[Path, Path]] = []
        try:
            (addons / "disabled").mkdir(parents=True, exist_ok=True)
            # Copy under a ".part" name first. A copy can be slow, and scan() must not see it.
            for i, s in enumerate(sets):
                stem = f"disabled/{_slug(card.name)}-{token}-{i + 1}"
                pak = Pak(name=s.name, stem=stem, parts=sorted(s.parts), size=s.size)
                for target, suffix in pak.files(addons):
                    part = target.with_name(target.name + ".part")
                    copied.append((part, target))
                    shutil.copyfile(s.parts.get(suffix, s.main), part)
                main = copied[-len(s.parts) - 1][0]
                pak.sha256, pak.mtime = _sha256(main), main.stat().st_mtime_ns
                paks.append(pak)
            with self.lock:
                self._check_room(len(sets), replace)
                for part, target in copied:
                    os.rename(part, target)
                now = int(time.time())
                if replace is None:
                    mod, old_paks = Mod(id=uuid.uuid4().hex, name=card.name, installed_at=now), []
                    self.mods.append(mod)
                else:
                    mod = self.get(replace.id)
                    old_paks = mod.paks
                mod.paks = paks
                mod.updated_at = now
                mod.set_metadata(card, file)
                self._save_thumb(mod, thumb)
                self.save()
                for pak in old_paks:
                    if not pak.missing:
                        self._delete(pak)
                if mod.enabled:
                    for other in self.rivals(mod):
                        other.enabled = False
                self.apply()
                return mod
        except OSError as e:
            for part, _ in copied:
                part.unlink(missing_ok=True)
            raise LibraryError(f"The mod could not be copied to the addons folder: {e.strerror}.") from e

    def _check_room(self, new: int, replace: Mod | None) -> None:
        if replace is not None and not self.get(replace.id).enabled:
            return
        used = sum(len(m.paks) for m in self.mods if m.enabled and (replace is None or m.id != replace.id))
        if used + new > MAX_PAKS:
            raise LibraryError(f"Deadlock loads at most {MAX_PAKS} mod files. Turn off a mod first.")

    def clear_partial_copies(self) -> None:
        for p in (self.addons / "disabled").glob("*.part"):
            p.unlink(missing_ok=True)

    def _save_thumb(self, mod: Mod, data: bytes | None) -> None:
        if data:
            self.thumbs.mkdir(parents=True, exist_ok=True)
            mod.thumb = f"{mod.id}.img"
            (self.thumbs / mod.thumb).write_bytes(data)

    def thumb_path(self, mod: Mod) -> Path | None:
        path = self.thumbs / Path(mod.thumb).name if mod.thumb else None
        return path if path and path.is_file() else None

    def identify(self, uid: str, card: ModCard, thumb: bytes | None = None) -> None:
        """Attach a GameBanana page to a mod that was found in the folder."""
        with self.lock:
            mod = self.get(uid)
            mod.set_metadata(card, None)
            mod.version = ""  # the page's version may not be the installed one
            self._save_thumb(mod, thumb)
            self.save()

    def _delete(self, pak: Pak) -> None:
        for path, _ in pak.files(self.addons):
            path.unlink(missing_ok=True)

    def remove(self, uid: str) -> None:
        with self.lock:
            mod = self.get(uid)
            try:
                for pak in mod.paks:
                    if not pak.missing:
                        self._delete(pak)
            except OSError as e:
                raise LibraryError(f"The mod files could not be deleted: {e.strerror}.") from e
            if mod.thumb:
                (self.thumbs / Path(mod.thumb).name).unlink(missing_ok=True)
            self.mods.remove(mod)
            self.save()
            self.apply()

    def set_enabled(self, uid: str, on: bool) -> list[Mod]:
        """Turn a mod on or off. Returns other options that this turned off."""
        with self.lock:
            mod = self.get(uid)
            off = self.rivals(mod) if on else []
            before = [(m, m.enabled) for m in (mod, *off)]
            mod.enabled = on
            for other in off:
                other.enabled = False
            try:
                self.apply()
            except LibraryError:
                for m, was in before:
                    m.enabled = was
                raise
            return off

    def rivals(self, mod: Mod) -> list[Mod]:
        """Other options from the same page that are on and change the same files.

        Only one color of a skin can show, so these cannot be on together.
        Options that change different files are not rivals.
        """
        if not mod.known:
            return []
        mine = self._contents(mod)
        return [m for m in self.by_source(mod.model, mod.mod_id)
                if m.id != mod.id and m.enabled and mine & self._contents(m)]

    def _contents(self, mod: Mod) -> set[str]:
        names: set[str] = set()
        for pak in mod.paks:
            if not pak.missing and (idx := self.index(pak)):
                names |= {f for f in idx.files if "/" in f}
        return names

    def reorder(self, order: list[str]) -> None:
        with self.lock:
            old = list(self.mods)
            rank = {uid: i for i, uid in enumerate(order)}
            self.mods.sort(key=lambda m: rank.get(m.id, len(rank)))
            try:
                self.apply()
            except LibraryError:
                self.mods = old
                raise

    # Contents

    def index(self, pak: Pak) -> VpkIndex | None:
        path = pak.files(self.addons)[0][0]
        try:
            st = path.stat()
        except OSError:
            return None
        key = (pak.sha256 or str(path), st.st_size, 0)
        if key not in self._indexes:
            try:
                self._indexes[key] = read_index(path)
            except VpkError:
                self._indexes[key] = None
        return self._indexes[key]

    def overlaps(self) -> dict[str, list[tuple[str, int]]]:
        """For each enabled mod: the mods above it that win, with the file count."""
        with self.lock:
            mods = [(m.id, [p for p in m.paks if not p.missing]) for m in self.mods if m.enabled]
        contents = []
        for uid, paks in mods:
            names: set[str] = set()
            for p in paks:
                if idx := self.index(p):
                    names |= {f for f in idx.files if "/" in f}
            contents.append((uid, names))
        out: dict[str, list[tuple[str, int]]] = {}
        for i, (uid, names) in enumerate(contents):
            hits = [(other, len(names & theirs)) for other, theirs in contents[:i] if names & theirs]
            if hits:
                out[uid] = hits
        return out


def image_cache() -> Path:
    path = cache_dir() / "images"
    path.mkdir(parents=True, exist_ok=True)
    return path
