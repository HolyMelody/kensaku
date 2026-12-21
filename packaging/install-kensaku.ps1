# Kensaku 部署脚本：桌面/开始菜单快捷方式 + 索引守护进程登录自启
#
# 放在 kensaku.exe / kensaku-daemon.exe / kensaku-cli.exe 同一目录运行，
# 路径全部由脚本自身位置推出，解压到任何目录、任何账户都能用：
#
#   pwsh -NoProfile -File install-kensaku.ps1                 装（快捷方式 + daemon 登录自启）
#   pwsh -NoProfile -File install-kensaku.ps1 -NoAutostart     只放快捷方式
#   pwsh -NoProfile -File install-kensaku.ps1 -NoShortcut      只挂 daemon 自启
#   pwsh -NoProfile -File install-kensaku.ps1 -Uninstall       卸载（删快捷方式 + 自启，不删索引）
#
# 为什么自启的是 daemon 而不是界面：索引只能有一个写入者。daemon 是纯后台，
# 常驻约 60 MB，独占索引并回答 kensaku-cli / 豆包技能 / MCP 的查询，所以第一次
# 搜索就是热的（约 0.2 秒）；界面 kensaku.exe 用桌面快捷方式按需打开。
# 登录时通过 wscript 隐藏启动，不出黑框、不弹窗口。
#
# 数据不动：索引与配置在 %APPDATA%\kensaku（或 KENSAKU_DATA_DIR / portable 标记指定的目录）。

[CmdletBinding()]
param(
    [switch]$Uninstall,
    [switch]$NoShortcut,
    [switch]$NoAutostart
)

$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $PSCommandPath
$gui = Join-Path $here 'kensaku.exe'
$daemon = Join-Path $here 'kensaku-daemon.exe'
$cli = Join-Path $here 'kensaku-cli.exe'
$launcher = Join-Path $here 'start-kensaku-daemon.vbs'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runValue = 'Kensaku Daemon'
$shortcutName = 'Kensaku.lnk'

$desktop = [Environment]::GetFolderPath('Desktop')
$startMenuDir = Join-Path ([Environment]::GetFolderPath('Programs')) 'Kensaku'
$shortcutPaths = @(
    (Join-Path $desktop $shortcutName),
    (Join-Path $startMenuDir $shortcutName)
)

function New-Shortcut([string]$path, [string]$target, [string]$description) {
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($path)
    $link.TargetPath = $target
    $link.WorkingDirectory = Split-Path -Parent $target
    $link.Description = $description
    $link.IconLocation = "$target,0"
    $link.Save()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($shell) | Out-Null
}

function Daemon-Running {
    return [bool](Get-Process -Name 'kensaku-daemon' -ErrorAction SilentlyContinue)
}

if ($Uninstall) {
    foreach ($p in $shortcutPaths) {
        if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Force; "已删除快捷方式 $p" }
    }
    if ((Test-Path -LiteralPath $startMenuDir) -and -not (Get-ChildItem -LiteralPath $startMenuDir -Force)) {
        Remove-Item -LiteralPath $startMenuDir -Force
    }
    if (Get-ItemProperty -Path $runKey -Name $runValue -ErrorAction SilentlyContinue) {
        Remove-ItemProperty -Path $runKey -Name $runValue -Force
        "已移除登录自启（$runValue）"
    }
    if (Test-Path -LiteralPath $launcher) { Remove-Item -LiteralPath $launcher -Force; "已删除隐藏启动器 $launcher" }
    if (Daemon-Running) { Stop-Process -Name 'kensaku-daemon' -Force; "已停止索引守护进程" }
    "卸载完成（索引、配置都保留；删掉本目录即彻底清除程序）"
    return
}

foreach ($f in $gui, $daemon, $cli) {
    if (-not (Test-Path -LiteralPath $f)) {
        throw "找不到 $f。请把 install-kensaku.ps1 与三个 exe 放在同一目录后再运行。"
    }
}

if (-not $NoShortcut) {
    New-Item -ItemType Directory -Force -Path $startMenuDir | Out-Null
    foreach ($p in $shortcutPaths) {
        New-Shortcut -path $p -target $gui -description 'Kensaku：文件名 + 正文内容检索'
        "已创建快捷方式 $p"
    }
}

if (-not $NoAutostart) {
    # wscript + 窗口样式 0：控制台程序在登录时不闪黑框。
    $vbs = @'
' 由 install-kensaku.ps1 生成：隐藏启动 Kensaku 索引守护进程
Set sh = CreateObject("WScript.Shell")
sh.Run DAEMON_QUOTED_PATH, 0, False
'@
    $vbs = $vbs.Replace('DAEMON_QUOTED_PATH', ('"' + $daemon + '"'))
    Set-Content -LiteralPath $launcher -Value $vbs -Encoding ASCII
    $command = 'wscript.exe "{0}"' -f $launcher
    Set-ItemProperty -Path $runKey -Name $runValue -Value $command
    "已设置登录自启：$command"
}

if (-not (Daemon-Running)) {
    Start-Process -FilePath $daemon -WindowStyle Hidden
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 250
        if (Test-Path -LiteralPath (Join-Path $env:APPDATA 'kensaku\daemon.token')) { break }
    }
    "已启动索引守护进程"
}

$probe = & $cli state --json 2>$null | Out-String
if ($probe -match '"health"\s*:\s*"ok"') {
    "索引状态健康（health=ok）"
} else {
    "提示：索引状态未读到 ok，请运行 `"$cli`" doctor 查看原因"
}

"完成。数据目录：$env:APPDATA\kensaku"