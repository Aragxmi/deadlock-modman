# PyInstaller recipe. Run it through build.sh.
import os
import re
import subprocess

root = os.path.dirname(SPECPATH)

a = Analysis(
    [os.path.join(SPECPATH, "entry.py")],
    pathex=[root],
    datas=[(os.path.join(root, "deadbolt", "assets"), "deadbolt/assets"),
           (os.path.join(SPECPATH, "licenses"), "licenses"),
           (os.path.join(root, "LICENSE"), "licenses/Deadbolt")],
    binaries=[(os.path.join(SPECPATH, "bin", "7zzs"), "bin")],
    hiddenimports=["PySide6.QtSvg"],
    excludes=["tkinter", "PIL", "numpy", "unittest", "pydoc", "test", "PySide6.QtQml", "PySide6.QtQuick",
              "PySide6.QtOpenGL", "PySide6.QtOpenGLWidgets", "ensurepip", "idlelib", "setuptools", "pkg_resources", "_pytest", "pytest"],
    noarchive=False,
)

# These come from the computer that runs the app. An old copy in the bundle can
# stop the system's graphics driver, fonts or Wayland session from working.
HOST = re.compile(r"^lib(stdc\+\+|gcc_s|GL|EGL|GLX|GLdispatch|OpenGL|drm|gbm|wayland-[a-z]+|X11|X11-xcb|xcb|fontconfig|"
                  r"freetype|expat|z|uuid|com_err|harfbuzz|fribidi|asound|usb-1\.0|p11-kit|"
                  r"glib-2\.0|gthread-2\.0|pcre2-8|xkbcommon|xkbcommon-x11)\.so")
# Parts of Qt that this app never loads.
UNUSED = re.compile(r"Qt6?(Qml|Quick|OpenGL|Pdf|VirtualKeyboard|Eglfs|EglFS|WebView|ShaderTools|Labs|Test|Sql|Designer|Help)|"
                    r"plugins/(egldeviceintegrations|generic|platforminputcontexts/libqtvirtualkeyboard|qmltooling|"
                    r"platforms/libq(eglfs|linuxfb|minimal|minimalegl|vnc|vkkhrdisplay)|networkinformation|sqldrivers|"
                    r"platformthemes/libqgtk3|xcbglintegrations|wayland-graphics-integration-client)|"
                    r"translations/")


# ldd also lists libraries that the build computer loads into every program.
try:
    with open("/etc/ld.so.preload") as f:
        PRELOADED = set(f.read().split())
except OSError:
    PRELOADED = set()


def keep(entry):
    name, base = entry[0], os.path.basename(entry[0])
    return not HOST.match(base) and not UNUSED.search(name) and entry[1] not in PRELOADED


def needs(path):
    out = subprocess.run(["readelf", "-d", path], capture_output=True, text=True).stdout
    return set(re.findall(r"\(NEEDED\).*\[(.+?)\]", out))


def used_only(entries):
    """Drop shared libraries that nothing in the bundle needs any more, such as GTK."""
    wanted = {e[0]: needs(e[1]) for e in entries}
    while True:
        needed = set().union(*wanted.values())
        spare = {name for name in wanted if re.match(r"lib.+\.so[.\d]*$", os.path.basename(name))
                 and "plugins/" not in name and "libpython" not in name and os.path.basename(name) not in needed}
        if not spare:
            return [e for e in entries if e[0] in wanted]
        for name in spare:
            del wanted[name]


a.binaries = used_only([b for b in a.binaries if keep(b)])
a.datas = [d for d in a.datas if keep(d)]

exe = EXE(PYZ(a.pure), a.scripts, [], exclude_binaries=True, name="deadbolt", console=True, strip=False, upx=False)
COLLECT(exe, a.binaries, a.datas, name="deadbolt", strip=False, upx=False)
