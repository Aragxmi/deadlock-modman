//! Find the Deadlock folder in the Steam libraries on this computer.

use crate::config::home;
use crate::{DEADLOCK_APPID, gameinfo::values_of};
use std::path::{Path, PathBuf};

const ROOTS: [&str; 7] = [
    ".local/share/Steam",
    ".steam/steam",
    ".steam/root",
    ".steam/debian-installation",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ".var/app/com.valvesoftware.Steam/data/Steam",
    "snap/steam/common/.local/share/Steam",
];

fn values(path: PathBuf, key: &str) -> Vec<String> {
    std::fs::read(path).map(|raw| values_of(&raw, key)).unwrap_or_default()
}

pub fn libraries() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for base in ROOTS.map(|r| home().join(r)) {
        if !base.is_dir() {
            continue;
        }
        let mut found = vec![base.clone()];
        for vdf in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
            found.extend(values(base.join(vdf), "path").into_iter().map(PathBuf::from));
        }
        for lib in found {
            if let Ok(real) = lib.canonicalize()
                && !seen.contains(&real) {
                    seen.push(real);
                    out.push(lib);
                }
        }
    }
    out
}

pub fn is_game_dir(path: &Path) -> bool {
    path.is_absolute() && path.join("gameinfo.gi").is_file()
}

/// Accept any folder from Deadlock/ down to addons/, or gameinfo.gi itself.
pub fn normalize(path: &Path) -> Option<PathBuf> {
    let p = if path.file_name().is_some_and(|n| n == "gameinfo.gi") { path.parent()? } else { path };
    [
        Some(p.to_path_buf()),
        Some(p.join("game/citadel")),
        Some(p.join("citadel")),
        Some(p.join("Deadlock/game/citadel")),
        Some(p.join("steamapps/common/Deadlock/game/citadel")),
        p.parent().map(Path::to_path_buf),
        p.parent().map(|q| q.join("citadel")),
    ]
    .into_iter()
    .flatten()
    .find(|c| c.file_name().is_some_and(|n| n == "citadel") && is_game_dir(c))
}

pub fn find_game() -> Option<PathBuf> {
    libraries().into_iter().find_map(|lib| {
        let mut names = values(lib.join(format!("steamapps/appmanifest_{DEADLOCK_APPID}.acf")), "installdir");
        names.push("Deadlock".into());
        names.into_iter().map(|n| lib.join("steamapps/common").join(n).join("game/citadel")).find(|p| is_game_dir(p))
    })
}
