<p align="center">
  <img src="assets/icon.png" width="112" height="112" alt="Kensaku" />
</p>

<h1 align="center">Kensaku <span title="kensaku = search, in Japanese">検索</span></h1>

<p align="center">
  <b>Find anything on your computer, the way you remember it.</b>
</p>

<p align="center">
  <a href="https://upstar.dev/r/yjid/kensaku"><picture><source media="(prefers-color-scheme: dark)" srcset="https://upstar.dev/badge/yjid/kensaku/day/windows-dark.svg"><img alt="Upstar: #1 Riser Of The Day in Windows, October 29, 2026" src="https://upstar.dev/badge/yjid/kensaku/day/windows.svg" width="250" height="55"></picture></a>
</p>

<p align="center">
  <a href="https://github.com/yjid/kensaku/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/yjid/kensaku?style=for-the-badge" /></a>
  <a href="https://github.com/yjid/kensaku/releases/latest"><img alt="Downloads" src="https://img.shields.io/github/downloads/yjid/kensaku/total?style=for-the-badge" /></a>
  <a href="https://github.com/yjid/kensaku/stargazers"><img alt="GitHub stars" src="https://img.shields.io/github/stars/yjid/kensaku?style=for-the-badge" /></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-111111?style=for-the-badge" /></a>
  <a href="https://github.com/yjid/kensaku/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/yjid/kensaku/ci.yml?branch=master&style=for-the-badge" /></a>
</p>

<p align="center">
  <img src="assets/hero.png" width="100%" alt="Kensaku, find anything on your computer" />
</p>

---

You don't remember the filename. You remember what was inside.

- The PDF about database indexing, saved as `notes-final-2.pdf`.
- The log line from the failed deploy, somewhere in a folder of logs.
- The screenshot with a CUDA error, which has no useful name at all.

Type what you remember. Kensaku searches names, text inside files, and meaning, then highlights the match. Press Enter to open it.

Kensaku runs on Windows, macOS, and Linux. It's free, open source (MIT), and nothing leaves your machine.

## Try this

- `invoice ext:pdf modified:30d`
- `screenshots from last week`
- `the PDF about indexing`
- `timeout content:"connection reset"`

## Why it's different

Most file search tools only look at names. Kensaku also reads inside your files, locally and instantly.

| | Kensaku | Everything | Listary | PowerToys Run |
|---|:---:|:---:|:---:|:---:|
| Filename search | ✅ | ✅ | ✅ | ✅ |
| Text inside PDF, Word, EPUB and more | ✅ | ❌ | ❌ | ❌ |
| Text inside screenshots (OCR) | ✅ | ❌ | ❌ | ❌ |
| Chinese, Japanese, Korean text | ✅ | ❌ | ❌ | ❌ |
| Search by meaning | ✅ | ❌ | ❌ | ❌ |
| Your AI agents can search it (MCP) | ✅ | ❌ | ❌ | ❌ |

## Features

- **Fast.** About 100,000 files in a few milliseconds. Results update as you type.
- **Reads everything.** PDFs, Office files, email, ebooks, 50+ code and data formats, and text in images.
- **Understands you.** Typos are fine. Say "big videos from last month" or "last Tuesday" and it gets it.
- **A launcher that gets out of the way.** Keep it in the tray, summon it with a keystroke, and open with Enter. Prefer a normal window? Switch to desktop app mode in Settings.
- **Preview before you open.** Press Space to look at PDFs, images, and text.
- **Your AI agents get eyes.** Claude, Cursor, and other MCP clients can search your index. Read-only, local, no cloud.
- **Private.** No account, no telemetry, no cloud search. Your index stays on your computer.
- **Looks good.** Light and dark themes, in English, Simplified Chinese, and Russian.

<p align="center">
  <img src="assets/search-dashboard.png" width="100%" alt="Kensaku search results" />
</p>

### Power user? Use the query language

