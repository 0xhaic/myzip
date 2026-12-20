#!/usr/bin/env bash
set -euo pipefail

# Official 7-Zip 26.06 (2026-11-06) macOS ARM64 / Universal console release
# Linked directly from https://www.7-zip.org/download.html
SEVENZIP_VERSION="26.06"
SEVENZIP_RELEASE_DATE="2026-11-06"
SEVENZIP_ARCHIVE="7z2606-mac.tar.xz"
SEVENZIP_URL="https://github.com/ip7z/7zip/releases/download/${SEVENZIP_VERSION}/${SEVENZIP_ARCHIVE}"
SEVENZIP_SHA256="b6f17920b4240940461dac8ef4009891881ac44d2a5ead625ede2ec8472185dd"
SEVENZIP_PLATFORM="macos-arm64"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
VENDOR_DIR="${REPO_ROOT}/vendor/7z"

mkdir -p "${VENDOR_DIR}"

TMP_DIR="$(mktemp -d)"
cleanup() {
  rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

ARCHIVE_PATH="${TMP_DIR}/${SEVENZIP_ARCHIVE}"

echo "Downloading official 7-Zip ${SEVENZIP_VERSION} (${SEVENZIP_ARCHIVE})..."
curl -fL --retry 3 --retry-delay 2 -o "${ARCHIVE_PATH}" "${SEVENZIP_URL}"

ACTUAL_SHA256="$(shasum -a 256 "${ARCHIVE_PATH}" | awk '{print $1}')"
if [[ "${ACTUAL_SHA256}" != "${SEVENZIP_SHA256}" ]]; then
  echo "ERROR: SHA256 mismatch for ${SEVENZIP_ARCHIVE}!" >&2
  echo "  Expected: ${SEVENZIP_SHA256}" >&2
  echo "  Actual:   ${ACTUAL_SHA256}" >&2
  exit 1
fi
echo "SHA256 verified: ${ACTUAL_SHA256}"

EXTRACT_DIR="${TMP_DIR}/extracted"
mkdir -p "${EXTRACT_DIR}"
tar -xJf "${ARCHIVE_PATH}" -C "${EXTRACT_DIR}"

# Clean previous extracted files in vendor/7z while preserving directory
rm -rf "${VENDOR_DIR}/7zz" "${VENDOR_DIR}/License.txt" "${VENDOR_DIR}/readme.txt" "${VENDOR_DIR}/MANUAL" "${VENDOR_DIR}/manifest.json"

cp "${EXTRACT_DIR}/7zz" "${VENDOR_DIR}/7zz"
chmod 755 "${VENDOR_DIR}/7zz"

for doc in License.txt readme.txt History.txt; do
  if [[ -f "${EXTRACT_DIR}/${doc}" ]]; then
    cp "${EXTRACT_DIR}/${doc}" "${VENDOR_DIR}/${doc}"
  fi
done
if [[ -d "${EXTRACT_DIR}/MANUAL" ]]; then
  cp -R "${EXTRACT_DIR}/MANUAL" "${VENDOR_DIR}/MANUAL"
fi

BIN_SHA256="$(shasum -a 256 "${VENDOR_DIR}/7zz" | awk '{print $1}')"
BIN_ARCH="$(file -b "${VENDOR_DIR}/7zz")"
FETCHED_AT="$(date -u +"%Y-%m-%dT%H:%M:%SZ")"

cat > "${VENDOR_DIR}/manifest.json" <<EOF
{
  "name": "7-Zip",
  "version": "${SEVENZIP_VERSION}",
  "release_date": "${SEVENZIP_RELEASE_DATE}",
  "archive": "${SEVENZIP_ARCHIVE}",
  "url": "${SEVENZIP_URL}",
  "sha256": "${SEVENZIP_SHA256}",
  "binary": "7zz",
  "binary_sha256": "${BIN_SHA256}",
  "platform": "${SEVENZIP_PLATFORM}",
  "binary_info": "${BIN_ARCH}",
  "fetched_at": "${FETCHED_AT}"
}
EOF

echo "Verifying binary execution..."
"${VENDOR_DIR}/7zz" i | head -n 5
echo "Done. 7-Zip ${SEVENZIP_VERSION} installed into ${VENDOR_DIR}"
