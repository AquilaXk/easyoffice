---
title: 설치
description: EasyOffice 설치 파일을 받는 곳과 처음 실행할 때 알아둘 것.
---

EasyOffice는 macOS, Windows, Linux용 데스크톱 앱입니다. 아래 링크는 릴리스의 최신 파일로 바로 연결됩니다. 파일 이름에 버전이 없어서 새 릴리스가 나와도 링크가 그대로입니다.

## 다운로드

| 플랫폼 | 파일 |
| --- | --- |
| macOS (Apple Silicon, M1 이후) | [`EasyOffice-macos-arm64.dmg`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-arm64.dmg) |
| macOS (Intel) | [`EasyOffice-macos-x64.dmg`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-x64.dmg) |
| Windows (x64) | [`EasyOffice-windows-x64-setup.exe`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-windows-x64-setup.exe) |
| Linux (x64, Ubuntu / Debian, `.deb`) | [`EasyOffice-linux-x64.deb`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.deb) |
| Linux (x64, Fedora / openSUSE, `.rpm`) | [`EasyOffice-linux-x64.rpm`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.rpm) |
| Linux (x64, 무설치) | [`EasyOffice-linux-x64.AppImage`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.AppImage) |
| Linux (arm64, Ubuntu / Debian, `.deb`) | [`EasyOffice-linux-arm64.deb`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-arm64.deb) |

전체 릴리스 목록은 [GitHub Releases](https://github.com/AquilaXk/easyoffice/releases)에 있습니다.

:::note
macOS와 Windows 빌드는 아직 서명하지 않았습니다. 처음 실행할 때 경고가 뜨면 [설치 유의사항](/getting-started/install-notes/)을 따르세요.
:::

## 내 Mac에 맞는 파일

화면 왼쪽 위 Apple 메뉴의 `이 Mac에 관하여`에서 칩을 확인합니다. 칩 이름이 Apple M으로 시작하면 Apple Silicon 파일, Intel이면 Intel 파일을 받습니다.

## 파일 무결성 확인

내려받은 파일은 [SHA256SUMS.txt](https://github.com/AquilaXk/easyoffice/releases/latest/download/SHA256SUMS.txt)와 대조해 확인할 수 있습니다. 체크섬은 이 파일 하나에 모여 있습니다.

## Linux 설치

배포판에 맞는 네이티브 패키지를 먼저 쓰세요.

```sh
sudo apt install ./EasyOffice-linux-x64.deb   # Ubuntu, Debian
sudo dnf install ./EasyOffice-linux-x64.rpm   # Fedora
```

패키지는 glibc 2.35 이상과 WebKitGTK 4.1이 필요합니다(Ubuntu 22.04 이상, Debian 12 이상). arm64 Linux는 Ubuntu/Debian 계열 `.deb`만 제공합니다. AppImage에 관한 주의는 [설치 유의사항](/getting-started/install-notes/)의 Linux 탭에 있습니다.

## 처음 실행

- 인수 없이 실행하면 홈 화면이 뜹니다. 새 문서 8종, 열기, 최근 문서 카드가 있습니다.
- 문서 하나가 창 하나입니다. 새 문서, 열기, 최근 문서, 끌어 놓기는 새 창에서 열립니다. 같은 파일을 다시 열면 이미 열린 창이 앞으로 옵니다.
- 파일 메뉴의 `열기…`나 끌어 놓기로 파일을 엽니다. 확장자가 아니라 파일 앞부분의 매직 바이트로 형식을 판별해 문서, 한글, 시트, 슬라이드, PDF 중 맞는 창에 불러옵니다.
- 저장하지 않은 창을 닫으면 저장 / 저장 안 함 / 취소를 묻습니다. 실행 취소, 자동 저장, 수정 상태는 창마다 따로 관리합니다.
- 저장은 열었던 파일에 같은 형식으로 덮어씁니다. 열어 둔 사이 다른 프로그램이 파일을 바꿨으면 덮어쓸지 묻습니다. 다른 이름으로 저장과 다른 형식 저장은 저장 대화상자를 씁니다.
