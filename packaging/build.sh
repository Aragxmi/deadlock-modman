#!/bin/sh
# Build Deadbolt-x86_64.AppImage in a new temporary folder.
#   APPIMAGETOOL  appimagetool from https://github.com/AppImage/appimagetool
#   RUNTIME       type2 runtime from https://github.com/AppImage/type2-runtime (optional)
# With cargo-zigbuild, the app also runs on older systems (glibc 2.31 and newer).
# Put the static Linux 7zzs from https://www.7-zip.org in packaging/bin/.
set -eu
cd "$(dirname "$0")/.."
: "${APPIMAGETOOL:=appimagetool}"
triple=x86_64-unknown-linux-gnu
if command -v cargo-zigbuild >/dev/null; then
  cargo zigbuild --release --bin deadbolt --target "$triple.2.31"
else
  cargo build --release --bin deadbolt --target "$triple"
fi
work="$(mktemp -d)"
app="$work/AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/licenses/deadbolt"
install -m 755 "target/$triple/release/deadbolt" packaging/bin/7zzs "$app/usr/bin/"
ln -s usr/bin/deadbolt "$app/AppRun"
cp packaging/deadbolt.desktop "$app/"
cp assets/icon.png "$app/deadbolt.png"
cp assets/icon.png "$app/.DirIcon"
cp LICENSE packaging/licenses/* "$app/usr/share/licenses/deadbolt/"
python3 packaging/crate_licenses.py > "$app/usr/share/licenses/deadbolt/rust-crates.txt"
ARCH=x86_64 "$APPIMAGETOOL" --no-appstream ${RUNTIME:+--runtime-file "$RUNTIME"} "$app" Deadbolt-x86_64.AppImage
echo "Build folder: $work"
