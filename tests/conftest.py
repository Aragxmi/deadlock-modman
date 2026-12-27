import struct, sys
from pathlib import Path
import pytest
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))


def make_vpk(path: Path, files: dict[str, bytes], archive: int | None = None):
    """Write a real version 2 VPK. With archive, the data goes in a _000 part."""
    tree, data, groups = b"", b"", {}
    for name, body in files.items():
        folder, _, base = name.rpartition("/")
        stem, _, ext = base.rpartition(".")
        groups.setdefault(ext, {}).setdefault(folder or " ", []).append((stem, body))
    for ext, folders in groups.items():
        tree += ext.encode() + b"\0"
        for folder, items in folders.items():
            tree += folder.encode() + b"\0"
            for stem, body in items:
                tree += stem.encode() + b"\0"
                tree += struct.pack("<IHHIIH", 0, 0, 0x7FFF if archive is None else archive, len(data), len(body), 0xFFFF)
                data += body
            tree += b"\0"
        tree += b"\0"
    tree += b"\0"
    path.parent.mkdir(parents=True, exist_ok=True)
    head = struct.pack("<IIIIIII", 0x55AA1234, 2, len(tree), 0 if archive is not None else len(data), 0, 0, 0)
    path.write_bytes(head + tree + (b"" if archive is not None else data))
    if archive is not None:
        path.with_name(path.name.replace("_dir.vpk", f"_{archive:03d}.vpk")).write_bytes(data)
    return path


@pytest.fixture
def home(tmp_path, monkeypatch):
    for var, sub in (("HOME", ""), ("XDG_CONFIG_HOME", ".config"), ("XDG_DATA_HOME", ".local/share"), ("XDG_CACHE_HOME", ".cache")):
        p = tmp_path / "home" / sub
        p.mkdir(parents=True, exist_ok=True)
        monkeypatch.setenv(var, str(p))
    return tmp_path / "home"


@pytest.fixture
def game(home):
    g = home / ".local/share/Steam/steamapps/common/Deadlock/game/citadel"
    g.mkdir(parents=True)
    (g / "gameinfo.gi").write_bytes((Path(__file__).parent / "gameinfo_sample.gi").read_bytes())
    return g
