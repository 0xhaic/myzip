#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]] || [[ "${1:-}" == "-h" ]] || [[ "${1:-}" == "--help" ]]; then
  echo "Usage: $0 <output_app_path>" >&2
  exit 1
fi

OUTPUT_APP="$1"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

SRC_FILE="$SCRIPT_DIR/MyZipHelper.m"
PLIST_FILE="$SCRIPT_DIR/Info.plist"
ICON_ICNS="$ROOT_DIR/assets/MyZip.icns"

for required in "$SRC_FILE" "$PLIST_FILE" "$ICON_ICNS"; do
  if [[ ! -f "$required" ]]; then
    echo "Error: required file not found: $required" >&2
    exit 1
  fi
done

plutil -lint "$PLIST_FILE" >/dev/null

CONTENTS_DIR="$OUTPUT_APP/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
BIN_PATH="$MACOS_DIR/MyZipHelper"

echo "==> Building MyZipHelper.app -> $OUTPUT_APP"
rm -rf "$OUTPUT_APP"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$PLIST_FILE" "$CONTENTS_DIR/Info.plist"
cp "$ICON_ICNS" "$RESOURCES_DIR/MyZip.icns"

clang \
  -fobjc-arc \
  -mmacosx-version-min=13.0 \
  -arch arm64 \
  -O2 \
  -Wall -Wextra -Werror \
  -framework Cocoa \
  "$SRC_FILE" \
  -o "$BIN_PATH"

chmod +x "$BIN_PATH"

plutil -lint "$CONTENTS_DIR/Info.plist" >/dev/null
SIGN_IDENTITY="${MYZIP_CODESIGN_IDENTITY:--}"
codesign --force --sign "$SIGN_IDENTITY" "$OUTPUT_APP"
codesign -v --strict "$OUTPUT_APP"

echo "==> Built & signed: $OUTPUT_APP"
