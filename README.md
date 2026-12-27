# Deadbolt

A small Deadlock mod manager for Linux.

- It writes the mod lines into `game/citadel/gameinfo.gi`, in the right place in `SearchPaths`.
- It downloads and installs mods and sounds from GameBanana, and updates them.
- It shows the comments of each mod, with the newest one first. Words such as "not working" have a color.
- It saves the name, author, version, page, picture and files of each mod.
- It exports your list of mods as a text file or a short code. A friend can import it.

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

## Share your mods

Click **Export** to get a code such as `DEADBOLT1-…`, or to save a text file. Both hold the links, the files, the order, and which mods are on. The code needs no server, so it does not expire.

Click **Import**, then paste a code or any text with GameBanana links. You can also choose a saved file.

## Build from source

Deadbolt is written in Rust. You need Rust 1.95 or newer.

```sh
cargo run --release     # build and start the app
cargo test              # run the tests
packaging/build.sh      # build the AppImage
```

The code has no `unsafe` blocks. The compiler refuses them.

## License

You can use, change and share Deadbolt for free. You cannot sell it. The license is MIT with the Commons Clause. See [LICENSE](LICENSE).

The bundled programs, libraries and fonts keep their own licenses. See [packaging/licenses](packaging/licenses/README.txt).
