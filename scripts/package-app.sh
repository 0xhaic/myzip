#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="release"

for arg in "$@"; do
  case "$arg" in
    --debug)
      PROFILE="debug"
      ;;
    --release)
      PROFILE="release"
      ;;
    -h|--help)
      echo "Usage: $0 [--release | --debug]"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

echo "==> Building myzip-app (${PROFILE})..."
if [[ "$PROFILE" == "release" ]]; then
  cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml" -p myzip-app
  BIN_PATH="$ROOT_DIR/target/release/myzip-app"
  OUT_DIR="$ROOT_DIR/target/release"
else
  cargo build --manifest-path "$ROOT_DIR/Cargo.toml" -p myzip-app
  BIN_PATH="$ROOT_DIR/target/debug/myzip-app"
  OUT_DIR="$ROOT_DIR/target/debug"
fi

if [[ ! -x "$BIN_PATH" ]]; then
  echo "Error: compiled binary not found at $BIN_PATH" >&2
  exit 1
fi

# Verify Apple CoreText / font-kit is linked so text glyphs can never silently disappear
if command -v otool >/dev/null; then
  if ! otool -L "$BIN_PATH" | grep -q "CoreText.framework"; then
    echo "Error: $BIN_PATH is missing CoreText.framework (check gpui_platform 'font-kit' feature)!" >&2
    exit 1
  fi
fi

SEVENZ_BIN="$ROOT_DIR/vendor/7z/7zz"
if [[ ! -x "$SEVENZ_BIN" ]]; then
  echo "Error: 7zz binary not found at $SEVENZ_BIN. Run scripts/fetch-7z.sh first." >&2
  exit 1
fi

APP_BUNDLE="$OUT_DIR/MyZip.app"
CONTENTS="$APP_BUNDLE/Contents"
MACOS_DIR="$CONTENTS/MacOS"
RESOURCES_DIR="$CONTENTS/Resources"
RES_BIN_DIR="$RESOURCES_DIR/bin"
RES_LICENSES_DIR="$RESOURCES_DIR/licenses/7z"

echo "==> Assembling $APP_BUNDLE..."
rm -rf "$APP_BUNDLE"
mkdir -p "$MACOS_DIR" "$RES_BIN_DIR" "$RES_LICENSES_DIR"

cp "$ROOT_DIR/packaging/Info.plist" "$CONTENTS/Info.plist"
cp "$BIN_PATH" "$MACOS_DIR/myzip-app"
chmod +x "$MACOS_DIR/myzip-app"

# Bundle 7-Zip binary and licenses
cp "$SEVENZ_BIN" "$RES_BIN_DIR/7zz"
chmod +x "$RES_BIN_DIR/7zz"
for license_file in "$ROOT_DIR/vendor/7z/"*.txt "$ROOT_DIR/vendor/7z/License.txt" "$ROOT_DIR/vendor/7z/readme.txt"; do
  if [[ -f "$license_file" ]]; then
    cp "$license_file" "$RES_LICENSES_DIR/"
  fi
done

# Bundle app icon (.icns if present, or convert 1024px PNG via iconutil)
if [[ -f "$ROOT_DIR/assets/MyZip.icns" ]]; then
  cp "$ROOT_DIR/assets/MyZip.icns" "$RESOURCES_DIR/MyZip.icns"
elif [[ -f "$ROOT_DIR/assets/AppIcon.icns" ]]; then
  cp "$ROOT_DIR/assets/AppIcon.icns" "$RESOURCES_DIR/MyZip.icns"
elif [[ -f "$ROOT_DIR/assets/app-icon-1024.png" ]] && command -v sips >/dev/null && command -v iconutil >/dev/null; then
  TMP_ICONSET="$(mktemp -d)/MyZip.iconset"
  mkdir -p "$TMP_ICONSET"
  SRC_PNG="$ROOT_DIR/assets/app-icon-1024.png"
  for sz in 16 32 128 256 512; do
    sips -z "$sz" "$sz" "$SRC_PNG" --out "$TMP_ICONSET/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    sips -z "$sz2" "$sz2" "$SRC_PNG" --out "$TMP_ICONSET/icon_${sz}x${sz}@2x.png" >/dev/null
  done
  iconutil -c icns "$TMP_ICONSET" -o "$RESOURCES_DIR/MyZip.icns"
  rm -rf "$(dirname "$TMP_ICONSET")"
fi

# Bundle SVG icons if present for runtime asset loading
if [[ -d "$ROOT_DIR/assets/icons" ]]; then
  mkdir -p "$RESOURCES_DIR/assets/icons"
  cp -R "$ROOT_DIR/assets/icons/"* "$RESOURCES_DIR/assets/icons/" 2>/dev/null || true
