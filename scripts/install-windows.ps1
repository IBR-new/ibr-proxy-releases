$ErrorActionPreference = "Stop"

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = if ($env:IBR_PROXY_REPO) { $env:IBR_PROXY_REPO } else { "IBR-new/ibr-proxy-releases" }
$ExeUrl = $env:IBR_PROXY_EXE_URL
$FileName = "IBR-Proxy-Setup.exe"

Write-Host "==> Установка IBR Proxy для Windows..." -ForegroundColor Cyan

if (-not $ExeUrl) {
    $ApiUrl = "https://api.github.com/repos/$Repo/releases/latest"
    try {
        $Release = Invoke-RestMethod -Uri $ApiUrl -Headers @{
            "Accept"     = "application/vnd.github+json"
            "User-Agent" = "IBR-Proxy-Installer"
        }
    } catch {
        Write-Host "Ошибка: не удалось получить последний релиз из репозитория $Repo." -ForegroundColor Red
        Write-Host "Проверьте подключение к интернету или наличие опубликованного релиза: https://github.com/$Repo/releases" -ForegroundColor Yellow
        exit 1
    }

    $Asset = $Release.assets | Where-Object { $_.name -match '\.exe$' } | Select-Object -First 1
    if (-not $Asset) {
        Write-Host "Ошибка: в последнем релизе $Repo не найден установщик .exe для Windows." -ForegroundColor Red
        Write-Host "Страница релизов: https://github.com/$Repo/releases" -ForegroundColor Yellow
        exit 1
    }

    $ExeUrl = $Asset.browser_download_url
    $FileName = $Asset.name
}

$InstallerPath = Join-Path $env:TEMP $FileName

Write-Host "==> Скачивание установщика: $ExeUrl" -ForegroundColor Cyan
Invoke-WebRequest -Uri $ExeUrl -OutFile $InstallerPath -UseBasicParsing

Write-Host "==> Снятие метки загрузки (Unblock-File)..." -ForegroundColor Cyan
Unblock-File -Path $InstallerPath -ErrorAction SilentlyContinue

Write-Host "==> Запуск установщика IBR Proxy..." -ForegroundColor Cyan
try {
    Start-Process -FilePath $InstallerPath -Wait
} finally {
    Remove-Item -Path $InstallerPath -Force -ErrorAction SilentlyContinue
}

Write-Host ""
Write-Host "Готово! Установка IBR Proxy завершена." -ForegroundColor Green
