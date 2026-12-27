"""Read and repair the SearchPaths block of Deadlock's gameinfo.gi.

The block that mods need, in this order:

    Game                citadel/addons
    Mod                 citadel
    Write               citadel
    Game                citadel
    Write               core
    Mod                 core
    Game                core

Only these seven lines are managed. Comments, language paths and any new
paths that Valve adds stay where they are.
"""

from __future__ import annotations

import hashlib
import os
import re
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path

ADDONS = "citadel/addons"
ADDONS_LINE = ("Game", ADDONS)
CITADEL_LINES = [("Mod", "citadel"), ("Write", "citadel"), ("Game", "citadel")]
CORE_LINES = [("Write", "core"), ("Mod", "core"), ("Game", "core")]
WANTED = [ADDONS_LINE, *CITADEL_LINES, *CORE_LINES]

_MANAGED_KEYS = {"game", "mod", "write"}
_MANAGED_VALUES = {ADDONS, "citadel", "core"}
_KEY_COLUMN = 20
_KEEP_BACKUPS = 15


class GameInfoError(Exception):
    """The file is missing, or it does not have the expected structure."""


@dataclass
class Token:
    kind: str  # "str", "{" or "}"
    text: str
    start: int
    end: int


@dataclass
class Entry:
    key: str
    value: str
    start: int
    end: int

    @property
    def pair(self) -> tuple[str, str]:
        value = self.value.replace("\\", "/").rstrip("/").lower()
        if value.startswith("./"):
            value = value[2:]
        return self.key.lower(), value

    @property
    def managed(self) -> bool:
        key, value = self.pair
        return key in _MANAGED_KEYS and value in _MANAGED_VALUES


@dataclass
class Result:
    path: Path
    changed: bool
    before: str = field(repr=False, default="")
    after: str = field(repr=False, default="")
    backup: Path | None = None


def _norm(pairs) -> list[tuple[str, str]]:
    return [(k.lower(), v.lower()) for k, v in pairs]


def tokenize(text: str) -> list[Token]:
    out: list[Token] = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c.isspace() or c == "\ufeff":
            i += 1
        elif text.startswith("//", i):
            while i < n and text[i] not in "\r\n":
                i += 1
        elif c in "{}":
            out.append(Token(c, c, i, i + 1))
            i += 1
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" and j + 1 < n and text[j + 1] in '"\\' else 1
            if j >= n:
                raise GameInfoError("gameinfo.gi has a quote that is never closed.")
            out.append(Token("str", text[i + 1 : j], i, j + 1))
            i = j + 1
        else:
            j = i
            while j < n and not text[j].isspace() and text[j] not in '"{}':
                j += 1
            out.append(Token("str", text[i:j], i, j))
            i = j
    return out


def _find_search_paths(text: str) -> tuple[int, int, list[Entry]]:
    """Return (start, end, entries). start/end are the inside of the braces."""
    tokens = tokenize(text)
    stack: list[str] = []
    pending: Token | None = None
    entries: list[Entry] = []
    inside_at: int | None = None
    found: tuple[int, int, list[Entry]] | None = None

    for tok in tokens:
        if tok.kind == "{":
            if pending is None:
                raise GameInfoError("gameinfo.gi has a block without a name.")
            stack.append(pending.text.lower())
            pending = None
            if stack == ["gameinfo", "filesystem", "searchpaths"] and found is None:
                inside_at, entries = tok.end, []
        elif tok.kind == "}":
            if not stack:
                raise GameInfoError("gameinfo.gi has one closing brace too many.")
            if inside_at is not None and len(stack) == 3:
                found = (inside_at, tok.start, entries)
                inside_at = None
            stack.pop()
            pending = None
        elif pending is None:
            pending = tok
        else:
            if tok.text.startswith("[") and tok.text.endswith("]"):
                continue  # platform condition such as [$WIN32]
            if inside_at is not None and len(stack) == 3:
                entries.append(Entry(pending.text, tok.text, pending.start, tok.end))
            pending = None

    if stack:
        raise GameInfoError("gameinfo.gi has a block that is never closed.")
    if found is None:
        raise GameInfoError("gameinfo.gi has no SearchPaths block.")
    return found


