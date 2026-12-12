#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
output=${1:-"$root/target/packages"}
binary=${2:-}
mkdir -p "$output"
output=$(CDPATH= cd -- "$output" && pwd)
version=$(awk -F '"' '/^version[[:space:]]*=/ {print $2; exit}' "$root/Cargo.toml")
architecture=$(dpkg --print-architecture)

if [ -z "$binary" ]; then
    (cd "$root" && cargo build --locked --release)
    binary=${CARGO_TARGET_DIR:-"$root/target"}/release/ai-translator
fi
test -x "$binary"
glibc=$(readelf --version-info "$binary" | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' | sed 's/GLIBC_//' | sort -Vu | tail -n 1)
test -n "$glibc"

staging=$(mktemp -d)
trap 'rm -rf -- "$staging"' EXIT HUP INT TERM
install -Dm755 "$binary" "$staging/usr/bin/ai-translator"
install -Dm644 "$root/packaging/linux/io.aitranslator.desktop.desktop" "$staging/usr/share/applications/io.aitranslator.desktop.desktop"
install -Dm644 "$root/assets/icon.png" "$staging/usr/share/icons/hicolor/256x256/apps/io.aitranslator.desktop.png"
mkdir -p "$staging/DEBIAN"
cat > "$staging/DEBIAN/control" <<EOF
Package: ai-translator
Version: $version
Architecture: $architecture
Section: utils
Priority: optional
Maintainer: AI Translator
Depends: libc6 (>= $glibc), libgcc-s1, libfontconfig1, libwayland-client0, libxcb1, libxkbcommon0, libxkbcommon-x11-0
Recommends: libvulkan1, libegl1
Description: Desktop AI translator
 Translate text with a configurable language model from a reusable desktop window.
EOF
dpkg-deb --root-owner-group --build "$staging" "$output/ai-translator-$version-linux-$architecture.deb"
