#!/usr/bin/env bash
set -euo pipefail

TARGET="${1:-aarch64-apple-darwin}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
BIN_DIR="${REPO_ROOT}/src-tauri/binaries"

echo "==> Target: ${TARGET}"

if [[ ! -f "${BIN_DIR}/sing-box-${TARGET}" ]]; then
  bash "${SCRIPT_DIR}/fetch-sidecars.sh"
fi

echo "==> Building ibr-proxy-service (--release --target ${TARGET})..."
cd "${REPO_ROOT}"
cargo build --release -p ibr-proxy-service --target "${TARGET}"
cp "${REPO_ROOT}/target/${TARGET}/release/ibr-proxy-service" "${BIN_DIR}/ibr-proxy-service-${TARGET}"
chmod +x "${BIN_DIR}/ibr-proxy-service-${TARGET}"

echo "==> Building IBR Proxy .app & .dmg..."
npx tauri build --bundles app,dmg --target "${TARGET}"

APP_PATH="${REPO_ROOT}/target/${TARGET}/release/bundle/macos/IBR Proxy.app"
if [[ -d "${APP_PATH}" ]]; then
  echo "==> Applying mandatory ad-hoc code signature for Apple Silicon compatibility..."
  codesign --force --deep --sign - "${APP_PATH}"
fi

DMG_DIR="${REPO_ROOT}/target/${TARGET}/release/bundle/dmg"
if [[ -d "${DMG_DIR}" ]]; then
  cat > "${DMG_DIR}/Первое открытие на macOS.txt" <<'EOF'
IBR Proxy — памятка первого запуска на macOS (без платной нотаризации Apple)

1. Перетащите IBR Proxy.app в папку Программы (Applications).
2. Если macOS пишет «Не удалось открыть приложение» или «Файл повреждён», откройте Терминал и выполните одну команду:

   xattr -cr "/Applications/IBR Proxy.app"

3. Откройте IBR Proxy и один раз введите пароль Mac (или Touch ID) для настройки фоновой службы сетевого туннеля.
EOF
  for dmg in "${DMG_DIR}"/*.dmg; do
    if [[ -f "${dmg}" ]]; then
      cp -f "${dmg}" "${REPO_ROOT}/"
      echo "Copied macOS installer to project root: ${REPO_ROOT}/$(basename "${dmg}")"
    fi
  done
  ls -lh "${DMG_DIR}"
fi
