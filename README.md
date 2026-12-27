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

## Search

The first list and each search show the mods first that are **popular and recent**. The app calculates this from the likes, the views, and the dates when the mod was added and updated. You can choose another order, such as **Newest** or **Most liked**, also for a search.

For fast searches, the app keeps a copy of the GameBanana list on your computer (names, authors, numbers and picture links, about 4 MB). The first copy takes a minute or two, and you can use the app during this time. After that, the app reads only the new mods when you open **Browse**. Once in two weeks it reads the full list again. To delete the copy, delete `~/.cache/deadbolt/index`.

## Groups

Some mods have a main file and extra files, such as recolors or sounds. In Deadbolt, an extra file can be an **add-on** of the main mod:

- An add-on wins over its main mod. The higher add-on wins over the lower one.
- If you turn off the main mod, its add-ons do not load. Each add-on keeps its own switch.
- When you install a second file from the same page, the app asks if it is an add-on, another version, or a replacement.
- To make a group yourself, drag a mod onto another mod, or right-click it and choose **Make it an add-on**. To undo this, drag it out, or choose **Take it out of the group**.

If one download has more than one VPK file, each file has its own switch.

To change many mods at once, click **Select**, or use Ctrl and Shift clicks.

## Details of a mod

Right-click a mod and choose **Edit details**. You can change the GameBanana page, the name, the author and the version as often as you want. Choose which file of the page you have, so that **Update mods** can update it.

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