def read_entries(text: str) -> list[Entry]:
    return _find_search_paths(text)[2]


def is_correct(text: str, mods_on: bool = True) -> bool:
    """True if the managed lines are right, so the file needs no edit."""
    entries = read_entries(text)
    managed = [e.pair for e in entries if e.managed]
    if not mods_on:
        return _norm([ADDONS_LINE])[0] not in managed
    if managed != _norm(WANTED):
        return False
    first_game = next(e for e in entries if e.key.lower() == "game")
    return first_game.pair[1] == ADDONS


def _line_span(text: str, start: int, end: int) -> tuple[int, int, bool]:
    """Widen a span to its full line if nothing else is on that line."""
    ls = max(text.rfind("\n", 0, start), text.rfind("\r", 0, start)) + 1
    m = re.compile(r"[\r\n]|\Z").search(text, end)
    le = m.start() if m else len(text)
    before, after = text[ls:start], text[end:le]
    if before.strip() or (after.strip() and not after.strip().startswith("//")):
        return start, end, False
    if text.startswith("\r\n", le):
        le += 2
    elif le < len(text):
        le += 1
    return ls, le, True


def patch_text(text: str, mods_on: bool = True) -> str:
    """Return the text with the managed lines replaced by the right ones."""
    if is_correct(text, mods_on):
        return text

    block_start, block_end, entries = _find_search_paths(text)
    newline = "\r\n" if "\r\n" in text else "\n"

    if not mods_on:
        spans = [
            _line_span(text, e.start, e.end)[:2]
            for e in entries
            if e.pair == _norm([ADDONS_LINE])[0]
        ]
        return _splice(text, [(a, b, "") for a, b in spans], mods_on)

    indent = _indent(text, entries, block_start)

    def render(pairs) -> str:
        return "".join(f"{indent}{k:<{_KEY_COLUMN}}{v}{newline}" for k, v in pairs)

    managed = [e for e in entries if e.managed]
    edits: list[tuple[int, int, str]] = []
    spans = [_line_span(text, e.start, e.end) for e in managed]
    for a, b, _ in spans:
        edits.append((a, b, ""))

    def at(entry: Entry) -> int:
        a, _, whole = _line_span(text, entry.start, entry.end)
        return a if whole else entry.start

    # Each group goes where its old lines were.
    citadel_old = [e for e in managed if e.pair[1] in ("citadel", ADDONS)]
    core_old = [e for e in managed if e.pair[1] == "core"]
    others = [e for e in entries if not e.managed]

    if managed:
        game_citadel = next((e for e in citadel_old if e.pair == ("game", "citadel")), None)
        citadel_at = at(game_citadel or (citadel_old or managed)[0])
        game_core = next((e for e in core_old if e.pair == ("game", "core")), None)
        core_at = at(game_core) if game_core else citadel_at
        core_at = max(core_at, citadel_at)
    else:
        lead = [e for e in others if e.key.lower().startswith("game_")]
        if lead:
            citadel_at = _line_span(text, lead[-1].start, lead[-1].end)[1]
        else:
            citadel_at = _after_line(text, block_start)
        core_at = citadel_at

    # The addons line must come before every other Game line.
    addons_at = citadel_at
    foreign = next((e for e in others if e.key.lower() == "game"), None)
    if foreign is not None:
        addons_at = min(addons_at, at(foreign))

    inserts: dict[int, str] = {}
    for pos, pairs in ((addons_at, [ADDONS_LINE]), (citadel_at, CITADEL_LINES), (core_at, CORE_LINES)):
        inserts[pos] = inserts.get(pos, "") + render(pairs)
    edits.extend((pos, pos, body) for pos, body in inserts.items())

    return _splice(text, edits, mods_on)


