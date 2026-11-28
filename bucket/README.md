# Kensaku Scoop bucket

This directory is a [Scoop](https://scoop.sh) bucket for Kensaku's Windows
portable build. It supports x64 and ARM64 and uses the portable ZIPs from
[GitHub Releases](https://github.com/yjid/kensaku/releases); each contains an
Authenticode-signed `kensaku.exe`.

```powershell
scoop bucket add kensaku https://github.com/yjid/kensaku.git
scoop install kensaku
```

No administrator rights are required. Kensaku needs the system WebView2 runtime,
which is preinstalled on current Windows 10/11 installations.

## Updates and data

```powershell
scoop update kensaku
```

Quit Kensaku from the system tray before updating. Scoop owns updates for this
portable copy; Kensaku's in-app updater stays disabled.

Settings, the index, OCR state, and downloaded models live in Scoop's persistent
`data` directory and survive updates. `scoop uninstall kensaku` removes the app
and its Start-at-sign-in entry but keeps that data. To delete the data too, quit
Kensaku and run:

```powershell
scoop uninstall -p kensaku
```

Scoop's WebView2 profile under `%LOCALAPPDATA%\com.gochi.kensaku` is shared with
other Kensaku installs and is not removed by the package.

## Maintainers

`kensaku.json` tracks the latest published stable release. It may intentionally
lag `package.json` while a release is in progress, but it must never be newer.
CI runs `node tools/check-scoop-manifest.mjs` to validate its shape and URLs
against the manifest version, and the Windows job parses both PowerShell hooks.

After promoting a stable release, run Scoop's checker against the manifest path:

```powershell
& "$(scoop prefix scoop)\bin\checkver.ps1" bucket/kensaku.json -u
```

Confirm that it updated the version, both portable ZIP URLs, and both hashes
from `SHA256SUMS`, then run the local check and commit the manifest. Test
install, update, uninstall, and purge on Windows before publishing the bucket
update.
