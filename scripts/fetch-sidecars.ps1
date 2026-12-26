$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$repoRoot = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $repoRoot "src-tauri\binaries"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

$tempDir = Join-Path $env:TEMP ("ibr-proxy-sidecars-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null

try {
    Write-Host "Fetching latest stable sing-box release metadata from GitHub..."
    $headers = @{ "User-Agent" = "IBR-Proxy-Build" }
    if ($env:GITHUB_TOKEN) {
        $headers["Authorization"] = "Bearer $($env:GITHUB_TOKEN)"
    }
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/SagerNet/sing-box/releases/latest" -Headers $headers
    $tag = $release.tag_name
    Write-Host "Latest sing-box release: $tag"

    $asset = $release.assets | Where-Object {
        $_.name -match '^sing-box-[0-9].*-windows-amd64\.zip$'
    } | Select-Object -First 1

    if (-not $asset) {
        throw "Could not find windows-amd64.zip asset in sing-box release $tag"
    }

    $sbZip = Join-Path $tempDir $asset.name
    $sbExtract = Join-Path $tempDir "sing-box"
    Write-Host "Downloading $($asset.name)..."
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $sbZip -Headers $headers -UseBasicParsing
    Expand-Archive -Path $sbZip -DestinationPath $sbExtract -Force

    $sbExe = Get-ChildItem -Path $sbExtract -Filter "sing-box.exe" -Recurse | Select-Object -First 1
    if (-not $sbExe) {
        throw "sing-box.exe not found inside $($asset.name)"
    }

    $destDirect = Join-Path $binDir "sing-box.exe"
    $destTriple = Join-Path $binDir "sing-box-x86_64-pc-windows-msvc.exe"
    Copy-Item -Path $sbExe.FullName -Destination $destDirect -Force
    Copy-Item -Path $sbExe.FullName -Destination $destTriple -Force
    Write-Host "Installed sing-box.exe and sing-box-x86_64-pc-windows-msvc.exe"

    # mihomo for the system-wide mode: the exact core shipped with Clash Verge Rev 2.4.7
    $mihomoZip = Join-Path $tempDir "mihomo.zip"
    $mihomoExtract = Join-Path $tempDir "mihomo"
    Write-Host "Downloading mihomo v1.19.21..."
    Invoke-WebRequest -Uri "https://github.com/MetaCubeX/mihomo/releases/download/v1.19.21/mihomo-windows-amd64-v2-v1.19.21.zip" -OutFile $mihomoZip -UseBasicParsing
    if ((Get-FileHash $mihomoZip -Algorithm SHA256).Hash -ne "d9c57912a5cd370e25a4377afb29f473430ecb10244157181a47dcb8eb872e4b") {
        throw "mihomo checksum mismatch"
    }
    Expand-Archive -Path $mihomoZip -DestinationPath $mihomoExtract -Force
    $mihomoExe = Get-ChildItem -Path $mihomoExtract -Filter "*.exe" -Recurse | Select-Object -First 1
    Copy-Item -Path $mihomoExe.FullName -Destination (Join-Path $binDir "ibr-mihomo.exe") -Force
    Copy-Item -Path $mihomoExe.FullName -Destination (Join-Path $binDir "ibr-mihomo-x86_64-pc-windows-msvc.exe") -Force

    # Download official Wintun 0.14.1 (amd64)
    $wintunUrl = "https://www.wintun.net/builds/wintun-0.14.1.zip"
    $wintunZip = Join-Path $tempDir "wintun-0.14.1.zip"
    $wintunExtract = Join-Path $tempDir "wintun"
    Write-Host "Downloading wintun-0.14.1.zip..."
    Invoke-WebRequest -Uri $wintunUrl -OutFile $wintunZip -Headers $headers -UseBasicParsing
    Expand-Archive -Path $wintunZip -DestinationPath $wintunExtract -Force

    $wintunDll = Join-Path $wintunExtract "wintun\bin\amd64\wintun.dll"
    if (-not (Test-Path $wintunDll)) {
        throw "wintun.dll (amd64) not found inside wintun-0.14.1.zip"
    }
    Copy-Item -Path $wintunDll -Destination (Join-Path $binDir "wintun.dll") -Force
    Write-Host "Installed wintun.dll (amd64)"

    Write-Host "Verifying sing-box.exe:"
    & $destDirect version
}
finally {
    if (Test-Path $tempDir) {
        Remove-Item -Path $tempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
