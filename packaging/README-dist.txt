Kensaku 1.0.20（Sampan 分支 · LC-28 分发）— Windows x64
=====================================================

目录内容
--------
  kensaku.exe          图形界面主程序（前端资源已内嵌，离线可用）
  kensaku-cli.exe      命令行：search / state / index / mcp / serve / connect
  kensaku-daemon.exe   可选的常驻索引守护进程（CLI / MCP 可经它查询；不运行也能用）
  vcruntime140.dll     VC++ 运行库（供 kensaku-cli.exe / kensaku-daemon.exe 使用，随附即用）
  README.txt           本文件
  SHA256SUMS.txt       以上 exe 与 dll 的 SHA-256

安装
----
  1. 把整个目录解压到任意可写目录（例如 %LOCALAPPDATA%\Programs\kensaku 或 E:\Apps\kensaku）；
     不要在压缩包里直接运行。
  2. 双击 kensaku.exe，按提示完成首次设置向导（选择要索引的文件夹 → 排除项 →
     OCR 可选 → 窗口模式/外观 → 首次扫描 → 完成）。
  3. 想要「桌面图标 + 不用冷启动」就跑一次部署脚本（不需要管理员权限）：

       pwsh -NoProfile -File install-kensaku.ps1               桌面/开始菜单快捷方式 + 应用列表条目 + 守护进程登录自启
       pwsh -NoProfile -File install-kensaku.ps1 -NoAutostart   只要快捷方式和应用列表条目
       pwsh -NoProfile -File install-kensaku.ps1 -NoShortcut    只挂守护进程自启
       pwsh -NoProfile -File install-kensaku.ps1 -Uninstall     撤掉快捷方式、自启、应用列表条目，索引与配置都保留

     装完会在系统里留下三处可见入口：
       * 桌面「Kensaku」图标
       * 开始菜单「Kensaku」文件夹（Kensaku / 卸载 Kensaku）
       * 「设置 → 应用 → 已安装的应用」里的 Kensaku 1.0.20（可直接点卸载）
     卸载只清程序入口（快捷方式、自启、wscript 启动器、注册表条目），索引和配置留在
     %APPDATA%\kensaku 不动；要彻底清除再手动删掉本目录与数据目录。

     为什么自启的是 kensaku-daemon 而不是界面：索引同一时间只能有一个写入者。daemon 是
     无窗口后台进程（常驻约 40–60 MB），独占索引并回答 GUI / kensaku-cli / MCP / 豆包技能的
     查询，所以第一次搜索就是热的（约 0.2 秒，冷启动要 6 秒以上）。界面 kensaku.exe 用桌面
     快捷方式按需打开，启动时自动接上同一个 daemon（本包 Windows 构建已支持；daemon 起不来
     才退回界面自建索引），关窗口也不影响 daemon 继续扫。
     自启写在当前用户 HKCU\...\Run，值名 "Kensaku Daemon"，经 wscript 隐藏启动，登录时不闪黑框。

运行依赖
--------
  * WebView2 Runtime（界面必需）
      Windows 11：系统已自带，无需安装。
      Windows 10 ：一般已随 Microsoft Edge 安装；若启动后窗口空白、不出现，或系统提示缺少
                   WebView2，请安装 Microsoft Edge WebView2 Evergreen Runtime (x64)：
                     https://developer.microsoft.com/microsoft-edge/webview2/
                   下载「Evergreen Bootstrapper」安装后重新打开 kensaku.exe。
  * Visual C++ 运行库（按文件不同）
      kensaku.exe（GUI）：导入表只含 api-ms-win-crt-*（Windows 10/11 自带的通用 CRT）与
        系统 DLL，不需要 VCRUNTIME140.dll / MSVCP140.dll，无需另装。
      kensaku-cli.exe / kensaku-daemon.exe：导入 VCRUNTIME140.dll。本目录已随附
        vcruntime140.dll（app-local 加载，不用安装，请勿删除）。若该文件被删或被安全
        软件隔离，命令行会报缺少 VCRUNTIME140.dll，此时安装「Microsoft Visual C++
        2015-2022 Redistributable (x64)」即可：
           https://aka.ms/vs/17/release/vc_redist.x64.exe
  * 其余组件全部内置：SQLite、Tantivy、ONNX Runtime、拼音与简繁表；不需要 .NET、Java 或 Python。
  * OCR（识别图片文字）默认关闭，开启后需在设置中下载引擎模型包（PP-OCRv6 约 6 MB /
    Indra OCR 约 27 MB），Tesseract 需自行安装。可选神经语义模型约 29.5 MB，需另行下载。

数据目录
--------
  默认：%APPDATA%\kensaku（即 C:\Users\<用户名>\AppData\Roaming\kensaku）
  解析优先级：
    1. 环境变量 KENSAKU_DATA_DIR（非空即用，原样使用）
    2. 便携模式：exe 同目录存在名为 portable 或 kensaku.portable 的文件 → .\data
    3. %APPDATA%\kensaku；仅当该目录尚不存在且系统盘剩余 < 10 GiB、另有卷剩余 ≥ 10 GiB 时，
       新装会改为 <该卷>\KensakuData
  已存在的数据目录永不自动迁移；剩余空间 < 2 GiB 时日志会告警。
  升级只需替换 exe，数据目录（config.json / metadata.db / index / thumbs / 日志）保持不动。

命令行（可选）
--------------
  kensaku-cli.exe --help
  kensaku-cli.exe state --json
  kensaku-cli.exe search "关键词" --json --limit 10
  kensaku-cli.exe index --json
  设置环境变量 KENSAKU_CLI_TIMING=1 后，CLI 会在 stderr 输出各阶段耗时（stdout 的 JSON 不受影响）。

完整说明见仓库 docs\使用说明.md。