"""Folders and saved settings."""

from __future__ import annotations

import json
import os
import tempfile
from pathlib import Path

from . import APP_ID


def _xdg(var: str, default: str) -> Path:
    value = os.environ.get(var, "")
    base = Path(value) if value.startswith("/") else Path.home() / default
    return base / APP_ID


def config_dir() -> Path:
    return _xdg("XDG_CONFIG_HOME", ".config")


def data_dir() -> Path:
    return _xdg("XDG_DATA_HOME", ".local/share")


def cache_dir() -> Path:
    return _xdg("XDG_CACHE_HOME", ".cache")


def backup_dir() -> Path:
    return data_dir() / "backups"


def write_json(path: Path, value) -> None:
    """Write JSON so that a crash can never leave half a file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}-", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(value, f, indent=1, ensure_ascii=False)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise


DEFAULTS = {
    "game_dir": "",  # .../common/Deadlock/game/citadel
    "mods_on": True,  # whether gameinfo.gi should load citadel/addons
    "show_mature": False,
    "one_click": False,
    "background_fix": False,
    "window": "",
}


class Settings:
    def __init__(self, path: Path | None = None):
        self.path = path or config_dir() / "settings.json"
        self._values = dict(DEFAULTS)
        try:
            loaded = json.loads(self.path.read_text("utf-8"))
            if isinstance(loaded, dict):
                for key, default in DEFAULTS.items():
                    if isinstance(loaded.get(key), type(default)):
                        self._values[key] = loaded[key]
        except (OSError, ValueError):
            pass

    def __getitem__(self, key: str):
        return self._values[key]

    def __setitem__(self, key: str, value) -> None:
        if self._values[key] != value:
            self._values[key] = value
            write_json(self.path, self._values)
