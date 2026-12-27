//! Work with the Linux desktop: links, menu entry, Steam, background repair.

use crate::config::{config_home, data_home, write_atomic};
use crate::{APP_ID, APP_NAME, DEADLOCK_APPID, Result, err, io_reason};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// The 1-Click links that GameBanana makes for Deadlock.
pub const SCHEME: &str = "deadlock-mod-manager";
const ICON: &[u8] = include_bytes!("../assets/icon.png");

/// Remove what the AppImage adds to the environment, for programs outside it.
pub fn clean_env(cmd: &mut Command) {
    for key in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        cmd.env_remove(key);
    }
}

/// How to start this app again.
pub fn command() -> PathBuf {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| APP_ID.into())
}

/// Run a short command. A command that hangs is stopped after 15 seconds.
fn run(program: &str, args: &[&str]) -> Option<Output> {
    let mut cmd = Command::new(program);
    clean_env(&mut cmd);
    let mut child = cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > Duration::from_secs(15) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    child.wait_with_output().ok()
}

/// Open a web page, a Steam link or a folder with the desktop's own program.
pub fn open_external(target: &str) -> bool {
    if !["https://", "http://", "steam://", "/"].iter().any(|p| target.starts_with(p)) {
        return false;
    }
    let mut cmd = Command::new("xdg-open");
    clean_env(&mut cmd);
    match cmd.arg(target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut child) => {
            // Wait for it on another thread, so that it does not stay as a zombie process.
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

// Steam

pub fn play() -> bool {
    open_external(&format!("steam://rungameid/{DEADLOCK_APPID}"))
}

pub fn launch_option() -> String {
    let path = command().to_string_lossy().into_owned();
    let plain = path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-+@:,".contains(&b));
    let path = if plain { path } else { format!("'{}'", path.replace('\'', "'\\''")) };
    format!("{path} --fix; %command%")
}

pub fn game_running() -> bool {
    fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        e.file_name().as_encoded_bytes().first().is_some_and(u8::is_ascii_digit)
            && fs::read(e.path().join("cmdline")).is_ok_and(|raw| {
                let line = String::from_utf8_lossy(&raw).to_lowercase().replace('\\', "/");
                line.contains("win64/deadlock.exe") || line.contains("win64/project8.exe")
            })
    })
}

// Menu entry and 1-Click links

fn entry() -> PathBuf {
    data_home().join(format!("applications/{APP_ID}.desktop"))
}

fn icon() -> PathBuf {
    data_home().join(format!("icons/hicolor/256x256/apps/{APP_ID}.png"))
}

/// Quote one argument for the Exec line of a .desktop file.
fn quote_entry(arg: &Path) -> String {
    let mut out = String::new();
    for c in arg.to_string_lossy().chars() {
        match c {
            '\\' => out.push_str("\\\\\\\\"),
            '"' | '$' | '`' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    format!("\"{out}\"")
}

/// Quote one argument for ExecStart in a systemd unit.
fn quote_unit(arg: &Path) -> String {
    let arg = arg.to_string_lossy();
    format!("\"{}\"", arg.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "$$").replace('%', "%%"))
}

pub fn menu_entry_exists() -> bool {
    entry().is_file()
}

pub fn write_menu_entry(one_click: bool) -> Result<()> {
    let mut text = format!(
        "[Desktop Entry]\nType=Application\nName={APP_NAME}\nComment=Manage Deadlock mods\nExec={} %u\nIcon={APP_ID}\n\
         Terminal=false\nCategories=Game;Utility;\nStartupWMClass={APP_ID}\n",
        quote_entry(&command())
    );
    if one_click {
        text += &format!("MimeType=x-scheme-handler/{SCHEME};\n");
    }
    write_atomic(&icon(), ICON, None)
        .and_then(|()| write_atomic(&entry(), text.as_bytes(), Some(Permissions::from_mode(0o755))))
        .map_err(|e| err!("The menu entry could not be written: {}.", io_reason(&e)))?;
    refresh_database();
    Ok(())
}

fn refresh_database() {
    if let Some(dir) = entry().parent().and_then(Path::to_str) {
        run("update-desktop-database", &[dir]);
    }
}

pub fn one_click_active() -> bool {
    let key = format!("x-scheme-handler/{SCHEME}");
    run("xdg-mime", &["query", "default", &key])
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == format!("{APP_ID}.desktop"))
}

pub fn set_one_click(on: bool) -> Result<()> {
    write_menu_entry(on)?;
    if !on {
        forget_scheme();
        return Ok(());
    }
    run("xdg-mime", &["default", &format!("{APP_ID}.desktop"), &format!("x-scheme-handler/{SCHEME}")]);
    if one_click_active() { Ok(()) } else { Err(err!("The desktop did not accept this app for 1-Click links.")) }
}

