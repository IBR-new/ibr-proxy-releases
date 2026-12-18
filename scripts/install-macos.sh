#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Ошибка: этот скрипт предназначен для macOS." >&2
  echo "Для Windows выполните в PowerShell:" >&2
  echo "  irm https://raw.githubusercontent.com/IBR-new/ibr-proxy-releases/main/scripts/install-windows.ps1 | iex" >&2
  exit 1
fi

ARCH="$(uname -m)"
ROSETTA="$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)"
if [[ "${ARCH}" == "arm64" || "${ROSETTA}" == "1" ]]; then
  TARGET_ARCH="arm64"
  ARCH_REGEX='(aarch64|arm64)'
else
  TARGET_ARCH="x64"
  ARCH_REGEX='(x64|x86_64)'
fi

REPO="${IBR_PROXY_REPO:-IBR-new/ibr-proxy-releases}"
DMG_URL="${IBR_PROXY_DMG_URL:-}"
APP_DEST="/Applications/IBR Proxy.app"

echo "==> Установка IBR Proxy для macOS (${TARGET_ARCH})..."

if [[ -z "${DMG_URL}" ]]; then
  API_URL="https://api.github.com/repos/${REPO}/releases/latest"
  if ! RELEASE_JSON="$(curl -fsSL -H "Accept: application/vnd.github+json" -H "User-Agent: IBR-Proxy-Installer" "${API_URL}" 2>/dev/null)"; then
    echo "Ошибка: не удалось получить последний релиз из репозитория ${REPO}." >&2
    echo "Проверьте подключение к интернету или наличие опубликованного релиза на https://github.com/${REPO}/releases" >&2
    exit 1
  fi

  ALL_DMGS="$(printf '%s\n' "${RELEASE_JSON}" | grep -Eo 'https://[^"]+\.dmg' || true)"
  if [[ -z "${ALL_DMGS}" ]]; then
    echo "Ошибка: в последнем релизе ${REPO} не найден файл .dmg для macOS." >&2
    echo "Страница релизов: https://github.com/${REPO}/releases" >&2
    exit 1
  fi

  DMG_URL="$(printf '%s\n' "${ALL_DMGS}" | grep -Ei "${ARCH_REGEX}" | head -n 1 || true)"
  if [[ -z "${DMG_URL}" ]]; then
    DMG_URL="$(printf '%s\n' "${ALL_DMGS}" | head -n 1 || true)"
  fi
fi

if [[ -z "${DMG_URL}" ]]; then
  echo "Ошибка: не удалось определить ссылку для скачивания .dmg." >&2
  exit 1
fi

TMP_DIR="$(mktemp -d)"
MOUNT_DIR="${TMP_DIR}/mount"
DMG_FILE="${TMP_DIR}/IBR-Proxy.dmg"

cleanup() {
  if [[ -d "${MOUNT_DIR}" ]]; then
    hdiutil detach "${MOUNT_DIR}" -quiet 2>/dev/null || hdiutil detach "${MOUNT_DIR}" -force -quiet 2>/dev/null || true
  fi
  rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

echo "==> Скачивание образа: ${DMG_URL}"
curl -fL --progress-bar "${DMG_URL}" -o "${DMG_FILE}"

echo "==> Подключение образа .dmg..."
mkdir -p "${MOUNT_DIR}"
hdiutil attach "${DMG_FILE}" -nobrowse -readonly -mountpoint "${MOUNT_DIR}" -quiet

APP_SRC="${MOUNT_DIR}/IBR Proxy.app"
if [[ ! -d "${APP_SRC}" ]]; then
  APP_SRC="$(find "${MOUNT_DIR}" -maxdepth 1 -name "*.app" | head -n 1 || true)"
fi

if [[ -z "${APP_SRC}" || ! -d "${APP_SRC}" ]]; then
  echo "Ошибка: внутри образа .dmg не найдено приложение IBR Proxy.app." >&2
  exit 1
fi

echo "==> Закрытие предыдущей копии IBR Proxy (если запущена)..."
osascript -e 'quit app "IBR Proxy"' 2>/dev/null || killall "IBR Proxy" 2>/dev/null || true
sleep 1

echo "==> Копирование в ${APP_DEST}..."
if [[ -w "/Applications" ]]; then
  rm -rf "${APP_DEST}"
  ditto "${APP_SRC}" "${APP_DEST}"
else
  echo "Для записи в /Applications потребуются права администратора (введите пароль Mac):"
  sudo rm -rf "${APP_DEST}"
  sudo ditto "${APP_SRC}" "${APP_DEST}"
fi

echo "==> Снятие карантина macOS Gatekeeper (xattr -cr)..."
xattr -cr "${APP_DEST}" 2>/dev/null || sudo xattr -cr "${APP_DEST}"

echo "==> Отключение образа .dmg..."
hdiutil detach "${MOUNT_DIR}" -quiet 2>/dev/null || true

echo ""
echo "Готово! IBR Proxy установлен в /Applications и сейчас откроется."
echo "При первом включении прокси macOS один раз запросит Touch ID или пароль для фоновой службы."
open "${APP_DEST}"
