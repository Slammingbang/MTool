# 构建发布版安装包。
# GNU 工具链（windres/dlltool）不兼容中文路径，因此先把源码同步到纯英文目录再构建。
$ErrorActionPreference = "Stop"

$root = $PSScriptRoot
$buildDir = "D:\mtool-build\mtool"
$targetDir = "D:\mtool-target"

$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\tool\mingw\mingw64\bin;$env:PATH"
$env:CARGO_TARGET_DIR = $targetDir

New-Item -ItemType Directory -Force $buildDir | Out-Null
robocopy $root $buildDir /MIR /XD node_modules dist target .git tmp release /XF "*.log" /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) {
    throw "同步源码到构建目录失败，robocopy 退出码：$LASTEXITCODE"
}

Push-Location $buildDir
try {
    pnpm install --prefer-offline
    pnpm tauri build
    $installer = Join-Path $targetDir "release\bundle\nsis\MTool_0.1.0_x64-setup.exe"
    $releaseDir = Join-Path $root "release"
    New-Item -ItemType Directory -Force $releaseDir | Out-Null
    Copy-Item $installer (Join-Path $releaseDir "MTool_0.1.0_x64-setup.exe") -Force
    Write-Host "安装包已生成：$releaseDir\MTool_0.1.0_x64-setup.exe"
}
finally {
    Pop-Location
}
