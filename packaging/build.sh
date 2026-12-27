#!/bin/sh
# Build Deadbolt-x86_64.AppImage in a new temporary folder.
#   PYTHON        Python with PySide6-Essentials, requests, certifi and pyinstaller
#   APPIMAGETOOL  appimagetool from https://github.com/AppImage/appimagetool
#   RUNTIME       type2 runtime from https://github.com/AppImage/type2-runtime (optional)
# Put the static Linux 7zzs from https://www.7-zip.org in packaging/bin/.
set -eu
cd "$(dirname "$0")/.."
: "${PYTHON:=python3}" "${APPIMAGETOOL:=appimagetool}"
work="$(mktemp -d)"
"$PYTHON" -m PyInstaller --log-level WARN --distpath "$work/dist" --workpath "$work/build" packaging/deadbolt.spec
mkdir -p "$work/AppDir/usr/lib"
cp -r "$work/dist/deadbolt" "$work/AppDir/usr/lib/"
install -m 755 packaging/AppRun "$work/AppDir/AppRun"
cp packaging/deadbolt.desktop "$work/AppDir/"
cp deadbolt/assets/icon.png "$work/AppDir/deadbolt.png"
cp deadbolt/assets/icon.png "$work/AppDir/.DirIcon"
ARCH=x86_64 "$APPIMAGETOOL" --no-appstream ${RUNTIME:+--runtime-file "$RUNTIME"} "$work/AppDir" Deadbolt-x86_64.AppImage
echo "Build folder: $work"
