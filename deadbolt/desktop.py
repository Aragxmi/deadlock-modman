"""Work with the Linux desktop: links, menu entry, Steam, background repair."""

from __future__ import annotations

import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

from . import APP_ID, APP_NAME, DEADLOCK_APPID
from .sysenv import clean_env

SCHEME = "deadlock-mod-manager"  # the 1-Click links that GameBanana makes for Deadlock
_UNIT = f"{APP_ID}-gameinfo"


class DesktopError(Exception):
    pass


def _data_home() -> Path:
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")


def _config_home() -> Path:
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")


def command() -> list[str]:
    """How to start this app again."""
    if appimage := os.environ.get("APPIMAGE"):
        return [appimage]
    if getattr(sys, "frozen", False):
        return [sys.executable]
    return [sys.executable, "-m", "deadbolt"]


def _quote(arg: str) -> str:
    """Quote one argument for the Exec line of a .desktop file."""
    out = arg.replace("\\", "\\\\").replace('"', '\\"').replace("$", "\\$").replace("`", "\\`")
    return '"' + out.replace("\\", "\\\\").replace("%", "%%") + '"'


def _quote_unit(arg: str) -> str:
    """Quote one argument for ExecStart in a systemd unit."""
    out = arg.replace("\\", "\\\\").replace('"', '\\"').replace("$", "$$").replace("%", "%%")
    return f'"{out}"'


def _run(*args: str, timeout: int = 20) -> subprocess.CompletedProcess | None:
    try:
        return subprocess.run(args, env=clean_env(), stdin=subprocess.DEVNULL, capture_output=True,
                              text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        return None


def open_external(target: str) -> bool:
    if not (target.startswith(("https://", "http://", "steam://")) or os.path.isabs(target)):
        return False
    try:
        subprocess.Popen(["xdg-open", target], env=clean_env(), stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        return True
    except OSError:
        return False


# Steam


def play() -> bool:
    return open_external(f"steam://rungameid/{DEADLOCK_APPID}")


def launch_option() -> str:
    return f"{shlex.join(command())} --fix; %command%"


def game_running() -> bool:
    for proc in Path("/proc").glob("[0-9]*/cmdline"):
        try:
            line = proc.read_bytes().lower()
        except OSError:
            continue
        if b"win64/deadlock.exe" in line or b"win64\\deadlock.exe" in line or b"win64/project8.exe" in line:
            return True
    return False


# Menu entry and 1-Click links


def _entry() -> Path:
    return _data_home() / "applications" / f"{APP_ID}.desktop"


def _icon() -> Path:
    return _data_home() / "icons/hicolor/256x256/apps" / f"{APP_ID}.png"


def menu_entry_exists() -> bool:
    return _entry().is_file()


def write_menu_entry(one_click: bool) -> None:
    source = Path(__file__).parent / "assets" / "icon.png"
    try:
        for p in (_entry(), _icon()):
            p.parent.mkdir(parents=True, exist_ok=True)
        if source.is_file():
            shutil.copyfile(source, _icon())
        lines = [
            "[Desktop Entry]", "Type=Application", f"Name={APP_NAME}", "Comment=Manage Deadlock mods",
            "Exec=" + " ".join(_quote(a) for a in command()) + " %u", f"Icon={APP_ID}", "Terminal=false",
            "Categories=Game;Utility;", f"StartupWMClass={APP_ID}",
        ]
        if one_click:
            lines.append(f"MimeType=x-scheme-handler/{SCHEME};")
        _entry().write_text("\n".join(lines) + "\n", "utf-8")
        _entry().chmod(0o755)
    except OSError as e:
        raise DesktopError(f"The menu entry could not be written: {e.strerror}.") from e
    _run("update-desktop-database", str(_entry().parent))


def one_click_active() -> bool:
    done = _run("xdg-mime", "query", "default", f"x-scheme-handler/{SCHEME}")
    return bool(done) and done.stdout.strip() == _entry().name


def set_one_click(on: bool) -> None:
    write_menu_entry(on)
    if not on:
        _forget_scheme()
        return
    _run("xdg-mime", "default", _entry().name, f"x-scheme-handler/{SCHEME}")
    if not one_click_active():
        raise DesktopError("The desktop did not accept this app for 1-Click links.")


def _forget_scheme() -> None:
    """Remove our line from mimeapps.list, so another app can take over."""
    key = f"x-scheme-handler/{SCHEME}="
    for path in (_config_home() / "mimeapps.list", _data_home() / "applications/mimeapps.list"):
        try:
            text = path.read_text("utf-8")
        except OSError:
            continue
        kept = [ln for ln in text.splitlines() if not (ln.startswith(key) and _entry().name in ln)]
        if len(kept) != len(text.splitlines()):
            path.write_text("\n".join(kept) + "\n", "utf-8")


def remove_menu_entry() -> None:
    _forget_scheme()
    _entry().unlink(missing_ok=True)
    _icon().unlink(missing_ok=True)
    _run("update-desktop-database", str(_entry().parent))


def refresh_paths(one_click: bool, gameinfo: Path | None, background: bool) -> None:
    """Fix saved paths after the user moves the AppImage."""
    want = " ".join(_quote(a) for a in command())
    try:
        if menu_entry_exists() and f"Exec={want} %u" not in _entry().read_text("utf-8"):
            write_menu_entry(one_click)
        unit = _config_home() / f"systemd/user/{_UNIT}.service"
        run = " ".join(_quote_unit(a) for a in command())
        if background and gameinfo and (not unit.is_file() or f"ExecStart={run} --fix" not in unit.read_text("utf-8")):
            set_background_fix(True, gameinfo)
    except (OSError, DesktopError):
        pass


# Background repair with a systemd user unit


def background_supported() -> bool:
    done = _run("systemctl", "--user", "show-environment")
    return bool(done) and done.returncode == 0


def set_background_fix(on: bool, gameinfo: Path | None) -> None:
    """Run "--fix" each time gameinfo.gi changes, also when the app is closed."""
    folder = _config_home() / "systemd/user"
    path_unit, service = folder / f"{_UNIT}.path", folder / f"{_UNIT}.service"
    if not on:
        _run("systemctl", "--user", "disable", "--now", path_unit.name)
        path_unit.unlink(missing_ok=True)
        service.unlink(missing_ok=True)
        _run("systemctl", "--user", "daemon-reload")
        return
    if gameinfo is None:
        raise DesktopError("Choose the Deadlock folder first.")
    if not background_supported():
        raise DesktopError("This desktop session does not use systemd, so background repair is not available.")
    folder.mkdir(parents=True, exist_ok=True)
    watched = str(gameinfo).replace("%", "%%")
    path_unit.write_text(
        "[Unit]\nDescription=Watch Deadlock gameinfo.gi for Deadbolt\n\n"
        f"[Path]\nPathChanged={watched}\n\n[Install]\nWantedBy=default.target\n", "utf-8")
    service.write_text(
        "[Unit]\nDescription=Update Deadlock gameinfo.gi with Deadbolt\nStartLimitIntervalSec=60\nStartLimitBurst=10\n\n"
        "[Service]\nType=oneshot\nExecStart=" + " ".join(_quote_unit(a) for a in command()) + " --fix\n", "utf-8")
    _run("systemctl", "--user", "daemon-reload")
    done = _run("systemctl", "--user", "enable", "--now", path_unit.name)
    if not done or done.returncode:
        raise DesktopError("systemd did not start the background repair. "
                           + ((done.stderr.strip().splitlines() or [""])[-1] if done else ""))
