# Deadbolt

A small Deadlock mod manager for Linux.

- It writes the mod lines into `game/citadel/gameinfo.gi`, in the right place in `SearchPaths`.
- It downloads and installs mods and sounds from GameBanana.
- It saves the name, author, version, page and files of each mod.

## Run

Download `Deadbolt-x86_64.AppImage` from the [releases page](https://github.com/Aragxmi/deadlock-modman/releases), then run:

```sh
chmod +x Deadbolt-x86_64.AppImage
./Deadbolt-x86_64.AppImage
```

Two commands work without a window:

```sh
./Deadbolt-x86_64.AppImage --fix    # write the lines into gameinfo.gi
./Deadbolt-x86_64.AppImage --list   # print the installed mods
```

## Where the files are

| What | Where |
| --- | --- |
| Mods that are on | `game/citadel/addons/pak01_dir.vpk` to `pak99_dir.vpk` |
| Mods that are off | `game/citadel/addons/disabled/` |
| Mod metadata | `~/.local/share/deadbolt/library.json` |
| Backups of gameinfo.gi | `~/.local/share/deadbolt/backups/` |
| Settings | `~/.config/deadbolt/settings.json` |
| Pictures, log | `~/.cache/deadbolt/` |

## Run from source

```sh
pip install PySide6-Essentials requests certifi
python -m deadbolt
```

`packaging/build.sh` builds the AppImage. `pytest tests` runs the tests. The tests need `pytest`, `pillow`, `7z` and `rar`.

## License

You can use, change and share Deadbolt for free. You cannot sell it. The license is MIT with the Commons Clause. See [LICENSE](LICENSE).

The bundled programs, libraries and fonts keep their own licenses. See [packaging/licenses](packaging/licenses/README.txt).
