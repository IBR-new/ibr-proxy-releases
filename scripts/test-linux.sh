#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/install-linux.sh
for distro in ubuntu debian linuxmint fedora arch manjaro; do
  for cpu in x86_64 aarch64; do
    detect "$cpu" "$distro"
    case $cpu in
      x86_64) [[ $arch == x64 ]] ;;
      aarch64) [[ $arch == arm64 ]] ;;
    esac
    case $distro in
      fedora) [[ $manager == dnf ]] ;;
      arch|manjaro) [[ $manager == pacman ]] ;;
      *) [[ $manager == apt-get ]] ;;
    esac
  done
done
if (detect i686 ubuntu) || (detect x86_64 alpine); then exit 1; fi
echo 'Detection tests passed'
[[ $(uname -s) == Linux ]] || exit 0
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export HOME="$sandbox/home" XDG_DATA_HOME="$sandbox/data"
# Use the actual runner build without downloading or installing system packages.
dependencies() { :; }
curl() {
  local asset=${4##*/}
  [[ $5 == -o ]]
  cp "target/linux/$asset" "$6"
  if [[ $asset == *.gz && ${corrupt:-no} == yes ]]; then echo bad >> "$6"; fi
}
(main)
(main)
test -x "$HOME/.local/bin/ibr-proxy"
test -f "$XDG_DATA_HOME/applications/su.increase.ibr-proxy.desktop"
if (corrupt=yes; main); then exit 1; fi
test -x "$HOME/.local/bin/ibr-proxy"
echo 'Installation tests passed'