fi

# Build & bundle macOS Finder Sync Extension (signed with App Sandbox entitlements inside build-extension.sh)
APPEX_PATH="$CONTENTS/PlugIns/MyZipFinderSync.appex"
if [[ -x "$ROOT_DIR/finder-extension/build-extension.sh" ]]; then
  echo "==> Building Finder Sync Extension ($APPEX_PATH)..."
  mkdir -p "$CONTENTS/PlugIns"
  "$ROOT_DIR/finder-extension/build-extension.sh" "$APPEX_PATH"
fi

# Build & bundle embedded background double-click document helper app
HELPER_APP="$CONTENTS/Library/LoginItems/MyZipHelper.app"
if [[ -x "$ROOT_DIR/helper/build-helper.sh" ]]; then
  echo "==> Building background document helper ($HELPER_APP)..."
  mkdir -p "$CONTENTS/Library/LoginItems"
  "$ROOT_DIR/helper/build-helper.sh" "$HELPER_APP"
else
  echo "Error: helper/build-helper.sh not found or not executable." >&2
  exit 1
fi

# Inside-out ad-hoc signing: sign 7zz, keep .appex sandbox entitlements intact & helper signed, then sign outer .app WITHOUT --deep
if command -v codesign >/dev/null; then
  CODESIGN_ID="${MYZIP_CODESIGN_IDENTITY:--}"
  codesign --force --sign "$CODESIGN_ID" "$RES_BIN_DIR/7zz" >/dev/null 2>&1 || true
  if [[ -d "$HELPER_APP" ]]; then
    codesign --force --sign "$CODESIGN_ID" "$HELPER_APP" >/dev/null 2>&1 || true
  fi
  codesign --force --sign "$CODESIGN_ID" "$APP_BUNDLE" >/dev/null 2>&1 || true
  codesign -v --deep --strict "$APP_BUNDLE"
fi

# Keep LaunchServices pointing at the newly built bundle and remove stale sibling bundle
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [[ "$PROFILE" == "release" ]]; then
  SIBLING_BUNDLE="$ROOT_DIR/target/debug/MyZip.app"
else
  SIBLING_BUNDLE="$ROOT_DIR/target/release/MyZip.app"
fi
if [[ -d "$SIBLING_BUNDLE" ]]; then
  if [[ -d "$SIBLING_BUNDLE/Contents/PlugIns/MyZipFinderSync.appex" ]] && command -v pluginkit >/dev/null; then
    pluginkit -r "$SIBLING_BUNDLE/Contents/PlugIns/MyZipFinderSync.appex" >/dev/null 2>&1 || true
  fi
  if [[ -x "$LSREGISTER" ]]; then
    if [[ -d "$SIBLING_BUNDLE/Contents/Library/LoginItems/MyZipHelper.app" ]]; then
      "$LSREGISTER" -u "$SIBLING_BUNDLE/Contents/Library/LoginItems/MyZipHelper.app" >/dev/null 2>&1 || true
    fi
    if [[ -d "$SIBLING_BUNDLE/Contents/Library/Helpers/MyZipHelper.app" ]]; then
      "$LSREGISTER" -u "$SIBLING_BUNDLE/Contents/Library/Helpers/MyZipHelper.app" >/dev/null 2>&1 || true
    fi
    "$LSREGISTER" -u "$SIBLING_BUNDLE" >/dev/null 2>&1 || true
  fi
  rm -rf "$SIBLING_BUNDLE"
fi
if [[ -x "$LSREGISTER" ]]; then
  if [[ -d "$HELPER_APP" ]]; then
    "$LSREGISTER" -f "$HELPER_APP" >/dev/null 2>&1 || true
  fi
  "$LSREGISTER" -f "$APP_BUNDLE" >/dev/null 2>&1 || true
fi

# Register and enable Finder Sync Extension via pluginkit (best-effort; non-fatal)
if [[ -d "$APPEX_PATH" ]] && command -v pluginkit >/dev/null; then
  echo "==> Registering Finder Sync Extension with pluginkit..."
  pluginkit -a "$APPEX_PATH" 2>&1 || true
  pluginkit -e use -i com.myzip.app.FinderSync 2>&1 || true
  pluginkit -m -v -i com.myzip.app.FinderSync 2>&1 || true
fi

echo "==> Built: $APP_BUNDLE"
ls -la "$MACOS_DIR" "$RES_BIN_DIR" "$HELPER_APP/Contents/MacOS" 2>/dev/null || ls -la "$MACOS_DIR" "$RES_BIN_DIR"
