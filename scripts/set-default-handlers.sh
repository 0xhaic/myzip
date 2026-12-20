#!/usr/bin/env bash
set -euo pipefail

# Register MyZip as the default system open handler for common archive formats.
# Prefers the installed /Applications/MyZip.app binary, falling back to a local Release build.

PREFERRED="/Applications/MyZip.app/Contents/MacOS/myzip-app"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FALLBACK="$SCRIPT_DIR/../target/release/MyZip.app/Contents/MacOS/myzip-app"

BIN=""
if [[ -x "$PREFERRED" ]]; then
  BIN="$PREFERRED"
elif [[ -x "$FALLBACK" ]]; then
  BIN="$FALLBACK"
else
  echo "Error: MyZip binary not found at $PREFERRED or $FALLBACK" >&2
  exit 1
fi

exec "$BIN" --set-default-archive-handlers
