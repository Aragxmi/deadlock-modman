"""Environment for programs outside the AppImage."""

from __future__ import annotations

import os

_DROP = ("APPDIR", "APPIMAGE", "ARGV0", "OWD", "QT_PLUGIN_PATH", "QML2_IMPORT_PATH",
         "QT_QPA_PLATFORM_PLUGIN_PATH", "PYTHONHOME", "PYTHONPATH")
_THEME_WAS = "DEADBOLT_QPA_THEME_WAS"


def use_portal_dialogs() -> None:
    """Use the desktop's own file chooser. The bundle has no KDE or GTK theme."""
    os.environ[_THEME_WAS] = os.environ.get("QT_QPA_PLATFORMTHEME", "")
    os.environ["QT_QPA_PLATFORMTHEME"] = "xdgdesktopportal"


def clean_env() -> dict[str, str]:
    """The user's environment without the paths that the AppImage adds.

    A host program such as xdg-open can crash if it loads our libraries.
    """
    env = dict(os.environ)
    original = env.pop("LD_LIBRARY_PATH_ORIG", None)
    env.pop("LD_LIBRARY_PATH", None)
    if original:
        env["LD_LIBRARY_PATH"] = original
    if _THEME_WAS in env:
        env.pop("QT_QPA_PLATFORMTHEME", None)
        if theme := env.pop(_THEME_WAS):
            env["QT_QPA_PLATFORMTHEME"] = theme
    for key in [k for k in env if k in _DROP or k.startswith("_PYI") or k.startswith("_MEI")]:
        env.pop(key)
    return env
