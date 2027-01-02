#!/usr/bin/env bash
# Builds bad-blood-engine-<version>-x86_64.AppImage (Linux x86_64).
# No original game files are included; players bring their own DOS files.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=${VERSION:-$(git describe --tags --always --dirty 2>/dev/null || echo 0.1.0-alpha.1)}
TARGET_DIR=${CARGO_TARGET_DIR:-target}
OUTPUT_DIR=${OUTPUT_DIR:-build}
CARGO=${CARGO:-cargo}

"$CARGO" build --release --locked -p bb

mkdir -p "$OUTPUT_DIR" build
APPDIR=build/AppDir
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/doc/bad-blood-engine"

cp "$TARGET_DIR/release/bb" "$APPDIR/usr/bin/bb"
cp LICENSE README.md THIRD_PARTY.md docs/FORMATS.md docs/ROADMAP.md "$APPDIR/usr/share/doc/bad-blood-engine/"
printf 'Version: %s\nSource: %s\n' "$VERSION" "$(git rev-parse HEAD 2>/dev/null || echo unknown)" > "$APPDIR/usr/share/doc/bad-blood-engine/BUILD-INFO.txt"
cp packaging/bad-blood-engine.desktop "$APPDIR/bad-blood-engine.desktop"
cp packaging/bad-blood-engine.png "$APPDIR/bad-blood-engine.png"


# Bundle a freely redistributable General MIDI SoundFont (Public Domain sf_GMbank.sf2 from Csound)
# inside the AppImage so --music-device gm works out of the box without committing any .sf2 to git.
mkdir -p "$APPDIR/usr/share/bad-blood-engine/soundfonts"
SF2_SRC=""
if [ -f /usr/share/sounds/sf2/sf_GMbank.sf2 ]; then
    SF2_SRC=/usr/share/sounds/sf2/sf_GMbank.sf2
elif [ -f build/sf_GMbank.sf2 ]; then
    SF2_SRC=build/sf_GMbank.sf2
else
    echo "Fetching Public Domain General MIDI SoundFont (sf_GMbank.sf2 from Csound)..."
    curl -fsSL "https://raw.githubusercontent.com/csound/csound/develop/samples/sf_GMbank.sf2" -o build/sf_GMbank.sf2
    SF2_SRC=build/sf_GMbank.sf2
fi
cp -L "$SF2_SRC" "$APPDIR/usr/share/bad-blood-engine/soundfonts/sf_GMbank.sf2"
cat > "$APPDIR/usr/share/doc/bad-blood-engine/SOUNDFONT-LICENSE.txt" <<'SFEOF'
Bundled General MIDI SoundFont: sf_GMbank.sf2
Source: Csound (https://github.com/csound/csound/blob/develop/samples/sf_GMbank.sf2)
        Debian/Ubuntu package: csound-soundfont
License: Public Domain
"The file has Public Domain in its license field." (Debian csound-soundfont copyright)

Freely redistributable with GPL-3.0-or-later software.
SFEOF
# Bundle libSDL2 so the AppImage runs on systems without libsdl2 installed.
SDL2_SO=$(ldd "$TARGET_DIR/release/bb" | awk '/libSDL2-2\.0\.so/ { print $3; exit }')
if [ -n "$SDL2_SO" ] && [ -f "$SDL2_SO" ]; then
    cp -L "$SDL2_SO" "$APPDIR/usr/lib/"
fi

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/bb" "$@"
EOF
chmod +x "$APPDIR/AppRun"

# Safety net: refuse to package anything that looks like original game data.
bad=$(find "$APPDIR" -type f \( -iname '*.exe' -o -iname '*.com' -o -iname '*.bin' -o -iname '*.shp' \
    -o -iname '*.vga' -o -iname '*.pal' -o -iname '*.mid' -o -iname '*.tag' -o -iname '*.con' \
    -o -iname '*.set' -o -iname '*.dat' -o -iname '*.nfo' -o -iname '*.bat' -o -iname 'CONFIG.BB' \
    -o -iname '*.c[0-9][0-9]' -o -iname '*.0[0-9][0-9]' \) -print)
if [ -n "$bad" ]; then
    echo "refusing to package game data:" >&2
    echo "$bad" >&2
    exit 1
fi

OUTPUT="$OUTPUT_DIR/bad-blood-engine-${VERSION}-x86_64.AppImage"
export APPIMAGE_EXTRACT_AND_RUN=1

APPIMAGETOOL=${APPIMAGETOOL:-}
if [ -z "$APPIMAGETOOL" ]; then
    for cand in /workspace/tools/appimagetool build/appimagetool-x86_64.AppImage "$(command -v appimagetool 2>/dev/null || true)"; do
        if [ -n "$cand" ] && [ -x "$cand" ]; then
            APPIMAGETOOL="$cand"
            break
        fi
    done
fi

if [ -n "$APPIMAGETOOL" ] && [ -x "$APPIMAGETOOL" ]; then
    ARCH=x86_64 "$APPIMAGETOOL" "$APPDIR" "$OUTPUT"
else
    LINUXDEPLOY=${LINUXDEPLOY:-build/linuxdeploy-x86_64.AppImage}
    if [ ! -x "$LINUXDEPLOY" ]; then
        echo "Install appimagetool (or set APPIMAGETOOL=...) or place linuxdeploy at $LINUXDEPLOY" >&2
        exit 1
    fi
    ARCH=x86_64 "$LINUXDEPLOY" --appdir "$APPDIR" --desktop-file packaging/bad-blood-engine.desktop --icon-file packaging/bad-blood-engine.png --output appimage
    mv bad-blood-engine*.AppImage "$OUTPUT" 2>/dev/null || true
fi

chmod +x "$OUTPUT"
echo "Built $OUTPUT"
