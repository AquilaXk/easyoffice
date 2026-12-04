<p align="center">
  <img src="crates/easyoffice-desktop/icons/icon.png" alt="EasyOffice 아이콘" width="88" height="88" />
</p>

<h1 align="center">EasyOffice</h1>

<p align="center">
  <strong>문서·시트·슬라이드·PDF·한글을 한 앱에서 여는 오프라인 올인원 오피스</strong>
  <br />
  macOS · Windows · Linux에서 실행하는 Rust 엔진 + Tauri v2 데스크톱 앱
  <br />
  <a href="#다운로드"><b>다운로드 ↓</b></a>
</p>

<p align="center">
  <img src="docs-site/public/media/clips/hero.gif" alt="시트 창에서 표를 입력하고 합계 수식을 채운 뒤 차트를 넣는 화면 녹화" width="840" />
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-windows-x64-setup.exe"><img src="docs/images/download-windows.svg" alt="Windows 다운로드" height="48" /></a>
  &nbsp;
  <a href="https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-arm64.dmg"><img src="docs/images/download-macos.svg" alt="macOS 다운로드" height="48" /></a>
  &nbsp;
  <a href="https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.deb"><img src="docs/images/download-linux.svg" alt="Linux 다운로드" height="48" /></a>
  <br />
  <sub>macOS 버튼은 Apple Silicon(M1 이후)용입니다. Intel Mac은 <a href="https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-x64.dmg">Intel Mac용 다운로드</a>를 받으세요. Linux 버튼은 x64 <code>.deb</code>이며 <code>.rpm</code>·<code>AppImage</code>·ARM64 빌드는 아래 표에 있습니다.</sub>
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/easyoffice/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/AquilaXk/easyoffice/ci.yml?branch=main&amp;label=CI&amp;style=flat-square" alt="CI" /></a>
  <a href="https://github.com/AquilaXk/easyoffice/releases/latest"><img src="https://img.shields.io/github/v/release/AquilaXk/easyoffice?label=Release&amp;style=flat-square" alt="Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-blue?style=flat-square" alt="License Apache-2.0" /></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-555?style=flat-square" alt="Platforms" />
  <a href="https://github.com/sponsors/AquilaXk"><img src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&amp;logo=githubsponsors&amp;label=Sponsors" alt="GitHub Sponsors" /></a>
</p>

<p align="center">
  <a href="#다운로드"><b>다운로드</b></a> ·
  <a href="#성능"><b>성능</b></a> ·
  <a href="#문서"><b>문서</b></a>
</p>

## 주요 기능

