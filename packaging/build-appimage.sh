#!/usr/bin/env bash
# Builds bad-blood-engine-<version>-x86_64.AppImage in build/.
# No original game files are included; players bring their own DOS files.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -z "${VERSION:-}" ]; then
    VERSION=$(git describe --tags --always --dirty 2>/dev/null || echo 0.1.0-alpha.1)
fi
TARGET_DIR=${CARGO_TARGET_DIR:-target}
cargo build --release --locked -p bb

APPDIR=build/AppDir
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/doc/bad-blood-engine"
cp "$TARGET_DIR/release/bb" "$APPDIR/usr/bin/bb"
cp LICENSE README.md docs/FORMATS.md docs/ROADMAP.md "$APPDIR/usr/share/doc/bad-blood-engine/"
printf 'Version: %s\nSource: %s\n' "$VERSION" "$(git rev-parse HEAD)" > "$APPDIR/usr/share/doc/bad-blood-engine/BUILD-INFO.txt"

LINUXDEPLOY=${LINUXDEPLOY:-build/linuxdeploy-x86_64.AppImage}
if [ ! -x "$LINUXDEPLOY" ]; then
    echo "Place linuxdeploy-x86_64.AppImage at $LINUXDEPLOY (or set LINUXDEPLOY=...)" >&2
    exit 1
fi
OUTPUT="build/bad-blood-engine-${VERSION}-x86_64.AppImage"
ARCH=x86_64 "$LINUXDEPLOY" --appdir "$APPDIR" --desktop-file packaging/bad-blood-engine.desktop --output appimage
mv bad-blood-engine*.AppImage "$OUTPUT" 2>/dev/null || true
echo "Built $OUTPUT"
