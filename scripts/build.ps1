# wereadCraft 构建脚本（项目专用）
# 用法：在项目根执行  powerShell -ExecutionPolicy Bypass -File scripts\build.ps1 [-Release]
# 说明：本机（WorkBuddy 沙箱会话内）cargo 构建时，proc-macro2 / thiserror 的 build script 会编译并清理
#       probe 探测程序，受环境限制删除时报「拒绝访问 (os error 5)」。设 RUSTC_STAGE=1 可让它们走
#       bootstrap 分支跳过探测（对本机 rustc 1.100.1 安全），见专家包 memory/pitfalls.md 坑 3。
param([switch]$Release)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)
$env:RUSTC_STAGE = "1"
if ($Release) { cargo build --release } else { cargo build }
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($Release) {
    New-Item -ItemType Directory -Force -Path "deliverables" | Out-Null
    Copy-Item "target\release\wereadCraft.exe" "deliverables\wereadCraft.exe" -Force
    Write-Host "已复制到 deliverables\wereadCraft.exe"
}
