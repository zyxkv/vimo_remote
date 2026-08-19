#!/bin/zsh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="$TARGET/release/xiaomi-vibe"
DYLIB="$TARGET/release/libvibe_voice.dylib"
APP="$HOME/Applications/遥控输入.app"
ICONSET="$ROOT/macos/AppIcon.iconset"
ICNS="$ROOT/macos/AppIcon.icns"

if [[ ! -x "$BIN" ]]; then
  echo "missing binary: $BIN" >&2
  exit 1
fi
echo "using $BIN ($(ls -l "$BIN" | awk '{print $5, $6, $7, $8}'))"

mkdir -p "$ICONSET"
SRC="$ROOT/icons/icon.png"
sips -z 16 16 "$SRC" --out "$ICONSET/icon_16x16.png" >/dev/null
sips -z 32 32 "$SRC" --out "$ICONSET/icon_16x16@2x.png" >/dev/null
sips -z 32 32 "$SRC" --out "$ICONSET/icon_32x32.png" >/dev/null
sips -z 64 64 "$SRC" --out "$ICONSET/icon_32x32@2x.png" >/dev/null
sips -z 128 128 "$SRC" --out "$ICONSET/icon_128x128.png" >/dev/null
sips -z 256 256 "$SRC" --out "$ICONSET/icon_128x128@2x.png" >/dev/null
sips -z 256 256 "$SRC" --out "$ICONSET/icon_256x256.png" >/dev/null
sips -z 512 512 "$SRC" --out "$ICONSET/icon_512x512@2x.png" >/dev/null
sips -z 512 512 "$SRC" --out "$ICONSET/icon_512x512.png" >/dev/null
sips -z 1024 1024 "$SRC" --out "$ICONSET/icon_512x512@2x.png" >/dev/null
iconutil -c icns "$ICONSET" -o "$ICNS"

rm -rf "$APP" "$HOME/Applications/青元珠.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/xiaomi-vibe"
if [[ -f "$DYLIB" ]]; then
  cp "$DYLIB" "$APP/Contents/MacOS/libvibe_voice.dylib"
fi
cp "$ROOT/macos/Info.plist" "$APP/Contents/Info.plist"
cp "$ICNS" "$APP/Contents/Resources/AppIcon.icns"
chmod +x "$APP/Contents/MacOS/xiaomi-vibe"
echo "copied $(ls -l "$APP/Contents/MacOS/xiaomi-vibe" | awk '{print $5}')"
codesign --force --deep --sign - --timestamp=none "$APP"
echo "packed $APP sign=adhoc $(ls -l "$APP/Contents/MacOS/xiaomi-vibe" | awk '{print $5}')"
