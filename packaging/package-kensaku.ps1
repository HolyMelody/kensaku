# 组装 Kensaku 的 Windows 分发包：
#   kensaku-build\release-dist\kensaku\            目录（绿色包，含部署脚本）
#   kensaku-build\release-dist\kensaku-<版本>-win-x64.zip
# 三个 exe 来自 release 构建目录，vcruntime140.dll 取自系统（app-local，CLI/daemon 需要）。
# 最后重算 SHA256SUMS.txt 并打印 zip 的 SHA-256。
#
# 用法：
#   pwsh -NoProfile -File packaging\package-kensaku.ps1
#   pwsh -NoProfile -File packaging\package-kensaku.ps1 -Version 1.0.20 -BinDir ..\kensaku-build\target-msvc\release

param(
    [string]$Version = '1.0.20',
    [string]$BinDir = '',
    [string]$DistRoot = ''
)
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
# 默认按“仓库的上一级”定位构建目录，换机器不用改脚本
$ws = Split-Path -Parent $repo
if (-not $BinDir) { $BinDir = Join-Path $ws 'kensaku-build\target-msvc\release' }
if (-not $DistRoot) { $DistRoot = Join-Path $ws 'kensaku-build\release-dist' }
$dist = Join-Path $DistRoot 'kensaku'
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force $dist | Out-Null

foreach ($exe in 'kensaku.exe', 'kensaku-cli.exe', 'kensaku-daemon.exe') {
    $src = Join-Path $BinDir $exe
    if (-not (Test-Path $src)) { throw "缺少 $src（先跑 release 构建）" }
    Copy-Item $src (Join-Path $dist $exe)
}
Copy-Item 'C:\Windows\System32\vcruntime140.dll' (Join-Path $dist 'vcruntime140.dll')
Copy-Item (Join-Path $repo 'packaging\README-dist.txt') (Join-Path $dist 'README.txt')
Copy-Item (Join-Path $repo 'packaging\install-kensaku.ps1') (Join-Path $dist 'install-kensaku.ps1')

$sums = foreach ($f in Get-ChildItem $dist -File | Where-Object Name -ne 'SHA256SUMS.txt' | Sort-Object Name) {
    '{0}  {1}' -f (Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLower(), $f.Name
}
Set-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt') -Value $sums -Encoding ASCII

$zip = Join-Path $DistRoot "kensaku-$Version-win-x64.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($dist, $zip,
    [System.IO.Compression.CompressionLevel]::Optimal, $true)

"{0}  {1}  ({2} bytes)" -f (Get-FileHash $zip).Hash, $zip, (Get-Item $zip).Length