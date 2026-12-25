# 启动开发模式（前端 HMR + Rust 自动重编译）。
# GNU 工具链不兼容中文路径，因此同步到纯英文目录；运行期间持续同步，改源码即可热更新。
$ErrorActionPreference = "Stop"

$root = $PSScriptRoot
$buildDir = "D:\mtool-build\mtool"
$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\tool\mingw\mingw64\bin;$env:PATH"
$env:CARGO_TARGET_DIR = "D:\mtool-target"

New-Item -ItemType Directory -Force $buildDir | Out-Null
robocopy $root $buildDir /MIR /XD node_modules dist target .git tmp release /XF "*.log" /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) {
    throw "同步源码到构建目录失败，robocopy 退出码：$LASTEXITCODE"
}

$syncJob = Start-Job -ScriptBlock {
    param($source, $target)
    while ($true) {
        robocopy $source $target /MIR /XD node_modules dist target .git tmp release /XF "*.log" /NFL /NDL /NJH /NJS /NP | Out-Null
        Start-Sleep -Milliseconds 800
    }
} -ArgumentList $root, $buildDir

try {
    Set-Location $buildDir
    pnpm install --prefer-offline
    pnpm tauri dev
}
finally {
    Stop-Job $syncJob -ErrorAction SilentlyContinue
    Remove-Job $syncJob -Force -ErrorAction SilentlyContinue
}
