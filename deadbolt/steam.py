"""Find the Deadlock folder in the Steam libraries on this computer."""

from __future__ import annotations

import os
from pathlib import Path

from . import DEADLOCK_APPID
from .gameinfo import GameInfoError, tokenize

_ROOTS = (
    "~/.local/share/Steam",
    "~/.steam/steam",
    "~/.steam/root",
    "~/.steam/debian-installation",
    "~/.var/app/com.valvesoftware.Steam/.local/share/Steam",
    "~/.var/app/com.valvesoftware.Steam/data/Steam",
    "~/snap/steam/common/.local/share/Steam",
)


def _values(path: Path, wanted: str) -> list[str]:
    """Every value that a key has in a Valve text file."""
    try:
        tokens = tokenize(path.read_text("utf-8", "replace"))
    except (OSError, GameInfoError):
        return []
    out = []
    for a, b in zip(tokens, tokens[1:]):
        if a.kind == b.kind == "str" and a.text.lower() == wanted:
            out.append(b.text.replace("\\\\", "\\"))
    return out


def libraries() -> list[Path]:
    seen: dict[str, Path] = {}
    for root in _ROOTS:
        base = Path(os.path.expanduser(root))
        if not base.is_dir():
            continue
        found = [base]
        for vdf in (base / "steamapps/libraryfolders.vdf", base / "config/libraryfolders.vdf"):
            found += [Path(v) for v in _values(vdf, "path")]
        for lib in found:
            seen.setdefault(os.path.realpath(lib), lib)
    return list(seen.values())


def is_game_dir(path: Path | str) -> bool:
    return bool(str(path)) and (Path(path) / "gameinfo.gi").is_file()


def normalize(path: Path | str) -> Path | None:
    """Accept any folder from Deadlock/ down to addons/, or gameinfo.gi itself."""
    p = Path(os.path.expanduser(str(path).strip()))
    if p.name == "gameinfo.gi":
        p = p.parent
    for candidate in (p, p / "game/citadel", p / "citadel", p / "Deadlock/game/citadel", p.parent,
                      p / "steamapps/common/Deadlock/game/citadel"):
        if candidate.name == "citadel" and is_game_dir(candidate):
            return candidate
    return None


def find_game() -> Path | None:
    for lib in libraries():
        names = _values(lib / f"steamapps/appmanifest_{DEADLOCK_APPID}.acf", "installdir")
        for name in [*names, "Deadlock"]:
            candidate = lib / "steamapps/common" / name / "game/citadel"
            if is_game_dir(candidate):
                return candidate
    return None
