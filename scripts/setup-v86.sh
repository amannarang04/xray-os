#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
V86_DIR="${ROOT_DIR}/web/public/v86"

mkdir -p "${V86_DIR}"

download_asset() {
    local name="$1"
    local url="$2"
    local dest="${V86_DIR}/${name}"

    echo "[setup-v86] Downloading ${name} from ${url}..."
    if command -v curl >/dev/null 2>&1; then
        curl -fSL --retry 3 --retry-delay 2 -o "${dest}" "${url}"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "${dest}" "${url}"
    else
        echo "[ERROR] Neither curl nor wget is installed." >&2
        exit 1
    fi

    if [[ ! -s "${dest}" ]]; then
        echo "[ERROR] Downloaded file ${dest} is empty." >&2
        exit 1
    fi
}

download_asset "libv86.js"   "https://copy.sh/v86/build/libv86.js"
download_asset "v86.wasm"    "https://copy.sh/v86/build/v86.wasm"
download_asset "seabios.bin" "https://copy.sh/v86/bios/seabios.bin"
download_asset "vgabios.bin" "https://copy.sh/v86/bios/vgabios.bin"

echo "[setup-v86] Done. Assets in ${V86_DIR}:"
ls -lh "${V86_DIR}"
