# 构建发布版安装包（原地编译，不再复制到工作区外）。
$ErrorActionPreference = "Stop"

$root = $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\tool\mingw\mingw64\bin;$env:PATH"
$env:CARGO_TARGET_DIR = Join-Path $root "target"
if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    $env:TAURI_SIGNING_PRIVATE_KEY = Join-Path $env:USERPROFILE ".tauri\mtool.key"
}
if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
}

Push-Location $root
try {
    pnpm install --prefer-offline
    pnpm tauri build
    $version = (Get-Content (Join-Path $root "package.json") -Raw | ConvertFrom-Json).version
    $installerName = "MTool_${version}_x64-setup.exe"
    $installer = Join-Path $root "target\release\bundle\nsis\$installerName"
    $signature = "$installer.sig"
    $releaseDir = Join-Path $root "release"
    New-Item -ItemType Directory -Force $releaseDir | Out-Null
    Copy-Item $installer (Join-Path $releaseDir $installerName) -Force
    if (Test-Path $signature) {
        Copy-Item $signature (Join-Path $releaseDir "$installerName.sig") -Force
    }
    Write-Host "安装包已生成：$releaseDir\$installerName"
}
finally {
    Pop-Location
}
