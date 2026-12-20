#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case $(uname -m) in
  x86_64) arch=x64; sb=amd64 ;;
  aarch64) arch=arm64; sb=arm64 ;;
  *) exit 1 ;;
esac
triple="$(rustc -vV | sed -n 's/^host: //p')"
[[ $triple == *-unknown-linux-gnu ]]
mkdir -p src-tauri/binaries target/linux
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
headers=()
if [[ -n ${GH_TOKEN:-} ]]; then headers=(-H "Authorization: Bearer $GH_TOKEN"); fi
curl -fsS --retry 3 "${headers[@]}" https://api.github.com/repos/SagerNet/sing-box/releases/latest -o "$tmp/meta"
unset GH_TOKEN headers
read -r url digest < <(python3 - "$tmp/meta" "$sb" <<'PY'
import json, sys
release = json.load(open(sys.argv[1]))
name = "sing-box-" + release["tag_name"].lstrip("v") + "-linux-" + sys.argv[2] + ".tar.gz"
asset = next(a for a in release["assets"] if a["name"] == name)
print(asset["browser_download_url"], asset["digest"])
PY
)
[[ $digest =~ ^sha256:[0-9a-f]{64}$ ]]
curl -fsSL --retry 3 "$url" -o "$tmp/sb.tar.gz"
echo "${digest#sha256:}  $tmp/sb.tar.gz" | sha256sum -c -
tar -xzf "$tmp/sb.tar.gz" -C "$tmp" --wildcards --strip-components=1 '*/sing-box'
install -m755 "$tmp/sing-box" "src-tauri/binaries/sing-box-$triple"
npm run tauri -- build --no-bundle
install -m755 target/release/ibr-proxy "$tmp/ibr-proxy"
cp src-tauri/icons/icon.png "$tmp/icon.png"
cd target/linux
file="ibr-proxy-linux-$arch.tar.gz"
tar -czf "$file" -C "$tmp" ibr-proxy sing-box icon.png
sha256sum "$file" > "$file.sha256"
