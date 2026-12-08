#!/bin/bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE"
BIN=aph-data-explorer
APPIMAGE=APH_Data_Explorer-x86_64.AppImage
OUT="$HERE/dist"
TARGET="${CARGO_TARGET_DIR:-$HERE/target}"
RS=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo$RS--remap-path-prefix=$HERE=/build$RS--remap-path-prefix=$TARGET=/target"
mkdir -p "$OUT" "$TARGET"

usage() {
    echo "Usage: $(basename "$0") [binary|appimage|all]"
    echo "  binary    plain Linux executable (glibc $GLIBC or newer with cargo-zigbuild, else this machine's glibc)"
    echo "  appimage  single-file app that runs on most Linux distros and the Steam Deck"
    echo "  all       both"
}

GLIBC="${GLIBC:-2.35}"
BUILT="$TARGET/release/$BIN"

build_binary() {
    if command -v cargo-zigbuild >/dev/null; then
        cargo zigbuild --release --target "x86_64-unknown-linux-gnu.$GLIBC"
        BUILT="$TARGET/x86_64-unknown-linux-gnu/release/$BIN"
    else
        echo "cargo-zigbuild not found: building against this machine's glibc ($(ldd --version | head -1 | awk '{print $NF}'))."
        echo "Older distros and the Steam Deck need a lower floor: install cargo-zigbuild (pip install cargo-zigbuild) and run again."
        cargo build --release
    fi
    cp "$BUILT" "$OUT/$BIN-linux-x64"
    echo "-> $OUT/$BIN-linux-x64"
}

build_appimage() {
    build_binary
    local AD="$TARGET/AppDir"
    rm -rf "$AD"; mkdir -p "$AD/usr/bin"
    cp "$BUILT" "$AD/usr/bin/$BIN"
    cp "packaging/$BIN.desktop" "$AD/$BIN.desktop"
    cp "packaging/$BIN.png" "$AD/$BIN.png"
    ln -sf "usr/bin/$BIN" "$AD/AppRun"
    local tool="${APPIMAGETOOL:-}"
    [ -n "$tool" ] || tool="$(command -v appimagetool || true)"
    if [ -z "$tool" ]; then
        tool="$TARGET/appimagetool"
        [ -x "$tool" ] || { echo "downloading appimagetool..."; curl -fsSL -o "$tool" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"; chmod +x "$tool"; }
    fi
    local repro=(--mksquashfs-opt -all-time --mksquashfs-opt 0 --mksquashfs-opt -mkfs-time --mksquashfs-opt 0 --mksquashfs-opt -root-time --mksquashfs-opt 0)
    mk() {
        SOURCE_DATE_EPOCH=0 ARCH=x86_64 "$tool" --appimage-extract-and-run "$@" "$AD" "$OUT/$APPIMAGE" \
            || SOURCE_DATE_EPOCH=0 ARCH=x86_64 "$tool" "$@" "$AD" "$OUT/$APPIMAGE"
    }
    mk "${repro[@]}" || mk
    echo "-> $OUT/$APPIMAGE"
}

case "${1:-}" in
    binary) build_binary ;;
    appimage) build_appimage ;;
    all) build_appimage ;;
    *) usage ;;
esac
