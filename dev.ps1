param([switch]$Release)
# 启动开发模式（前端 HMR + Rust 自动重编译）。
# 项目已位于纯英文路径，直接原地编译，不再同步副本。
$ErrorActionPreference = "Stop"

$root = $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\tool\mingw\mingw64\bin;$env:PATH"
$env:CARGO_TARGET_DIR = Join-Path $root "target"

Set-Location $root
pnpm install --prefer-offline
if ($Release) {
    # OCR / 性能相关测试用 release，速度接近正式版
    pnpm tauri dev --release
} else {
    pnpm tauri dev
}
