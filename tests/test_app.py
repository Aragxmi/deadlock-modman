"""Checks of the description cleaner and of the environment for host programs."""
import pytest
from deadbolt import sysenv
from deadbolt.archive import seven_zip


def test_host_programs_get_the_users_environment(monkeypatch):
    for k, v in {"LD_LIBRARY_PATH": "/mnt/app", "LD_LIBRARY_PATH_ORIG": "/steam/lib", "APPDIR": "/x", "APPIMAGE": "/y",
                 "QT_QPA_PLATFORMTHEME": "qt6ct", "KEEP": "1"}.items():
        monkeypatch.setenv(k, v)
    sysenv.use_portal_dialogs()
    env = sysenv.clean_env()
    assert env["LD_LIBRARY_PATH"] == "/steam/lib" and env["QT_QPA_PLATFORMTHEME"] == "qt6ct" and env["KEEP"] == "1"
    assert not {"APPDIR", "APPIMAGE", "LD_LIBRARY_PATH_ORIG", "DEADBOLT_QPA_THEME_WAS"} & env.keys()
    monkeypatch.delenv("DEADBOLT_QPA_THEME_WAS")


def test_description_is_cleaned():
    pytest.importorskip("PySide6")
    from deadbolt.ui.browse import safe_html
    out = safe_html('<b onclick="x()">Hi</b><script>bad()</script><img src=x onerror=bad()><a href="javascript:bad()">a</a>'
                    '<a class="z" href="https://gamebanana.com/mods/1?a=1&amp;b=2">b</a><iframe src="//e"></iframe><!-- c -->')
    assert out == '<b>Hi</b><a>a</a><a href="https://gamebanana.com/mods/1?a=1&amp;b=2">b</a>'


def test_bundled_7zip_is_used():
    assert seven_zip().endswith("packaging/bin/7zzs")


def test_every_module_imports():
    pytest.importorskip("PySide6")
    import importlib
    import pkgutil
    import deadbolt
    for m in pkgutil.walk_packages(deadbolt.__path__, "deadbolt."):
        if not m.name.endswith("__main__"):
            importlib.import_module(m.name)