```
type:pdf invoice       ext:md in:"~/Notes"     modified:7d
size:>10mb             path:"client/2026"      lang:rust
name:resume            content:"timeout"       -draft
```

Full reference: [docs/USAGE.md](docs/USAGE.md).

## Sampan Windows build（绿色包，一个文件夹）

本仓的 Sampan 分支把 Kensaku 压成 Windows 上的免安装绿色包：一个 zip，解压出来就是一个自包含文件夹（三个 exe + VC 运行库 + 文档），不需要安装器、不需要管理员权限、不写系统目录。

**和飞舟 Light 的分工：一个搜内容，一个搜名字**

Kensaku 配套的另一个产品是 **[飞舟 Light](https://gitee.com/xyh0817/Sampan)**：它搜**文件名和文件夹名**（全盘约 200 万条名称常驻内存，`Ctrl+F9` 呼出，单 exe 托盘常驻）；Kensaku 搜**文件里面的字**（全文 BM25 + 拼音简繁 + 容错，索引落盘约 2.5 GB）。二者独立可装，装一个也能用，一起装才是"名字 + 内容"都覆盖。

**装**

1. 下载：**[kensaku-1.0.20-win-x64.zip](https://github.com/HolyMelody/kensaku/releases/tag/sampan-v1.0.20)**（40,301,422 B，SHA-256 `8D09BDCB0C4D142016CF83007DD45F27CBF3A6D47B3B165EC5D09089A1B172FF`）。要自己出包：`pwsh -NoProfile -File packaging\package-kensaku.ps1`，产物在 `kensaku-build\release-dist\`。
2. 解压到任意可写目录，例如 `E:\app\Kensaku` 或 `%LOCALAPPDATA%\Programs\Kensaku`。不要在压缩包里直接运行。
3. 跑一次部署脚本（可选，推荐）：

   ```powershell
   pwsh -NoProfile -File install-kensaku.ps1              # 快捷方式 + 应用列表条目 + 守护进程登录自启
   pwsh -NoProfile -File install-kensaku.ps1 -NoAutostart  # 不挂自启
   pwsh -NoProfile -File install-kensaku.ps1 -Uninstall    # 卸载入口，索引与配置保留
   ```

4. 校验（可选）：包内 `SHA256SUMS.txt`。

**为什么自启的是守护进程不是界面**：索引同一时间只能有一个写入者。`kensaku-daemon` 无窗口常驻（空闲约 10 MB，扫盘峰值约 55 MB），独占索引并回答 GUI / `kensaku-cli` / MCP 的查询，所以第一次搜索就是热的（约 0.2 秒，冷启动 6 秒以上）；界面启动时自动接上同一个 daemon，关窗口不影响它继续扫。

**升级**：三个 exe 必须一起换（GUI / `kensaku-cli` / `kensaku-daemon`），数据目录（`%APPDATA%\kensaku`）不动。混用旧版会让 CLI 连不上 daemon。

**首次运行**若弹出 Windows「已保护你的电脑」，点 **更多信息 → 仍要运行**：本包没有代码签名证书。

**卸载**只清快捷方式、登录自启和 `HKCU\...\Uninstall\Kensaku` 条目；索引与配置留在 `%APPDATA%\kensaku`，要彻底清除再手动删程序目录和数据目录。

## Install

**[Download Kensaku](https://yjid.github.io/kensaku/)** for Windows, macOS, or Linux. The download page highlights the right build for your computer and shows the first-launch instructions.

**Or install from the terminal:**

```bash
curl -fsSL https://github.com/yjid/kensaku/releases/latest/download/install.sh | sh
```

**Windows**

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://github.com/yjid/kensaku/releases/latest/download/install.ps1 | iex"
```

Both install per user, so no admin prompt. Want to read the script first? Download it, check it, then run it with `--dry-run`. Manual downloads, system-wide installs, and uninstall steps are in [docs/INSTALL.md](docs/INSTALL.md).

**Scoop (Windows portable)**

```powershell
scoop bucket add kensaku https://github.com/yjid/kensaku.git
scoop install kensaku
```

Scoop verifies the portable ZIP's SHA-256; `kensaku.exe` inside is Authenticode-signed.
Scoop owns updates for this copy and preserves your settings and index across updates.
Quit Kensaku from the system tray before updating or uninstalling. The package
removes only its own Start-at-sign-in entry on uninstall.

**First run:** pick the folders to index, choose your exclusions, and pick launcher or desktop mode. Search works while the first scan runs.

**macOS note:** builds aren't notarized yet, so the first launch may need **System Settings → Privacy & Security → Open Anyway**.

### Build from source

```bash
git clone https://github.com/yjid/kensaku
cd kensaku
bun install
bun run tauri build
```

You'll need Rust (stable), Bun 1.1 or later, and your platform's webview libraries. Details are in [docs/INSTALL.md](docs/INSTALL.md).

## Command line and AI agents

`kensaku-cli` ships with every release.

```bash
kensaku-cli search "docker error"
kensaku-cli search "invoice" --ext pdf --since 30d
kensaku-cli search "resume" --json
```

To connect an MCP client, add this to its config:

```json
{
  "mcpServers": {
    "kensaku": { "command": "kensaku-cli", "args": ["mcp"] }
  }
}
```

Agents get read-only access and can't change your files. Guide: [docs/AGENTS.md](docs/AGENTS.md).

## Speed

On a 100,000-file index on Windows 11, a name search averages 18 ms, and about 3 ms with a tuned thread count. The in-memory file list for 100,000 files takes about 12 MB. Full method, hardware, and caveats are in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

## Privacy

- Search queries and file contents never leave your machine.
- The only outbound requests are update checks and optional OCR or model downloads.
- Hidden files, common build folders, and key files like `.pem` and `.key` are skipped by default.
- The index contains file names and extracted text, so don't sync it to a shared folder.

Full details: [docs/PRIVACY.md](docs/PRIVACY.md) and [SECURITY.md](SECURITY.md).

## Good to know

- Windows builds are code-signed. macOS builds aren't signed or notarized yet.
- Thumbnails are shown for images only. Documents and code show file-type icons.
- Windows gets the most real-world testing so far. macOS and Linux feedback is especially welcome.

Stuck on something? [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) and [docs/FAQ.md](docs/FAQ.md) cover the common ones.

## What's next

- **A glass theme and more customization.** [Vote](https://github.com/yjid/kensaku/discussions/36)
- **Launch apps too.** Type "term", open Terminal. [Vote](https://github.com/yjid/kensaku/discussions/37)
- **Optional internet search,** off by default and kept separate from local results. [Vote](https://github.com/yjid/kensaku/discussions/38)
- **macOS signing and notarization.** [Vote](https://github.com/yjid/kensaku/discussions/40)
- **Find similar images and related files.** [Vote](https://github.com/yjid/kensaku/discussions/39)

Ideas with real use cases get built first. Share yours in [Discussions](https://github.com/yjid/kensaku/discussions).

## Contributing

Kensaku is young and built by people who wanted a better launcher. Ways to help:

- **Break it.** Bug reports with steps to reproduce are the most useful thing you can send.
- **Add a format.** [docs/EXTRACTORS.md](docs/EXTRACTORS.md) shows how.
- **Improve search.** Ranking, typo handling, and translations.

For developers, the quick loop is `bun install`, `make dev`, and `make test`. The full guide is in [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md). Found a security issue? Report it privately through [SECURITY.md](SECURITY.md).

If Kensaku saves you time, a star helps other people find it.

If Kensaku saves you time, a star helps other people find it.

<p align="center">
  <a href="https://github.com/yjid/kensaku/stargazers">⭐ Star Kensaku on GitHub</a>
</p>

## Star history

[![Star History Chart](https://api.star-history.com/svg?repos=yjid/kensaku&type=Date)](https://star-history.com/#yjid/kensaku&Date)
