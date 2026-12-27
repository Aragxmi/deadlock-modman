"""Command line. "--fix" stays small, because it runs before each game start."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from deadbolt import APP_NAME, VERSION


def _game(settings) -> Path | None:
    from deadbolt import steam
    saved = settings["game_dir"]
    return Path(saved) if steam.is_game_dir(saved) else steam.find_game()


def fix() -> int:
    from deadbolt import gameinfo
    from deadbolt.config import Settings, backup_dir
    settings = Settings()
    game = _game(settings)
    if not game:
        print(f"{APP_NAME}: Deadlock was not found.", file=sys.stderr)
        return 1
    try:
        result = gameinfo.update_file(game / "gameinfo.gi", backup_dir(), settings["mods_on"])
    except gameinfo.GameInfoError as e:
        print(f"{APP_NAME}: {e}", file=sys.stderr)
        return 1
    print(f"{APP_NAME}: gameinfo.gi " + ("is updated." if result.changed else "already has the right lines."))
    return 0


def list_mods() -> int:
    from deadbolt.config import Settings
    from deadbolt.library import Library
    game = _game(Settings())
    if not game:
        print("Deadlock was not found.", file=sys.stderr)
        return 1
    for m in Library(game).mods:
        slot = f"{m.slots[0]:02d}" if m.enabled and m.slots else "--"
        print(f"{slot}  {m.name}  {m.version}  {m.author}  {m.url}".rstrip())
    return 0


def main() -> int:
    p = argparse.ArgumentParser(prog="deadbolt", description="Manage Deadlock mods.")
    p.add_argument("link", nargs="?", default="", help="a GameBanana link to open")
    p.add_argument("--fix", action="store_true", help="write the mod lines into gameinfo.gi, then stop")
    p.add_argument("--list", action="store_true", help="print the installed mods, then stop")
    p.add_argument("--version", action="version", version=f"{APP_NAME} {VERSION}")
    args = p.parse_args()
    if args.fix:
        return fix()
    if args.list:
        return list_mods()
    from deadbolt.ui.app import run
    return run(args.link)


if __name__ == "__main__":
    sys.exit(main())
