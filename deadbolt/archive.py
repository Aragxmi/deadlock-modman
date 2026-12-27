"""Take the .vpk files out of a downloaded archive."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

from .sysenv import clean_env
from .vpk import VpkError, read_index

_ARCHIVES = (".zip", ".rar", ".7z", ".tar", ".gz", ".xz", ".bz2")
_MAX_UNPACKED = 12 * 1024**3


class ArchiveError(Exception):
    pass


@dataclass
class VpkSet:
    """One mod file as the game sees it: a _dir.vpk and its numbered parts."""

    name: str  # path inside the archive, for the user to read
    main: Path
    parts: dict[str, Path] = field(default_factory=dict)  # "_000" -> file
    files: frozenset[str] = frozenset()

    @property
    def size(self) -> int:
        return sum(p.stat().st_size for p in [self.main, *self.parts.values()])


def seven_zip() -> str:
    override = os.environ.get("DEADBOLT_7Z")
    if override:
        return override
    base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent.parent / "packaging"))
    bundled = base / "bin" / "7zzs"
    if bundled.is_file():
        return str(bundled)
    for name in ("7zz", "7zzs", "7z"):
        if found := shutil.which(name):
            return found
    raise ArchiveError("7-Zip was not found.")


def _run(args: list[str]) -> subprocess.CompletedProcess:
    # "-p-" gives a wrong password, so 7-Zip never waits for one.
    return subprocess.run([seven_zip(), *args, "-p-", "-bd", "-y"], env=clean_env(), stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")


def _check_size(archive: Path, out: Path) -> None:
    listing = _run(["l", "-slt", str(archive)])
    if listing.returncode > 1:
        if "password" in listing.stdout.lower() or "encrypted" in listing.stdout.lower():
            raise ArchiveError("The archive needs a password. Install this mod by hand.")
        raise ArchiveError("The archive is damaged, or its type is not supported.")
    total = sum(int(m) for m in re.findall(r"^Size = (\d+)$", listing.stdout.split("----------", 1)[-1], re.M))
    if total > _MAX_UNPACKED:
        raise ArchiveError("The archive is too large to unpack safely.")
    if total > shutil.disk_usage(out).free - 200 * 1024**2:
        raise ArchiveError("There is not enough free disk space to unpack this mod.")


def _unpack(archive: Path, out: Path, patterns: list[str]) -> None:
    out.mkdir(parents=True, exist_ok=True)
    _check_size(archive, out)
    done = _run(["x", f"-o{out}", *[f"-ir!{p}" for p in patterns], str(archive)])
    if done.returncode > 1:
        if "password" in done.stdout.lower():
            raise ArchiveError("The archive needs a password. Install this mod by hand.")
        raise ArchiveError("The archive could not be unpacked. The download may be damaged.")


def _regular_files(root: Path) -> list[Path]:
    """Files that are really inside root. Links are skipped."""
    base = os.path.realpath(root)
    out = []
    for folder, _dirs, names in os.walk(root, followlinks=False):
        for name in names:
            p = Path(folder, name)
            if not p.is_symlink() and p.is_file() and os.path.realpath(p).startswith(base + os.sep):
                out.append(p)
    return sorted(out)


def group_vpks(paths: list[Path], root: Path) -> list[VpkSet]:
    """Pair each main VPK with its numbered parts."""
    by_key = {(p.parent, p.name.lower()): p for p in paths if p.suffix.lower() == ".vpk"}
    used: set[Path] = set()
    out: list[VpkSet] = []
    for (folder, low), path in sorted(by_key.items(), key=lambda kv: str(kv[1]).lower()):
        if not low.endswith("_dir.vpk"):
            continue
        stem = low[: -len("_dir.vpk")]
        parts = {
            m.group(1): p for (f, n), p in by_key.items()
            if f == folder and (m := re.fullmatch(re.escape(stem) + r"(_\d{3})\.vpk", n))
        }
        used.update([path, *parts.values()])
        out.append(VpkSet(str(path.relative_to(root)), path, parts))
    for path in sorted(by_key.values(), key=lambda p: str(p).lower()):
        if path not in used:
            out.append(VpkSet(str(path.relative_to(root)), path))
    return out


def extract_vpks(archive: Path, name: str, workdir: Path) -> list[VpkSet]:
    """Unpack an archive and return the valid VPK files in it."""
    out = workdir / "files"
    out.mkdir(parents=True, exist_ok=True)
    if name.lower().endswith(".vpk"):
        shutil.copyfile(archive, out / Path(name).name)
    else:
        nested = [f"*{ext}" for ext in _ARCHIVES]
        _unpack(archive, out, ["*.vpk", *nested])
        # Some authors put one archive inside another.
        for i, inner in enumerate(p for p in _regular_files(out) if p.suffix.lower() in _ARCHIVES):
            if i >= 20:
                break
            try:
                _unpack(inner, inner.with_name(inner.stem + "-unpacked"), ["*.vpk"])
            except ArchiveError:
                continue
            finally:
                inner.unlink(missing_ok=True)

    good: list[VpkSet] = []
    problem = ""
    for s in group_vpks(_regular_files(out), out):
        try:
            index = read_index(s.main)
        except VpkError as e:
            problem = problem or str(e)
            continue
        have = {int(k[1:]) for k in s.parts}
        if not index.archives <= have:
            problem = problem or "A numbered part of the VPK is missing."
            continue
        s.files = index.files
        good.append(s)
    if not good:
        if problem:
            raise ArchiveError(f"The mod file cannot be used. {problem}")
        raise ArchiveError("This download has no .vpk file, so the app cannot install it. "
                           "Read the mod page for the steps.")
    return good


def default_choice(sets: list[VpkSet]) -> list[int]:
    """Pick files that do not replace each other. Variants of one skin overlap."""
    chosen: list[int] = []
    for i, s in enumerate(sets):
        if all(not (s.files & sets[j].files) for j in chosen):
            chosen.append(i)
    return chosen
