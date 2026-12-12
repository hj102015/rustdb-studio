# 在 Windows 上构建可执行文件并打包为 zip。
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo build --release
    New-Item -ItemType Directory -Force -Path dist | Out-Null
    Compress-Archive -Path 'target/release/rustdb-studio.exe' `
        -DestinationPath 'dist/rustdb-studio-windows-x64.zip' -Force
    Write-Host '已生成 dist/rustdb-studio-windows-x64.zip'
} finally {
    Pop-Location
}