def _after_line(text: str, pos: int) -> int:
    m = re.compile(r"[^\r\n]*(\r\n|\n|\r)").match(text, pos)
    return m.end() if m and not m.group(0).strip() else pos


def _indent(text: str, entries: list[Entry], block_start: int) -> str:
    for e in [e for e in entries if e.managed] + entries:
        a, _, whole = _line_span(text, e.start, e.end)
        if whole:
            return text[a : e.start]
    ls = text.rfind("\n", 0, block_start) + 1
    base = re.match(r"[ \t]*", text[ls:]).group(0)
    return base + "\t"


def _splice(text: str, edits, mods_on: bool) -> str:
    # Inserts at a position go before a removal that starts there.
    out, pos = [], 0
    for a, b, body in sorted(edits, key=lambda e: (e[0], e[1])):
        a = max(a, pos)
        out.append(text[pos:a])
        out.append(body)
        pos = max(pos, b)
    out.append(text[pos:])
    new = "".join(out)

    # Refuse to write anything that does not read back correctly.
    if not is_correct(new, mods_on):
        raise GameInfoError("The SearchPaths block has an unusual layout, so the file was not changed.")
    old_rest = [(e.key, e.value) for e in read_entries(text) if not e.managed]
    new_rest = [(e.key, e.value) for e in read_entries(new) if not e.managed]
    if old_rest != new_rest:
        raise GameInfoError("The edit would change other search paths, so the file was not changed.")
    return new


def _decode(raw: bytes) -> tuple[str, str]:
    for enc in ("utf-8", "latin-1"):
        try:
            return raw.decode(enc), enc
        except UnicodeDecodeError:
            continue
    raise AssertionError("latin-1 decodes any bytes")


def check_file(path: Path, mods_on: bool = True) -> bool:
    try:
        text, _ = _decode(Path(path).read_bytes())
    except FileNotFoundError:
        raise GameInfoError(f"There is no gameinfo.gi at {path}.") from None
    except OSError as e:
        raise GameInfoError(f"gameinfo.gi could not be read: {e.strerror}.") from e
    return is_correct(text, mods_on)


def update_file(path: Path, backup_dir: Path, mods_on: bool = True) -> Result:
    """Write the right lines into gameinfo.gi. Safe to run at any time."""
    path = Path(path)
    try:
        real = path.resolve(strict=True)
        raw = real.read_bytes()
        mode = real.stat().st_mode & 0o7777
    except FileNotFoundError:
        raise GameInfoError(f"There is no gameinfo.gi at {path}.") from None
    except OSError as e:
        raise GameInfoError(f"gameinfo.gi could not be read: {e.strerror}.") from e

    text, enc = _decode(raw)
    new = patch_text(text, mods_on)
    if new == text:
        return Result(path, False, text, text)

    backup = _backup(raw, backup_dir)
    try:
        fd, tmp = tempfile.mkstemp(prefix=".gameinfo-", dir=real.parent)
        try:
            with os.fdopen(fd, "wb") as f:
                f.write(new.encode(enc))
                f.flush()
                os.fsync(f.fileno())
            os.chmod(tmp, mode)
            os.replace(tmp, real)
        except BaseException:
            Path(tmp).unlink(missing_ok=True)
            raise
    except OSError as e:
        raise GameInfoError(f"gameinfo.gi could not be written: {e.strerror}.") from e
    return Result(path, True, text, new, backup)


def _backup(raw: bytes, backup_dir: Path) -> Path:
    backup_dir.mkdir(parents=True, exist_ok=True)
    digest = hashlib.sha256(raw).hexdigest()[:8]
    for old in backup_dir.glob(f"gameinfo-*-{digest}.gi"):
        return old
    target = backup_dir / f"gameinfo-{time.strftime('%Y%m%d-%H%M%S')}-{digest}.gi"
    target.write_bytes(raw)
    for old in sorted(backup_dir.glob("gameinfo-*.gi"))[:-_KEEP_BACKUPS]:
        old.unlink(missing_ok=True)
    return target