- **오프라인 처리** — 문서 처리는 모두 로컬에서 실행합니다. 네트워크는 코파일럿 요청과 하루 1회 업데이트 확인에만 씁니다.
- **문서** — `DOCX`, `DOC`, `ODT`, `RTF`, `MD`, `TXT` 편집과 Pages(`.pages`) 읽기·실험적 쓰기
- **시트** — 내장 함수 314종, 피벗, 차트, 조건부 서식 (`XLSX`, `XLS`, `ODS`, `CSV`, `TSV`)
- **슬라이드** — 글상자·도형·그림·표·차트 개체 편집과 발표자 보기 (`PPTX`, `PPT`, `PPSX`, `ODP`)
- **PDF** — 보기, 주석, 쪽 편집, 원본 객체 보존 저장
- **한글** — `HWP` (5.0 OLE2), `HWPX` (KS X 6101), `HWT`, `HWTX` 열기와 편집. 파싱과 렌더링은 [rhwp](https://github.com/edwardkim/rhwp) 기반입니다.
- **BASE** — 표·관계·수식과 데이터시트·보드·일정 보기를 갖춘 관계형 데이터베이스 (`.eobase`)
- **BOARD** — 도형·글·그림·차트·연결선을 놓는 무한 캔버스 (`.eoboard`)
- **코파일럿** — 앱에 모델을 내장하지 않고, 등록한 AI 모델 서버에 연결하는 채팅 패널
- **변환** — 20종 포맷 사이의 변환과 일괄 변환
- **데스크톱 통합** — Rust 엔진 위의 [Tauri](https://tauri.app) v2 셸이 파일 열기·저장·PDF 내보내기·인쇄·파일 연결을 맡습니다.

포맷별 읽기·쓰기·보존 범위와 상한은 [docs/format-support.md](docs/format-support.md), 기능 명세는 [docs/product-spec.md](docs/product-spec.md)에 있습니다.

## 화면

실제 앱 창을 녹화하고 캡처한 화면입니다(라이트·다크 테마를 따라갑니다). 사진을 누르면 해당 기능 문서로 이동합니다. 시연 영상은 [웹사이트](https://aquilaxk.github.io/easyoffice/)에서 볼 수 있습니다.

<table>
  <tr>
    <td width="50%"><a href="https://aquilaxk.github.io/easyoffice/features/document/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/doc-dark.png" /><img src="docs-site/public/media/shots/doc-light.png" alt="제목과 본문, 글머리 목록을 쓴 문서 창" /></picture></a><br /><sub><b>문서</b> · 글 입력과 서식</sub></td>
    <td width="50%"><a href="https://aquilaxk.github.io/easyoffice/features/sheet/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/sheet-dark.png" /><img src="docs-site/public/media/shots/sheet-light.png" alt="표, 합계 수식과 막대 차트가 있는 시트 창" /></picture></a><br /><sub><b>시트</b> · 수식과 차트</sub></td>
  </tr>
  <tr>
    <td><a href="https://aquilaxk.github.io/easyoffice/features/slide/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/slide-dark.png" /><img src="docs-site/public/media/shots/slide-light.png" alt="제목, 글, 차트가 있는 슬라이드 창" /></picture></a><br /><sub><b>슬라이드</b> · 글과 차트</sub></td>
    <td><a href="https://aquilaxk.github.io/easyoffice/features/pdf/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/pdf-dark.png" /><img src="docs-site/public/media/shots/pdf-light.png" alt="PDF 스튜디오에서 연 PDF 문서" /></picture></a><br /><sub><b>PDF</b> · 보기와 주석</sub></td>
  </tr>
  <tr>
    <td><a href="https://aquilaxk.github.io/easyoffice/features/hwp/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/hwp-dark.png" /><img src="docs-site/public/media/shots/hwp-light.png" alt="한글 창에서 연 HWP 문서의 표지" /></picture></a><br /><sub><b>한글</b> · HWP 열기와 편집</sub></td>
    <td><a href="https://aquilaxk.github.io/easyoffice/features/base-board/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/base-dark.png" /><img src="docs-site/public/media/shots/base-light.png" alt="가져온 작업 목록을 데이터시트로 보여 주는 BASE 창" /></picture></a><br /><sub><b>BASE</b> · 데이터시트 보기</sub></td>
  </tr>
  <tr>
    <td><a href="https://aquilaxk.github.io/easyoffice/features/base-board/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/board-dark.png" /><img src="docs-site/public/media/shots/board-light.png" alt="도형과 연결선, 차트를 놓은 BOARD 캔버스" /></picture></a><br /><sub><b>BOARD</b> · 무한 캔버스</sub></td>
    <td><a href="https://aquilaxk.github.io/easyoffice/features/copilot/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/copilot-dark.png" /><img src="docs-site/public/media/shots/copilot-light.png" alt="문서 옆에 연 코파일럿 패널" /></picture></a><br /><sub><b>코파일럿</b> · 채팅 패널</sub></td>
  </tr>
  <tr>
    <td><a href="https://aquilaxk.github.io/easyoffice/features/convert/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/convert-dark.png" /><img src="docs-site/public/media/shots/convert-light.png" alt="Markdown 파일을 DOCX로 바꾼 포맷 변환기 결과" /></picture></a><br /><sub><b>변환</b> · 포맷 변환기</sub></td>
    <td><a href="https://aquilaxk.github.io/easyoffice/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs-site/public/media/shots/home-dark.png" /><img src="docs-site/public/media/shots/home-light.png" alt="모듈 선택 카드가 놓인 EasyOffice 홈 화면" /></picture></a><br /><sub><b>홈</b> · 모듈 선택</sub></td>
  </tr>
</table>

## 다운로드

| 플랫폼 | 다운로드 |
| --- | --- |
| macOS (Apple Silicon, M1 이후) | [`EasyOffice-macos-arm64.dmg`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-arm64.dmg) |
| macOS (Intel) | [`EasyOffice-macos-x64.dmg`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-macos-x64.dmg) |
| Windows (x64) | [`EasyOffice-windows-x64-setup.exe`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-windows-x64-setup.exe) |
| Linux (x64, Ubuntu / Debian, `.deb`) | [`EasyOffice-linux-x64.deb`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.deb) |
| Linux (x64, Fedora / openSUSE, `.rpm`) | [`EasyOffice-linux-x64.rpm`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.rpm) |
| Linux (x64, 무설치) | [`EasyOffice-linux-x64.AppImage`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-x64.AppImage) |
| Linux (arm64, Ubuntu / Debian, `.deb`) | [`EasyOffice-linux-arm64.deb`](https://github.com/AquilaXk/easyoffice/releases/latest/download/EasyOffice-linux-arm64.deb) |

> [!NOTE]
> macOS와 Windows 빌드는 아직 서명하지 않았습니다. 처음 실행할 때 경고가 뜨면 아래 [설치 유의사항](#설치-유의사항)을 따르세요.

Mac은 화면 왼쪽 위 Apple 메뉴의 `이 Mac에 관하여`에서 칩이 Apple M으로 시작하면 Apple Silicon, Intel이면 Intel 파일을 받습니다. 내려받은 파일은 [SHA256SUMS.txt](https://github.com/AquilaXk/easyoffice/releases/latest/download/SHA256SUMS.txt)와 대조해 무결성을 확인할 수 있으며 전체 릴리스 목록은 [GitHub Releases](https://github.com/AquilaXk/easyoffice/releases)에 있습니다.

## 설치 유의사항

<details>
<summary><strong>macOS (Gatekeeper 허용 및 격리 속성 제거)</strong></summary>

macOS 빌드는 아직 Apple Developer ID로 서명·공증하지 않아 처음 실행할 때 Gatekeeper가 막습니다. 한 번만 허용하면 됩니다.

1. Finder에서 `/Applications`의 EasyOffice를 우클릭(또는 Control-클릭)해 `열기`를 고르고 대화상자에서 다시 `열기`를 누릅니다.
2. macOS 15에서는 한 번 열기를 시도한 뒤 `시스템 설정 > 개인정보 보호 및 보안`에서 `그래도 열기`를 누릅니다.
3. 앱이 손상되었다고 표시되면 격리 속성을 한 번 제거합니다.

```sh
xattr -dr com.apple.quarantine /Applications/EasyOffice.app
```

</details>

<details>
<summary><strong>Windows (SmartScreen 경고 및 해시 검증)</strong></summary>

Windows 빌드는 아직 코드 서명되지 않아 SmartScreen에서 "Windows의 PC 보호" 경고가 뜰 수 있습니다. `추가 정보`를 누른 뒤 `실행`을 선택합니다. 브라우저가 다운로드를 막으면 다운로드 목록에서 먼저 `유지`를 선택합니다.

해시를 직접 확인하려면 아래 명령 결과를 [SHA256SUMS.txt](https://github.com/AquilaXk/easyoffice/releases/latest/download/SHA256SUMS.txt)와 비교합니다.

```powershell
Get-FileHash .\EasyOffice-windows-x64-setup.exe -Algorithm SHA256
```

</details>

<details>
<summary><strong>Linux (배포판 패키지 설치 및 AppImage 주의사항)</strong></summary>

Linux에서는 배포판에 맞는 네이티브 패키지를 우선 사용해 주세요. 한글 입력기와 WebKitGTK 런타임은 배포판이 제공하는 것을 쓸 때 가장 안정적입니다. arm64 Linux는 Ubuntu/Debian 계열 `.deb`만 제공합니다.

```sh
sudo apt install ./EasyOffice-linux-x64.deb   # Ubuntu, Debian
sudo dnf install ./EasyOffice-linux-x64.rpm   # Fedora
```

AppImage는 설치가 필요 없지만 `chmod +x EasyOffice-linux-x64.AppImage` 뒤에 실행하며 `libfuse2` 패키지가 있어야 합니다. 일부 Wayland·IME 환경에서는 한영 전환이나 창 표시가 불안정할 수 있어 네이티브 패키지를 쓸 수 없을 때만 권장합니다. 패키지는 glibc 2.35 이상과 WebKitGTK 4.1이 필요합니다(Ubuntu 22.04 이상, Debian 12 이상).

</details>

## 성능

Apple M4 Pro release 빌드 실측 수치입니다. 주요 수치는 아래와 같습니다.

| 항목 | 측정 경로 | EasyOffice 실측 | 비교 기준 / 비고 |
| --- | --- | ---: | --- |
| HWP → PDF 내보내기 (`biz_plan.hwp`, 6쪽) | `bench-run.mjs` (§4.1 / §2.1) | **67 ms** (§4.1 최적화 전 `81 ms`) | §2.1 참조 앱 `710 ms` 대비 **8.8~10.7배** (§2.1 우리 `80 ms` 기준) |
| HWP → PDF 내보내기 (`kps-ai.hwp`, 77쪽) | `bench-run.mjs` (§4.1 / §2.1) | **700 ms** (§4.1 최적화 전 `864 ms`) | §2.1 참조 앱 `11,389 ms` 대비 **7.7~14배** (§2.1 우리 `798 ms` 기준) |
| HWP → PDF 내보내기 (합성 300쪽) | `bench-run.mjs` (§4.1 / §2.1) | **1,194 ms** (§4.1 최적화 전 `1,399 ms`) | §2.1 참조 앱 `97,410 ms` 대비 **약 67~70배** (§2.1 우리 `1,462 ms` 기준) |
| 하드웨어 CRC-32 (`crc32_hardware_1mib`) | `--self-test` (§7.2) | **108 µs** | 기준 구현 `2,180 µs` 대비 **19.95배** |

<details>
<summary><b>전체 측정 기록</b></summary>

`HWP → PDF 내보내기`는 `scripts/bench-run.mjs` (`--suite hwp`/`synthetic`, 5회 중앙값, Rust `1.98.1`), 엔진 경로는 `cargo run --release -p easyoffice-app -- --self-test`(3회 중앙값, Rust `1.93.1`) 기준입니다. 전체 측정 조건과 회귀 비교는 [성능 문서](docs/performance.md)에 있습니다.

| 항목 | 측정 경로 | EasyOffice 실측 | 비교 기준 / 비고 |
| --- | --- | ---: | --- |
| HWP → PDF 내보내기 (`biz_plan.hwp`, 6쪽) | `bench-run.mjs` (§4.1 / §2.1) | **67 ms** (§4.1 최적화 전 `81 ms`) | §2.1 참조 앱 `710 ms` 대비 **8.8~10.7배** (§2.1 우리 `80 ms` 기준) |
| HWP → PDF 내보내기 (`kps-ai.hwp`, 77쪽) | `bench-run.mjs` (§4.1 / §2.1) | **700 ms** (§4.1 최적화 전 `864 ms`) | §2.1 참조 앱 `11,389 ms` 대비 **7.7~14배** (§2.1 우리 `798 ms` 기준) |
| HWP → PDF 내보내기 (합성 300쪽) | `bench-run.mjs` (§4.1 / §2.1) | **1,194 ms** (§4.1 최적화 전 `1,399 ms`) | §2.1 참조 앱 `97,410 ms` 대비 **약 67~70배** (§2.1 우리 `1,462 ms` 기준) |
| 하드웨어 CRC-32 (`crc32_hardware_1mib`) | `--self-test` (§7.2) | **108 µs** | 기준 구현 `2,180 µs` 대비 **19.95배** |
| Deflate/Zlib 왕복 (`deflate_zlib_roundtrip`) | `--self-test` (§7.2) | **45 µs** | 기준 구현 `250 µs` 대비 **5.91배** |
| 시트 증분 재계산 (`sheet_recalc_10k_rows`, 5만 셀) | `--self-test` (§7.2) | **4,235 µs** | 기준 구현 `26,791 µs` 대비 **6.31배** |
| DOCX 왕복 (`docx_to_docx_1mb`) | `--self-test` (§7.3) | **10.6 ms** | 1 MB 문서 파싱·직렬화 |
| XLSX 10만 셀 왕복 (`xlsx_100k_cells_pack_unpack`) | `--self-test` (§7.3) | **44.6 ms** | 10만 셀 생성·압축·복원 |

</details>

## 개발하기

<details>
<summary><b>빌드·실행·검증 명령</b></summary>

```sh
node scripts/checkout-rhwp.mjs && node scripts/build-hwp-studio.mjs   # 한글 편집기 번들 준비
cargo run -p easyoffice-desktop                                        # 데스크톱 셸 실행
cargo run -p easyoffice-app -- --self-test                             # 엔진 자체 시험과 벤치마크
```

Rust는 `.github/rust-toolchain-version`의 `1.93.1`, Node.js는 `.nvmrc`의 `22`를 씁니다. 저장소 검증 게이트는 아래와 같습니다.

```sh
node scripts/check-repo-hygiene.mjs
node --test scripts/test-*.mjs
cargo fmt --all -- --check
cargo clippy --workspace --exclude easyoffice-desktop --all-targets -- -D warnings
cargo test --workspace --exclude easyoffice-desktop
cargo run -p easyoffice-app -- --self-test
```

플랫폼별 패키지 빌드와 오픈소스 이식 규칙은 [개발 문서](docs/DEVELOPMENT.md)에서 확인할 수 있습니다.

</details>

## 문서

- [개발 문서](docs/DEVELOPMENT.md): 개발 환경, CI/CD, 패키지 빌드, 오픈소스 이식 절차
- [아키텍처](docs/architecture.md): 크레이트 구성, 엔진·데스크톱 셸 경계
- [제품 명세](docs/product-spec.md): 앱별 기능과 단축키
- [포맷 지원](docs/format-support.md): 20종 포맷의 읽기·쓰기·보존 범위와 입력 상한
- [성능](docs/performance.md): 벤치마크 측정 방법과 최적화 기록
- [디자인 시스템](docs/design-system.md): WebUI 토큰과 창 크롬 규격
- [정책 결정](docs/policy-decisions.md): 설계 결정과 기본값 변경 이력

## 문제 신고

버그 신고와 기능 요청은 [이슈 양식](https://github.com/AquilaXk/easyoffice/issues/new/choose)으로 받습니다. 질문·사용법·아이디어 토론은 [Discussions](https://github.com/AquilaXk/easyoffice/discussions)에 올려 주세요. PR은 받지 않습니다. 자세한 내용은 [CONTRIBUTING.md](CONTRIBUTING.md), 보안 취약점은 [SECURITY.md](SECURITY.md)를 참고하세요.

## 후원

EasyOffice는 무료 오픈소스입니다. 후원금은 개발 시간과 테스트 비용에 쓰입니다. [github.com/sponsors/AquilaXk](https://github.com/sponsors/AquilaXk)

### 후원해 주신 분들

아직 없습니다 — [후원하기](https://github.com/sponsors/AquilaXk)

## 라이선스 및 출처

EasyOffice는 [rhwp](https://github.com/edwardkim/rhwp)(MIT)를 기반으로 합니다. HWP 엔진을 공개해 주신 개발자분께 감사드립니다. 가져다 쓴 코드의 출처와 라이선스 전문은 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)에 있습니다.

이 프로젝트 자체 코드는 [Apache-2.0](LICENSE) 라이선스로 배포합니다.
