#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
output=${1:-"$root/target/packages"}
binary=${2:-}
mkdir -p "$output"
output=$(CDPATH= cd -- "$output" && pwd)
version=$(awk -F '"' '/^version[[:space:]]*=/ {print $2; exit}' "$root/Cargo.toml")

if [ -z "$binary" ]; then
    (cd "$root" && cargo build --locked --release)
    binary=${CARGO_TARGET_DIR:-"$root/target"}/release/ai-translator
fi
test -x "$binary"

staging=$(mktemp -d)
trap 'rm -rf -- "$staging"' EXIT HUP INT TERM
image="$staging/volume"
app="$image/AI Translator.app"
iconset="$staging/Translator.iconset"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$iconset"
install -m755 "$binary" "$app/Contents/MacOS/ai-translator"
sed "s/VERSION_PLACEHOLDER/$version/g" "$root/packaging/macos/Info.plist" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
for side in 16 32 128 256 512; do
    doubled=$((side * 2))
    sips -z "$side" "$side" "$root/assets/icon.png" --out "$iconset/icon_${side}x${side}.png" >/dev/null
    sips -z "$doubled" "$doubled" "$root/assets/icon.png" --out "$iconset/icon_${side}x${side}@2x.png" >/dev/null
done
iconutil --convert icns --output "$app/Contents/Resources/Translator.icns" "$iconset"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict "$app"
ln -s /Applications "$image/Applications"
hdiutil create -ov -format UDZO -volname "AI Translator" -srcfolder "$image" "$output/ai-translator-$version-macos-$(uname -m).dmg"
