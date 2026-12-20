#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]] || [[ "${1:-}" == "-h" ]] || [[ "${1:-}" == "--help" ]]; then
  echo "Usage: $0 <output_appex_path>" >&2
  exit 1
fi

OUTPUT_APPEX="$1"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

SRC_FILE="$SCRIPT_DIR/MyZipFinderSync.m"
PLIST_FILE="$SCRIPT_DIR/Info.plist"
ENTITLEMENTS_FILE="$SCRIPT_DIR/MyZipFinderSync.entitlements"
ICON_PNG="$ROOT_DIR/assets/app-icon-1024.png"
ICON_ICNS="$ROOT_DIR/assets/MyZip.icns"

for required in "$SRC_FILE" "$PLIST_FILE" "$ENTITLEMENTS_FILE" "$ICON_PNG"; do
  if [[ ! -f "$required" ]]; then
    echo "Error: required file not found: $required" >&2
    exit 1
  fi
done

plutil -lint "$PLIST_FILE" >/dev/null
plutil -lint "$ENTITLEMENTS_FILE" >/dev/null

CONTENTS_DIR="$OUTPUT_APPEX/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
BIN_PATH="$MACOS_DIR/MyZipFinderSync"

echo "==> Building MyZipFinderSync.appex -> $OUTPUT_APPEX"
rm -rf "$OUTPUT_APPEX"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$PLIST_FILE" "$CONTENTS_DIR/Info.plist"

# Generate crisp 16x16 (@1x) / 32x32 (@2x) menu icons and 20x20 (@1x) / 40x40 (@2x)
# toolbar icons from the app icon. Trim outer macOS app-icon grid margin (squircle sits
# at 100..924 inside 1024x1024) by center-cropping to 856x856 (84..940) so the icons
# match peer Finder icons in size.
TMP_CROPPED_ICON="$(mktemp "${TMPDIR:-/tmp}/myzip-menu-icon.XXXXXX.png")"
trap 'rm -f "$TMP_CROPPED_ICON"' EXIT

sips -s format png -c 856 856 "$ICON_PNG" --out "$TMP_CROPPED_ICON" >/dev/null
sips -s format png -z 16 16 "$TMP_CROPPED_ICON" --out "$RESOURCES_DIR/MyZipMenuIcon.png" >/dev/null
sips -s format png -z 32 32 "$TMP_CROPPED_ICON" --out "$RESOURCES_DIR/MyZipMenuIcon@2x.png" >/dev/null
sips -s format png -z 20 20 "$TMP_CROPPED_ICON" --out "$RESOURCES_DIR/MyZipToolbarIcon.png" >/dev/null
sips -s format png -z 40 40 "$TMP_CROPPED_ICON" --out "$RESOURCES_DIR/MyZipToolbarIcon@2x.png" >/dev/null

# Verify generated menu and toolbar icons preserve full alpha channel and transparent corners (alpha == 0)
for icon_spec in \
  "MyZipMenuIcon.png:16" \
  "MyZipMenuIcon@2x.png:32" \
  "MyZipToolbarIcon.png:20" \
  "MyZipToolbarIcon@2x.png:40"; do
  icon_name="${icon_spec%%:*}"
  expected_size="${icon_spec##*:}"
  icon_path="$RESOURCES_DIR/$icon_name"
  has_alpha="$(sips -g hasAlpha "$icon_path" | awk '/hasAlpha:/ {print $2}')"
  if [[ "$has_alpha" != "yes" ]]; then
    echo "Error: $icon_path is missing alpha channel (hasAlpha=$has_alpha)" >&2
    exit 1
  fi
  python3 - "$icon_path" "$expected_size" << 'PYEOF'
import struct, sys, zlib

path, expected = sys.argv[1], int(sys.argv[2])
data = open(path, "rb").read()
assert data[:8] == b"\x89PNG\r\n\x1a\n", f"{path}: not a PNG"

pos = 8
w = h = bit_depth = color_type = None
idat = bytearray()
while pos < len(data):
    length, ctype = struct.unpack(">I4s", data[pos:pos+8])
    chunk = data[pos+8:pos+8+length]
    pos += 12 + length
    if ctype == b"IHDR":
        w, h, bit_depth, color_type, _, _, _ = struct.unpack(">IIBBBBB", chunk)
    elif ctype == b"IDAT":
        idat.extend(chunk)
    elif ctype == b"IEND":
        break

assert (w, h) == (expected, expected), f"{path}: expected {expected}x{expected}, got {w}x{h}"
assert bit_depth == 8 and color_type == 6, f"{path}: expected 8-bit RGBA (color_type=6), got depth={bit_depth} type={color_type}"

raw = zlib.decompress(bytes(idat))
bpp = 4
stride = w * bpp
rows = []
idx = 0
for y in range(h):
    ftype = raw[idx]
    idx += 1
    row = bytearray(raw[idx:idx+stride])
    idx += stride
    prev = rows[-1] if rows else bytearray(stride)
    if ftype == 1:
        for i in range(bpp, stride):
            row[i] = (row[i] + row[i - bpp]) & 0xFF
    elif ftype == 2:
        for i in range(stride):
            row[i] = (row[i] + prev[i]) & 0xFF
    elif ftype == 3:
        for i in range(stride):
            left = row[i - bpp] if i >= bpp else 0
            row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
    elif ftype == 4:
        for i in range(stride):
            a = row[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            p = a + b - c
            pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
            row[i] = (row[i] + pr) & 0xFF
    elif ftype != 0:
        raise AssertionError(f"{path}: unsupported PNG filter {ftype}")
    rows.append(row)

corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)]
for cx, cy in corners:
    r, g, b, a = rows[cy][cx*4:(cx+1)*4]
    assert a == 0, f"{path}: corner ({cx},{cy}) not transparent: rgba=({r},{g},{b},{a})"
PYEOF
done

# Copy .icns so System Settings -> Extensions displays the MyZip icon
if [[ -f "$ICON_ICNS" ]]; then
  cp "$ICON_ICNS" "$RESOURCES_DIR/MyZip.icns"
fi

# Compile native arm64 Finder Sync app extension
clang \
  -fobjc-arc \
  -fapplication-extension \
  -mmacosx-version-min=13.0 \
  -arch arm64 \
  -O2 \
  -Wall -Wextra -Werror \
  -framework Cocoa \
  -framework FinderSync \
  -e _NSExtensionMain \
  "$SRC_FILE" \
  -o "$BIN_PATH"

chmod +x "$BIN_PATH"

# Validate assembled Info.plist and code-sign extension with sandbox entitlements
plutil -lint "$CONTENTS_DIR/Info.plist" >/dev/null
SIGN_IDENTITY="${MYZIP_CODESIGN_IDENTITY:--}"
codesign --force --sign "$SIGN_IDENTITY" --entitlements "$ENTITLEMENTS_FILE" "$OUTPUT_APPEX"
codesign -v --strict "$OUTPUT_APPEX"

echo "==> Built & signed: $OUTPUT_APPEX"
