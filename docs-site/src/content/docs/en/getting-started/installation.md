---
title: Installation
description: Where to get the EasyOffice installers and what to know on first launch.
---

EasyOffice is a desktop app for macOS, Windows and Linux. The links below go straight to the file of the latest release. File names carry no version, so the links stay the same when a new release ships.

## Download

| Platform | File |
| --- | --- |
| macOS (Apple Silicon, M1 and later) | [`EasyOffice-macos-arm64.dmg`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-arm64.dmg) |
| macOS (Intel) | [`EasyOffice-macos-x64.dmg`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-x64.dmg) |
| Windows (x64) | [`EasyOffice-windows-x64-setup.exe`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-windows-x64-setup.exe) |
| Linux (x64, Ubuntu / Debian, `.deb`) | [`EasyOffice-linux-x64.deb`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.deb) |
| Linux (x64, Fedora / openSUSE, `.rpm`) | [`EasyOffice-linux-x64.rpm`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.rpm) |
| Linux (x64, no install) | [`EasyOffice-linux-x64.AppImage`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.AppImage) |
| Linux (arm64, Ubuntu / Debian, `.deb`) | [`EasyOffice-linux-arm64.deb`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-arm64.deb) |

The full list of releases is on [GitHub Releases](https://github.com/AquilaXk/easyoffice/releases).

:::note
The macOS and Windows builds are not signed yet. If a warning appears on first launch, follow the [install notes](/en/getting-started/install-notes/).
:::

## Which file for my Mac

Open the Apple menu at the top left and choose `About This Mac`. If the chip name starts with Apple M, take the Apple Silicon file. If it says Intel, take the Intel file.

## Verify the download

You can compare a downloaded file with [SHA256SUMS.txt](https://github.com/AquilaXk/easyoffice/releases/latest/download/SHA256SUMS.txt). All checksums are in that one file.

## Installing on Linux

Prefer the native package for your distribution.

```sh
sudo apt install ./EasyOffice-linux-x64.deb   # Ubuntu, Debian
sudo dnf install ./EasyOffice-linux-x64.rpm   # Fedora
```

The packages need glibc 2.35 or later and WebKitGTK 4.1 (Ubuntu 22.04 or later, Debian 12 or later). On arm64 Linux only the Ubuntu/Debian `.deb` is provided. The notes about the AppImage are in the [install notes](/en/getting-started/install-notes/) (Linux tab).

## First launch

- Started without arguments, the app shows a home screen with eight kinds of new documents, an open button and cards for recent documents.
- One document is one window. New documents, opening, recent documents and drag and drop all open in a new window. Opening a file that is already open brings its window to the front.
- Open files with `Open…` in the File menu or by dragging them in. The app identifies the format from the magic bytes at the start of the file, not from the extension, and loads it into the matching window: document, Hangul, sheet, slide or PDF.
- Closing a window with unsaved changes asks Save, Don't save or Cancel. Undo, autosave and the modified mark belong to each window.
- Saving writes back to the file you opened, in the same format. If another program changed the file while it was open, the app asks before overwriting. Save As and saving in another format use the save dialog.
