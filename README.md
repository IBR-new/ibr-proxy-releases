# IBR Proxy (v0.1 MVP)

Нативный десктопный менеджер прокси для **Windows 10/11** и **macOS 13+** от студии **IBR** (`increase.su`), созданный специально для вайбкодеров.

Выбранные вами программы (`Cursor`, `Antigravity`, `VS Code`, `Claude Desktop`, `Claude Code / AI CLI`, отдельный браузер или любые другие приложения) работают **строго через ваш прокси**, а весь остальной компьютер (российские банки, Госуслуги, игры, `localhost`-серверы разработки) работает напрямую через обычный интернет.

---

## Возможности v0.1

- **Умная вставка прокси одной строкой:** `ip:port:login:pass`, `login:pass@ip:port`, `socks5://`, `http(s)://`, `vless://` (включая Reality), `ss://`, `trojan://` + автоопределение `SOCKS5` / `HTTP`.
- **Системное шифрование ключей:** пароли и UUID хранятся исключительно в `Windows Credential Manager (DPAPI)` и `macOS Keychain` (в `config.json` секреты не попадают).
- **Тест прокси в 1 клик:** сравнение обычного IP и IP прокси, пинг, страна, поддержка UDP и проверка доступности `Claude`, `ChatGPT` и `Gemini`.
- **«Пресеты вайбкодера» и сканер приложений с иконками:** автоматический захват дочерних процессов ИИ-редакторов, обход `localhost`/LAN/Docker/WSL2 и защита системных папок ОС.
- **Надёжная защита от утечек:** ядро `mihomo` для системного прокси и `sing-box` для отдельных программ в режиме `TUN` + `FakeIP` DNS (без утечек через `Dnscache`/`mDNSResponder` и без поломки `.ru`), автопилот UDP/QUIC и строгий per-app `Kill-Switch` с автореконнектом.
- **Фоновая служба (Service Mode) и системный трей:** права администратора / пароль Mac запрашиваются один раз при установке; дальше включение в 1 клик, тихий автозапуск и работа в трее.
- **100% автономно:** без бэкенда, регистрации, телеметрии, партнёрских ссылок и сбора ПДн.

---

## Установка одной командой через Терминал

Рекомендуемый способ — установщик сам скачивает актуальный релиз, подбирает архитектуру и снимает браузерный карантин (без ручного `xattr -cr` на macOS):

- **macOS (Терминал — Apple Silicon M1–M4 и Intel):**
  ```bash
  curl -fsSL https://raw.githubusercontent.com/IBR-new/ibr-proxy-releases/main/scripts/install-macos.sh | bash
  ```
- **Windows (PowerShell):**
  ```powershell
  irm https://raw.githubusercontent.com/IBR-new/ibr-proxy-releases/main/scripts/install-windows.ps1 | iex
  ```

---

## Памятка первого запуска (при ручном скачивании через браузер)

Первые релизы v0.1 распространяются без платных сертификатов подписи кода:

- **Windows:** если SmartScreen покажет предупреждение «Система Windows защитила ваш компьютер», нажмите **«Подробнее» → «Выполнить в любом случае»**. Установщик один раз запросит UAC для регистрации фоновой службы `IBRProxyService`.
- **macOS:** перетащите `IBR Proxy.app` в папку `Программы` (`Applications`). Если macOS заблокирует запуск, откройте Терминал и выполните:
  ```bash
  xattr -cr "/Applications/IBR Proxy.app"
  ```
  Затем откройте приложение и один раз подтвердите настройку фоновой службы паролем Mac / Touch ID.

---

## Локальная сборка

### Windows
```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-windows.ps1
```
Готовый установщик `.exe` автоматически копируется прямо в корень проекта (`IBR Proxy_0.1.0_x64-setup.exe`), а также лежит в `target\release\bundle\nsis\`.

### macOS
```bash
bash scripts/build-macos.sh aarch64-apple-darwin
# или для Intel Mac:
bash scripts/build-macos.sh x86_64-apple-darwin
```
Готовый `.dmg` также автоматически копируется прямо в корень проекта.

Полная техническая спецификация: [docs/TZ.md](docs/TZ.md).

## Linux (экспериментальная сборка)

Запустите от обычного пользователя в графическом сеансе:

```bash
curl -fsSL https://raw.githubusercontent.com/IBR-new/ibr-proxy-releases/main/scripts/install-linux.sh | bash
```

Нужны Bash, curl, sudo, GNU coreutils, tar, gzip, glibc 2.39+ и работающий Secret Service для хранения паролей. Целевые системы — Ubuntu 24.04+, Mint 22+, Debian 13+, Fedora, Arch и Manjaro на x86_64 или ARM64 при наличии зависимостей в репозиториях. Не все сочетания проверены. Скрипт ставит зависимости через apt-get, dnf или pacman, сверяет SHA-256 архива и добавляет ярлык. Повторный запуск переключает текущую версию. Предыдущие сборки остаются в ~/.local/lib/ibr-proxy.

Запуск через меню или `~/.local/bin/ibr-proxy`. Предусмотрен локальный режим для поддерживаемых приложений. Системный TUN, изолированный браузер и запуск терминала через прокси пока недоступны.

Для сборки и проверки используйте задание build-linux в release.yml. Ручной запуск workflow создаёт артефакты без публикации. Для установки через curl в последнем релизе должны быть архивы ibr-proxy-linux-{x64,arm64}.tar.gz и соответствующие файлы .sha256.
