"""Read the file list of a Valve VPK. Nothing here changes a VPK."""

from __future__ import annotations

import re
import struct
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

SIGNATURE = 0x55AA1234
_MAX_TREE = 256 * 1024 * 1024


class VpkError(Exception):
    pass


@dataclass(frozen=True)
class VpkIndex:
    files: frozenset[str]
    archives: frozenset[int]  # numbers of the _000.vpk parts that it needs


def read_index(path: Path) -> VpkIndex:
    try:
        with open(path, "rb") as f:
            head = f.read(12)
            if len(head) < 12:
                raise VpkError("The file is too short to be a VPK.")
            sig, version, tree_size = struct.unpack("<III", head)
            if sig != SIGNATURE:
                raise VpkError("The file is not a VPK.")
            if version == 2:
                f.read(16)
            elif version != 1:
                raise VpkError(f"VPK version {version} is not supported.")
            if tree_size > _MAX_TREE:
                raise VpkError("The VPK file list is too large.")
            tree = f.read(tree_size)
    except OSError as e:
        raise VpkError(f"The VPK could not be read: {e.strerror}.") from e
    if len(tree) != tree_size:
        raise VpkError("The VPK is cut short.")

    files: set[str] = set()
    archives: set[int] = set()
    pos = 0

    def text() -> str:
        nonlocal pos
        end = tree.find(b"\0", pos)
        if end < 0:
            raise VpkError("The VPK file list is damaged.")
        value = tree[pos:end].decode("utf-8", "replace")
        pos = end + 1
        return value

    while ext := text():
        while folder := text():
            while name := text():
                if pos + 18 > len(tree):
                    raise VpkError("The VPK file list is damaged.")
                _crc, preload, archive, _off, _len, _end = struct.unpack_from("<IHHIIH", tree, pos)
                pos += 18 + preload
                if archive != 0x7FFF:
                    archives.add(archive)
                full = name if ext == " " else f"{name}.{ext}"
                if folder.strip():
                    full = f"{folder}/{full}"
                files.add(full.lower())
    return VpkIndex(frozenset(files), frozenset(archives))


# Valve's internal hero names that differ from the public names.
_HEROES = {
    "atlas": "Abrams", "gigawatt": "Seven", "hornet": "Vindicta", "inferno": "Infernus",
    "ghost": "Lady Geist", "orion": "Grey Talon", "chrono": "Paradox", "synth": "Pocket",
    "engineer": "McGinnis", "digger": "Mo & Krill", "krill": "Mo & Krill", "tengu": "Ivy",
    "astro": "Holliday", "magician": "Sinclair", "nano": "Calico", "viper": "Vyper",
    "vampirebat": "Mina", "bookworm": "Paige", "frank": "Victor", "punkgoat": "Billy",
    "sumo": "Dynamo",
}
_PLAIN = {
    "abrams", "bebop", "calico", "drifter", "doorman", "dynamo", "haze", "holliday", "infernus", "ivy",
    "kelvin", "lash", "mcginnis", "mina", "mirage", "paige", "paradox", "pocket", "seven", "shiv",
    "sinclair", "victor", "vindicta", "viscous", "vyper", "warden", "wraith", "yamato",
}
_KINDS = (
    ("panorama/", "HUD"), ("sounds/", "sounds"), ("soundevents/", "sounds"),
    ("particles/", "effects"), ("maps/", "maps"), ("models/", "models"),
    ("materials/", "textures"), ("scripts/", "scripts"),
)


def describe(files) -> str:
    """A short guess at what a VPK changes, for mods with no metadata."""
    heroes: Counter[str] = Counter()
    kinds: Counter[str] = Counter()
    for name in files:
        for prefix, label in _KINDS:
            if name.startswith(prefix):
                kinds[label] += 1
                break
        for word in set(re.split(r"[/_.\-]+", name)):
            if word in _PLAIN:
                heroes[word.capitalize() if word != "mcginnis" else "McGinnis"] += 1
            elif word in _HEROES and re.search(r"hero|sounds/|vo/", name):
                heroes[_HEROES[word]] += 1
    parts = []
    if heroes:
        top = [h for h, n in heroes.most_common(2) if n >= max(heroes.values()) * 0.3]
        parts.append(" and ".join(top))
    if kinds:
        parts.append(", ".join(k for k, _ in kinds.most_common(3)))
    return ": ".join(parts)
