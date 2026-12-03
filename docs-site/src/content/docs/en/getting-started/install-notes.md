---
title: Install notes
description: What to know about Gatekeeper on macOS, SmartScreen on Windows, and the Linux packages and AppImage.
---

The macOS and Windows builds are not signed yet, so the operating system may show a warning on first launch. You only need to do the steps below once.

## macOS

The build is not signed or notarized with an Apple Developer ID, so Gatekeeper blocks the first launch.

1. In Finder, right-click (or Control-click) EasyOffice in `/Applications`, choose `Open`, and choose `Open` again in the dialog.
2. On macOS 15, try to open the app once, then choose `Open Anyway` under `System Settings > Privacy & Security`.
3. If the app is reported as damaged, remove the quarantine attribute once.

```sh
xattr -dr com.apple.quarantine /Applications/EasyOffice.app
```

## Windows

The build has no code signature, so SmartScreen may show the "Windows protected your PC" warning. Choose `More info`, then `Run anyway`. If the browser blocks the download, choose `Keep` in the download list first.

To check the hash yourself, compare the output of the command below with [SHA256SUMS.txt](https://github.com/AquilaXk/easyoffice/releases/latest/download/SHA256SUMS.txt).

```powershell
Get-FileHash .\EasyOffice-windows-x64-setup.exe -Algorithm SHA256
```

## Linux

Prefer the native package for your distribution. The Korean input method and the WebKitGTK runtime are most stable when they come from the distribution. On arm64 Linux only the Ubuntu/Debian `.deb` is provided.

```sh
sudo apt install ./EasyOffice-linux-x64.deb   # Ubuntu, Debian
sudo dnf install ./EasyOffice-linux-x64.rpm   # Fedora
```

The AppImage needs no installation. Run `chmod +x EasyOffice-linux-x64.AppImage` first, and the `libfuse2` package must be present. On some Wayland and input-method setups, switching between Korean and English or showing the window can be unreliable, so use the AppImage only when you cannot use a native package.

The packages need glibc 2.35 or later and WebKitGTK 4.1 (Ubuntu 22.04 or later, Debian 12 or later).
