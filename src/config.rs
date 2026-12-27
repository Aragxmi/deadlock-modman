//! Folders, saved settings and safe file writes.

use crate::APP_ID;
use serde::{Deserialize, Serialize};
use std::fs::{self, Permissions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    std::env::home_dir().filter(|p| p.is_absolute()).unwrap_or_else(|| PathBuf::from("/"))
}

fn xdg(var: &str, default: &str) -> PathBuf {
    match std::env::var_os(var).map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => home().join(default),
    }
}

pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}

pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

pub fn config_dir() -> PathBuf {
    config_home().join(APP_ID)
}

pub fn data_dir() -> PathBuf {
    data_home().join(APP_ID)
}

pub fn cache_dir() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join(APP_ID)
}

pub fn backup_dir() -> PathBuf {
    data_dir().join("backups")
}

/// Write a file so that a crash can never leave half of it.
pub fn write_atomic(path: &Path, data: &[u8], mode: Option<Permissions>) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}-{}", uuid::Uuid::new_v4().simple()));
    let result = (|| {
        let mut f = fs::File::create_new(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        if let Some(mode) = mode {
            fs::set_permissions(&tmp, mode)?;
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?, None)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// .../common/Deadlock/game/citadel
    pub game_dir: PathBuf,
    /// Whether gameinfo.gi should load citadel/addons.
    pub mods_on: bool,
    pub show_mature: bool,
    pub one_click: bool,
    pub background_fix: bool,
    pub size: [f32; 2],
    pub maximized: bool,
    pub zoom: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            game_dir: PathBuf::new(),
            mods_on: true,
            show_mature: false,
            one_click: false,
            background_fix: false,
            size: [1180.0, 780.0],
            maximized: false,
            zoom: 1.0,
        }
    }
}

impl Settings {
    fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        // Read each field on its own, so that one bad value does not reset the others.
        let mut out = serde_json::to_value(Self::default()).unwrap_or_default();
        let saved = fs::read(Self::path()).ok().and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok());
        if let (Some(out), Some(saved)) = (out.as_object_mut(), saved.as_ref().and_then(|v| v.as_object())) {
            for (key, value) in saved {
                if let Some(old) = out.get(key).cloned() {
                    out.insert(key.clone(), value.clone());
                    if serde_json::from_value::<Self>(serde_json::Value::Object(out.clone())).is_err() {
                        out.insert(key.clone(), old);
                    }
                }
            }
        }
        let mut s: Self = serde_json::from_value(out).unwrap_or_default();
        let sane = |v: f32, lo: f32, hi: f32, other: f32| if v.is_finite() { v.clamp(lo, hi) } else { other };
        s.size = [sane(s.size[0], 420.0, 10_000.0, 1180.0), sane(s.size[1], 360.0, 10_000.0, 780.0)];
        s.zoom = sane(s.zoom, 0.5, 3.0, 1.0);
        s
    }

    pub fn save(&self) {
        if let Err(e) = write_json(&Self::path(), self) {
            log::warn!("The settings could not be saved: {e}");
        }
    }
}
