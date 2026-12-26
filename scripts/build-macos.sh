#!/usr/bin/env bash
set -euo pipefail

TARGET="${1:-aarch64-apple-darwin}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
BIN_DIR="${REPO_ROOT}/src-tauri/binaries"

if [[ "${TARGET}" == "aarch64-apple-darwin" ]]; then
  ARCH_SUFFIX="aarch64"
else
  ARCH_SUFFIX="x64"
fi

VERSION="$(python3 -c "import json; print(json.load(open('${REPO_ROOT}/src-tauri/tauri.conf.json'))['version'])")"

echo "==> Target: ${TARGET} (${ARCH_SUFFIX}), version: ${VERSION}"

if [[ ! -f "${BIN_DIR}/sing-box-${TARGET}" ]]; then
  bash "${SCRIPT_DIR}/fetch-sidecars.sh"
fi

echo "==> Building ibr-proxy-service (--release --target ${TARGET})..."
cd "${REPO_ROOT}"
cargo build --release -p ibr-proxy-service --target "${TARGET}"
cp "${REPO_ROOT}/target/${TARGET}/release/ibr-proxy-service" "${BIN_DIR}/ibr-proxy-service-${TARGET}"
chmod +x "${BIN_DIR}/ibr-proxy-service-${TARGET}"

echo "==> Building IBR Proxy.app..."
npx tauri build --bundles app --target "${TARGET}"

APP_PATH="${REPO_ROOT}/target/${TARGET}/release/bundle/macos/IBR Proxy.app"
if [[ ! -d "${APP_PATH}" ]]; then
  echo "Error: expected app bundle at ${APP_PATH}" >&2
  exit 1
fi

echo "==> Applying mandatory deep ad-hoc code signature for Apple Silicon compatibility..."
codesign --force --deep --sign - "${APP_PATH}"

DMG_DIR="${REPO_ROOT}/target/${TARGET}/release/bundle/dmg"
mkdir -p "${DMG_DIR}"
DMG_NAME="IBR Proxy_${VERSION}_${ARCH_SUFFIX}.dmg"
DMG_OUT="${DMG_DIR}/${DMG_NAME}"

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

ditto "${APP_PATH}" "${STAGE_DIR}/IBR Proxy.app"
ln -s /Applications "${STAGE_DIR}/Applications"
# Keeps Spotlight from listing the copy inside a mounted image as one more installed app.
touch "${STAGE_DIR}/.metadata_never_index"

cat > "${STAGE_DIR}/Первое открытие на macOS.txt" <<'EOF'
IBR Proxy - памятка первого запуска на macOS (без платной нотаризации Apple)

1. Перетащите IBR Proxy.app в папку Программы (Applications).
2. Если macOS пишет «Не удалось открыть приложение» или «Файл повреждён», откройте Терминал и выполните одну команду:

   xattr -cr "/Applications/IBR Proxy.app"

3. Откройте IBR Proxy и один раз введите пароль Mac (или Touch ID) при включении системного прокси.
EOF

echo "==> Creating compressed DMG (${DMG_NAME}) via hdiutil..."
rm -f "${DMG_OUT}"
hdiutil create -volname "IBR Proxy" -srcfolder "${STAGE_DIR}" -ov -format UDZO "${DMG_OUT}"

cp -f "${DMG_OUT}" "${REPO_ROOT}/${DMG_NAME}"
echo "Copied macOS installer to project root: ${REPO_ROOT}/${DMG_NAME}"
ls -lh "${DMG_OUT}"
