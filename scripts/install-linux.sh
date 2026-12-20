#!/usr/bin/env bash
set -euo pipefail

fail() { echo "IBR Proxy: $*" >&2; exit 1; }

detect() {
  case "$1" in
    x86_64|amd64) arch=x64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) fail "Архитектура $1 не поддерживается" ;;
  esac
  case "$2" in
    ubuntu|debian|linuxmint)
      manager=apt-get
      packages=(libwebkit2gtk-4.1-0 libayatana-appindicator3-1 libsecret-1-0 libxdo3)
      ;;
    fedora)
      manager=dnf
      packages=(webkit2gtk4.1 libappindicator-gtk3 libsecret xdotool openssl-libs)
      ;;
    arch|manjaro)
      manager=pacman
      packages=(webkit2gtk-4.1 libappindicator-gtk3 libsecret xdotool openssl)
      ;;
    *) fail "Дистрибутив $2 не поддерживается. Нужен Ubuntu, Debian, Mint, Fedora, Arch или Manjaro." ;;
  esac
}

dependencies() {
  command -v "$manager" >/dev/null || fail "Не найден $manager"
  command -v sudo >/dev/null || fail "Для установки зависимостей нужен sudo"
  case "$manager" in
    apt-get) sudo apt-get update && sudo apt-get install -y "${packages[@]}" ;;
    dnf) sudo dnf install -y "${packages[@]}" ;;
    pacman) sudo pacman -S --needed --noconfirm "${packages[@]}" ;;
  esac
}

main() {
  [[ $(uname -s) == Linux ]] || fail "Нужен Linux"
  (( EUID != 0 )) || fail "Запустите от обычного пользователя без sudo"
  source /etc/os-release
  detect "$(uname -m)" "${ID:-unknown}"
  echo "IBR Proxy — ${PRETTY_NAME:-$ID}, $arch ($manager)"
  local libc file url sum base bin apps dest
  libc=$(getconf GNU_LIBC_VERSION) || fail "Нужна glibc"
  [[ $libc == 'glibc '* ]] && [[ $(printf '%s\n' 2.39 "${libc#* }" | sort -V | head -1) == 2.39 ]] || fail "Нужна glibc 2.39 или новее"
  file="ibr-proxy-linux-$arch.tar.gz"
  url="https://github.com/IBR-new/ibr-proxy-releases/releases/latest/download/$file"
  base="$HOME/.local/lib/ibr-proxy"
  bin="$HOME/.local/bin"
  apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
  mkdir -p "$base" "$bin" "$apps"
  tmp=$(mktemp -d "$base/.install.XXXXXXXX")
  trap 'rm -rf -- "$tmp"' EXIT
  curl -fsSL --retry 3 "$url.sha256" -o "$tmp/hash" || fail "Нет доступа к Linux-сборке последнего релиза"
  read -r sum _ < "$tmp/hash"
  [[ $sum =~ ^[0-9a-f]{64}$ ]] || fail "Неверный формат SHA-256"
  curl -fsSL --retry 3 "$url" -o "$tmp/archive"
  (cd "$tmp" && printf '%s  archive\n' "$sum" | sha256sum -c -) || fail "Контрольная сумма не совпадает"
  mkdir "$tmp/app"
  tar -xzf "$tmp/archive" -C "$tmp/app" ibr-proxy sing-box icon.png
  for item in ibr-proxy sing-box icon.png; do
    [[ -f "$tmp/app/$item" && ! -L "$tmp/app/$item" ]] || fail "Нет файла $item"
  done
  chmod 755 "$tmp/app/"{ibr-proxy,sing-box}
  dependencies
  local libs
  libs=$(LC_ALL=C ldd "$tmp/app/ibr-proxy")
  [[ $libs != *"not found"* ]] || fail "Не все библиотеки доступны: $libs"
  "$tmp/app/sing-box" version >/dev/null
  dest="$base/$sum"
  if [[ ! -d $dest ]]; then mv -T "$tmp/app" "$dest"; fi
  ln -s "$dest" "$tmp/current"
  mv -Tf "$tmp/current" "$base/current"
  ln -sfnT "$base/current/ibr-proxy" "$bin/ibr-proxy"
  cat > "$apps/su.increase.ibr-proxy.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=IBR Proxy
Exec="$base/current/ibr-proxy"
Icon=$base/current/icon.png
Terminal=false
Categories=Network;
DESKTOP
  echo "Готово. Запуск через меню приложений или $bin/ibr-proxy"
}

if [[ ${BASH_SOURCE[0]:-} == "$0" || -z ${BASH_SOURCE[0]:-} ]]; then main "$@"; fi
