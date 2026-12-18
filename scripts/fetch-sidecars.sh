#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
BIN_DIR="${REPO_ROOT}/src-tauri/binaries"
mkdir -p "${BIN_DIR}"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

echo "Fetching latest stable sing-box release metadata from GitHub..."
AUTH_ARGS=()
if [[ -n "${GITHUB_TOKEN:-}" ]]; then
  AUTH_ARGS=(-H "Authorization: Bearer ${GITHUB_TOKEN}")
fi
RELEASE_JSON="$(curl -fsSL -H "User-Agent: IBR-Proxy-Build" "${AUTH_ARGS[@]}" https://api.github.com/repos/SagerNet/sing-box/releases/latest)"

download_arch() {
  local sb_arch="$1"
  local triple="$2"
  local url
  url="$(echo "${RELEASE_JSON}" | python3 -c "
import json, re, sys
data = json.load(sys.stdin)
pat = re.compile(r'^sing-box-[0-9].*-darwin-${sb_arch}\.tar\.gz$')
for a in data.get('assets', []):
    if pat.match(a['name']):
        print(a['browser_download_url'])
        break
")"
  if [[ -z "${url}" ]]; then
    echo "Error: could not find darwin-${sb_arch}.tar.gz asset" >&2
    exit 1
  fi
  echo "Downloading ${url}..."
  local archive="${TMP_DIR}/sing-box-${sb_arch}.tar.gz"
  local extract="${TMP_DIR}/extract-${sb_arch}"
  mkdir -p "${extract}"
  curl -fsSL -H "User-Agent: IBR-Proxy-Build" "${url}" -o "${archive}"
  tar -xzf "${archive}" -C "${extract}"
  local bin_path
  bin_path="$(find "${extract}" -type f -name 'sing-box' | head -n 1)"
  cp "${bin_path}" "${BIN_DIR}/sing-box-${triple}"
  chmod +x "${BIN_DIR}/sing-box-${triple}"
  echo "Installed ${BIN_DIR}/sing-box-${triple}"
}

download_arch "arm64" "aarch64-apple-darwin"
download_arch "amd64" "x86_64-apple-darwin"

HOST_ARCH="$(uname -m)"
if [[ "${HOST_ARCH}" == "arm64" ]]; then
  cp "${BIN_DIR}/sing-box-aarch64-apple-darwin" "${BIN_DIR}/sing-box"
else
  cp "${BIN_DIR}/sing-box-x86_64-apple-darwin" "${BIN_DIR}/sing-box"
fi
chmod +x "${BIN_DIR}/sing-box"
"${BIN_DIR}/sing-box" version