/// Remove our line from mimeapps.list, so that another app can take over.
fn forget_scheme() {
    let key = format!("x-scheme-handler/{SCHEME}=");
    for path in [config_home().join("mimeapps.list"), data_home().join("applications/mimeapps.list")] {
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let ours = |l: &str| l.starts_with(&key) && l.contains(&format!("{APP_ID}.desktop"));
        if text.lines().any(ours) {
            let kept: String = text.lines().filter(|l| !ours(l)).flat_map(|l| [l, "\n"]).collect();
            if let Err(e) = write_atomic(&path, kept.as_bytes(), None) {
                log::warn!("{}: {e}", path.display());
            }
        }
    }
}

pub fn remove_menu_entry() {
    forget_scheme();
    let _ = fs::remove_file(entry());
    let _ = fs::remove_file(icon());
    refresh_database();
}

/// Fix saved paths after the user moves the AppImage.
pub fn refresh_paths(one_click: bool, background: bool, gameinfo: Option<&Path>) {
    let text = |p: PathBuf| fs::read_to_string(p).unwrap_or_default();
    if menu_entry_exists() && !text(entry()).contains(&format!("Exec={} %u\n", quote_entry(&command()))) {
        let _ = write_menu_entry(one_click);
    }
    if let (true, Some(gi)) = (background, gameinfo) {
        let service = text(units().1).contains(&format!("ExecStart={} --fix\n", quote_unit(&command())));
        let watch = text(units().0).contains(&format!("PathChanged={}\n", watched(gi)));
        if (!service || !watch)
            && let Err(e) = set_background_fix(true, Some(gi)) {
                log::warn!("{e}");
            }
    }
}

// Background repair with a systemd user unit

fn units() -> (PathBuf, PathBuf) {
    let dir = config_home().join("systemd/user");
    (dir.join(format!("{APP_ID}-gameinfo.path")), dir.join(format!("{APP_ID}-gameinfo.service")))
}

fn watched(gameinfo: &Path) -> String {
    gameinfo.to_string_lossy().replace('%', "%%")
}

/// Run "--fix" each time gameinfo.gi changes, also when the app is closed.
pub fn set_background_fix(on: bool, gameinfo: Option<&Path>) -> Result<()> {
    let (path_unit, service) = units();
    let name = format!("{APP_ID}-gameinfo.path");
    if !on {
        run("systemctl", &["--user", "disable", "--now", &name]);
        let _ = fs::remove_file(path_unit);
        let _ = fs::remove_file(service);
        run("systemctl", &["--user", "daemon-reload"]);
        return Ok(());
    }
    let gameinfo = gameinfo.ok_or_else(|| err!("Choose the Deadlock folder first."))?;
    if !run("systemctl", &["--user", "show-environment"]).is_some_and(|o| o.status.success()) {
        return Err(err!("This desktop session does not use systemd, so background repair is not available."));
    }
    let watch = format!(
        "[Unit]\nDescription=Watch Deadlock gameinfo.gi for {APP_NAME}\n\n[Path]\nPathChanged={}\n\n[Install]\nWantedBy=default.target\n",
        watched(gameinfo)
    );
    let fix = format!(
        "[Unit]\nDescription=Update Deadlock gameinfo.gi with {APP_NAME}\nStartLimitIntervalSec=60\nStartLimitBurst=10\n\n\
         [Service]\nType=oneshot\nExecStart={} --fix\n",
        quote_unit(&command())
    );
    write_atomic(&path_unit, watch.as_bytes(), None)
        .and_then(|()| write_atomic(&service, fix.as_bytes(), None))
        .map_err(|e| err!("The systemd files could not be written: {}.", io_reason(&e)))?;
    run("systemctl", &["--user", "daemon-reload"]);
    match run("systemctl", &["--user", "enable", "--now", &name]) {
        Some(o) if o.status.success() => Ok(()),
        o => {
            let why = o.map(|o| String::from_utf8_lossy(&o.stderr).trim().to_owned()).unwrap_or_default();
            Err(err!("systemd did not start the background repair. {}", why.lines().last().unwrap_or_default()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        let p = Path::new("/home/ko ko/100% \"a\"$b.AppImage");
        assert_eq!(quote_entry(p), r#""/home/ko ko/100%% \\"a\\"\\$b.AppImage""#);
        assert_eq!(quote_unit(p), r#""/home/ko ko/100%% \"a\"$$b.AppImage""#);
    }

    #[test]
    fn only_safe_targets_open() {
        assert!(!open_external("javascript:alert(1)"));
        assert!(!open_external("file:///etc/passwd"));
        assert!(!open_external("-h"));
    }
}
