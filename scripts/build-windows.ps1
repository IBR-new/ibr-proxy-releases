$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$msvcEnv = Join-Path $PSScriptRoot "msvc-env.cmd"
$binDir = Join-Path $repoRoot "src-tauri\binaries"

# 1. Ensure sing-box and wintun sidecars exist
if (-not (Test-Path (Join-Path $binDir "sing-box-x86_64-pc-windows-msvc.exe")) -or -not (Test-Path (Join-Path $binDir "wintun.dll"))) {
    Write-Host "Sidecars missing — running fetch-sidecars.ps1..."
    & powershell -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "fetch-sidecars.ps1")
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

# 2. Build release ibr-proxy-service binary and stage sidecar for Tauri bundler
Write-Host "Building ibr-proxy-service (release)..."
& $msvcEnv cargo build --release -p ibr-proxy-service --offline
if ($LASTEXITCODE -ne 0) {
    Write-Host "Offline build failed, retrying online..."
    & $msvcEnv cargo build --release -p ibr-proxy-service
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$svcRelease = Join-Path $repoRoot "target\release\ibr-proxy-service.exe"
Copy-Item -Path $svcRelease -Destination (Join-Path $binDir "ibr-proxy-service-x86_64-pc-windows-msvc.exe") -Force
Copy-Item -Path $svcRelease -Destination (Join-Path $binDir "ibr-proxy-service.exe") -Force
Write-Host "Staged ibr-proxy-service sidecar."

# 3. Build Tauri v2 production app + Windows NSIS setup .exe
Write-Host "Building IBR Proxy Windows NSIS installer..."
Push-Location $repoRoot
try {
    & $msvcEnv npx.cmd tauri build --bundles nsis
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}

Write-Host "Build artifacts:"
$installers = Get-ChildItem -Path (Join-Path $repoRoot "target\release\bundle\nsis\*.exe") -ErrorAction SilentlyContinue
foreach ($inst in $installers) {
    $rootDest = Join-Path $repoRoot $inst.Name
    Copy-Item -Path $inst.FullName -Destination $rootDest -Force
    Write-Host "Copied installer to project root: $rootDest ($($inst.Length) bytes)"
}
$installers | Select-Object FullName, Length
