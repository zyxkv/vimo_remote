#!/bin/zsh
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
APP="$ROOT/build/XiaomiVibeVoice.app"
BIN="$APP/Contents/MacOS"
mkdir -p "$BIN"
cp "$ROOT/xiaomi_vibe/voice/Info.plist" "$APP/Contents/Info.plist"
xcrun swiftc -O \
  -framework CoreBluetooth \
  -framework Speech \
  -framework Foundation \
  -o "$BIN/XiaomiVibeVoice" \
  "$ROOT/xiaomi_vibe/voice/XiaomiVibeVoice.swift"
codesign --force --sign - "$APP" >/dev/null
echo "built $BIN/XiaomiVibeVoice"
