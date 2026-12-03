---
title: 설치 유의사항
description: macOS Gatekeeper, Windows SmartScreen, Linux 패키지와 AppImage 사용 시 알아둘 것.
---

macOS와 Windows 빌드는 아직 서명하지 않았습니다. 그래서 처음 실행할 때 운영체제가 경고를 띄울 수 있습니다. 아래 절차는 한 번만 하면 됩니다.

## macOS

Apple Developer ID로 서명·공증하지 않아 처음 실행할 때 Gatekeeper가 막습니다.

1. Finder에서 `/Applications`의 EasyOffice를 우클릭(또는 Control-클릭)해 `열기`를 고르고, 대화상자에서 다시 `열기`를 누릅니다.
2. macOS 15에서는 한 번 열기를 시도한 뒤 `시스템 설정 > 개인정보 보호 및 보안`에서 `그래도 열기`를 누릅니다.
3. 앱이 손상되었다고 표시되면 격리 속성을 한 번 제거합니다.

```sh
xattr -dr com.apple.quarantine /Applications/EasyOffice.app
```

## Windows

코드 서명이 없어 SmartScreen에서 "Windows의 PC 보호" 경고가 뜰 수 있습니다. `추가 정보`를 누른 뒤 `실행`을 고릅니다. 브라우저가 다운로드를 막으면 다운로드 목록에서 먼저 `유지`를 고릅니다.

해시를 직접 확인하려면 아래 명령의 결과를 [SHA256SUMS.txt](https://github.com/AquilaXk/easyoffice/releases/latest/download/SHA256SUMS.txt)와 비교합니다.

```powershell
Get-FileHash .\EasyOffice-windows-x64-setup.exe -Algorithm SHA256
```

## Linux

배포판에 맞는 네이티브 패키지를 먼저 쓰세요. 한글 입력기와 WebKitGTK 런타임은 배포판이 제공하는 것을 쓸 때 가장 안정적입니다. arm64 Linux는 Ubuntu/Debian 계열 `.deb`만 제공합니다.

```sh
sudo apt install ./EasyOffice-linux-x64.deb   # Ubuntu, Debian
sudo dnf install ./EasyOffice-linux-x64.rpm   # Fedora
```

AppImage는 설치가 필요 없습니다. `chmod +x EasyOffice-linux-x64.AppImage` 뒤에 실행하며 `libfuse2` 패키지가 있어야 합니다. 일부 Wayland·IME 환경에서는 한영 전환이나 창 표시가 불안정할 수 있어, 네이티브 패키지를 쓸 수 없을 때만 권장합니다.

패키지는 glibc 2.35 이상과 WebKitGTK 4.1이 필요합니다(Ubuntu 22.04 이상, Debian 12 이상).
