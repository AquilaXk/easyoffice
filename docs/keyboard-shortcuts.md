# 키보드 단축키

EasyOffice의 단축키 목록이다. macOS는 ⌘(Command), Windows와 Linux는 Ctrl을 쓴다. 표의 "Windows / Linux" 열은 같은 동작의 Ctrl 표기다.

출처는 소스 한 곳씩이다. 소스가 바뀌면 이 문서도 함께 고친다.

- 셸 공통 키: `crates/easyoffice-app/ui/ribbon-catalog.js`의 `WORKSPACE_SHORTCUT_BINDINGS`
- macOS 메뉴 막대 가속키: `crates/easyoffice-desktop/src/native_menu/`
- 한글 편집기에서 셸로 넘기는 키: `crates/easyoffice-app/ui/workspace-session.js`(`forwardFromEditor` 표시가 있는 항목)
- 한글 편집기 자체 키: `third_party/rhwp/rhwp-studio/src/command/shortcut-map.ts`

## 셸 공통

모든 모듈(문서·한글·시트·슬라이드·데이터베이스·보드·PDF)에서 쓴다. "데스크톱 앱만"은 설치형 앱 안에서만 묶이는 키다.

| 동작 | macOS | Windows / Linux | 비고 |
| --- | --- | --- | --- |
| 열기 | ⌘O | Ctrl+O | |
| 새로 만들기 | ⌘N | Ctrl+N | 데스크톱 앱만 |
| 창 닫기 | ⌘W | Ctrl+W | 데스크톱 앱만 |
| 끝내기 | ⌘Q | Ctrl+Q | 데스크톱 앱만 |
| 저장 | ⌘S | Ctrl+S | |
| 다른 이름으로 저장 | ⇧⌘S | Ctrl+Shift+S | |
| 최근 문서 | ⌥⌘O | Ctrl+Alt+O | |
| 되돌리기 | ⌘Z | Ctrl+Z | |
| 다시 실행 | ⇧⌘Z | Ctrl+Y, Ctrl+Shift+Z | macOS 메뉴는 ⇧⌘Z |
| 오려 두기 / 복사 / 붙이기 | ⌘X / ⌘C / ⌘V | Ctrl+X / Ctrl+C / Ctrl+V | macOS의 ⌘X·⌘C는 편집 메뉴 항목(PD-119)이 받아 한글 창에서는 편집기 명령으로, 다른 창에서는 페이지 명령(입력란이면 브라우저 편집 명령)으로 보낸다. ⌘V는 시스템 붙이기. Windows·Linux는 브라우저 기본 동작 |
| 명령 팔레트 | ⌘/ | Ctrl+/ | 참조 편집기와 같은 키. `/`만 눌러도 같은 동작(입력란 밖). 한글 창은 편집기 자체의 Ctrl+/가 편집기 팔레트를 연다 |
| 링크 | ⌘K | Ctrl+K | 문서·시트·슬라이드 창(사무 프로그램의 표준 키). 입력란 안에서는 그 입력란이 받음. 한글 창은 편집기 자체 키(Ctrl+K,H) |
| 찾기 | ⌘F | Ctrl+F | 문서·시트·슬라이드·PDF·BASE·BOARD: 찾기 대화상자(`#find-dialog`). 한글: 편집기 찾기. 변환기 등 그 밖: 명령 팔레트 |
| 이동 | ⌃G | Ctrl+G | 시트 창. macOS는 Control 키(⌘G는 다음 찾기라 쓰지 않는다) |
| 바꾸기 | ⌃H | Ctrl+H | 문서·시트·슬라이드·BASE(`PD-398`). macOS는 Control 키(⌘H는 시스템 숨기기라 쓰지 않는다). 한글은 편집기 자체 키(Ctrl+F2) |
| 굵게 | ⌘B | Ctrl+B | |
| 기울임 | ⌘I | Ctrl+I | |
| 밑줄 | ⌘U | Ctrl+U | |
| 아래 첨자 | ⌘= | Ctrl+= | 문서(`DOC`) `#doc-editor` 내부 전용(`PD-357`). 그 밖은 확대 |
| 위 첨자 | ⇧⌘= | Ctrl+Shift+= | 문서(`DOC`) `#doc-editor` 내부 전용(`PD-357`) |
| 확대 | ⌘= | Ctrl+=, Ctrl+Shift++ | |
| 축소 | ⌘- | Ctrl+- | |
| 100% 배율 | ⌘0 | Ctrl+0 | |
| 밝게/어둡게 전환 | ⌥⌘D | Ctrl+Alt+D | |
| 코파일럿 패널 열기/닫기 | ⇧⌘K | Ctrl+Shift+K | Pages 창에서는 주석 추가에 배정(`PD-400`) |
| 인쇄 | ⌘P | Ctrl+P | 데스크톱 앱. 문서·한글·시트·슬라이드·데이터베이스·보드·PDF 모듈 |
| 삽입/덮어쓰기 전환 | Insert | Insert | 입력란 밖, 해당 모듈이 처리 |

## 문서 (DOC)

문서 창에서 동작한다(`doc-pages.js`, `doc-format-tools.js`, `doc-text-case.js`, `PD-395`, `PD-400`).

| 동작 | macOS | Windows / Linux | 비고 |
| --- | --- | --- | --- |
| 페이지 나누기 | ⌘Enter | Ctrl+Enter | |
| 서식 복사 | ⇧⌘C | Ctrl+Shift+C | 데스크톱 앱만 |
| 서식 붙여넣기 | ⇧⌘V | Ctrl+Shift+V | |
| 선택하여 붙여넣기… | ⌥⌘V | Ctrl+Alt+V | 편집 메뉴(`paste-special`). 에디터 안에서만 잡는다(`doc-paste-special.js`, `PD-446`) |
| 대/소문자 바꾸기 순환 | Shift+F3 | Shift+F3 | 문서 창 전용(Pages 창 제외, `PD-400`) |

## Pages 창

`.pages` 문서 창(`eoDocFlavor="pages"`)에서만 동작하며 6종 모두 macOS 네이티브 메뉴(`MenuKind::Pages`, `items_pages.rs`)에 묶인다(`pages-commands.js`, `PD-399`, `PD-400`).

| 동작 | macOS | Windows / Linux | 비고 |
| --- | --- | --- | --- |
| 서체 윈도우 | ⌘T | Ctrl+T | 데스크톱 앱만 |
| 하이라이트 | ⇧⌘H | Ctrl+Shift+H | |
| 북마크… | ⌥⌘B | Ctrl+Alt+B | |
| 단어 수 보기 | ⇧⌘W | Ctrl+Shift+W | 데스크톱 앱만 |
| 보이지 않는 요소 보기(서식 기호) | ⇧⌘I | Ctrl+Shift+I | 데스크톱 앱만 |
| 주석 추가 | ⇧⌘K | Ctrl+Shift+K | 코파일럿 대신 주석 추가(`PD-400`) |

## 찾기·바꾸기 대화상자

문서·시트·데이터베이스·슬라이드·보드·PDF 모듈의 찾기 창(`#find-dialog`)이 열려 있을 때 쓴다. 대화상자가 키를 받는 동안 되돌리기·굵게 같은 페이지 단축키는 문서에 동작하지 않는다.

| 동작 | 키 |
| --- | --- |
| 다음 / 이전 일치 | Enter / Shift+Enter (단추 위는 제외, 조합 중 제외) |
| 바꾸기 | Enter (바꿀 내용 입력란) |
| 닫기 | Esc |

바꾸기는 Ctrl+H다. macOS에서는 ⌘H가 앱 숨기기라 Control 키(⌃H)만 받는다. 한글 창은 편집기 자체 키 Ctrl+F2를 그대로 쓴다.

## 도구 대화상자

찾기 외의 도구 대화상자(PDF 나누기·병합, 형광펜, 보안 검사, 문서 개요, 제품 정보 등)가 열려 있을 때 쓴다(참조 편집기와 같은 동작).

| 동작 | 키 |
| --- | --- |
| 닫기 | Esc |
| 기본 단추 누르기 | Enter (입력칸 밖) |

그 밖의 키는 대화상자 안에서만 처리하며 편집기 단축키로 넘기지 않는다. 대화상자 바깥(백드롭)을 눌러도 닫히지 않는다.

## 시트

시트 모듈에서만 동작한다. 물리 키(`ev.code`) 기준으로 한글 IME 상태에서도 동작하며 조합 중 입력은 건너뛴다(`crates/easyoffice-app/ui/sheet-input.js` · `sheet-shortcuts.js`, `PD-356`).

| 동작 | macOS | Windows / Linux | 비고 |
| --- | --- | --- | --- |
| 셀 서식… | ⌘1 | Ctrl+1 | |
| 취소선 | ⌘5 | Ctrl+5 | |
| 아래로 채우기 | ⌘D | Ctrl+D | 편집 ▸ 채우기 ▸ 아래쪽. 위쪽·왼쪽·계열…은 같은 메뉴에 있고 단축키가 없다(`PD-444`) |
| 오른쪽으로 채우기 | ⌘R | Ctrl+R | 편집 ▸ 채우기 ▸ 오른쪽 |
| 현재 날짜 삽입 | ⌘; | Ctrl+; | |
| 현재 시간 삽입 | ⇧⌘; | Ctrl+Shift+; | |
| 자동 합계 (`Σ`) | ⌥= | Alt+= | 시트 막대 메뉴(`MenuKind::Sheet`) 포함 |
| 선택하여 붙여넣기… | ⌥⌘V | Ctrl+Alt+V | 편집 메뉴(`edit:paste-special`) 포함(`sheet-input.js`) |
| 서식 복사 | ⇧⌘C | Ctrl+Shift+C | 데스크톱 앱만(`PD-400`) |
| 서식 붙여넣기 | ⇧⌘V | Ctrl+Shift+V | `PD-400` |
| 수식 표시 전환 | ⌃\` | Ctrl+\` | macOS도 Control 키(`PD-400`) |
| 메모 삽입 | Shift+F2 | Shift+F2 | 시트 막대 메뉴(`MenuKind::Sheet`) 포함 |
| 이름 붙여넣기… | F3 | F3 | 시트 막대 메뉴(`MenuKind::Sheet`) 포함(`PD-344`) |
| 피벗 테이블 새로 고침 | ⌥F5 | Alt+F5 | 피벗 테이블 안 활성 셀(`PD-255`) |
| 모든 시트 다시 계산 | F9 | F9 | 시트 막대 메뉴(`MenuKind::Sheet`) 포함 |
| 현재 시트 다시 계산 | Shift+F9 | Shift+F9 | 시트 막대 메뉴(`MenuKind::Sheet`) 포함 |
| 표 만들기 | ⌘T | Ctrl+T | 데스크톱 앱만, 시트 막대 메뉴(`MenuKind::Sheet`) 포함 |
| 다음 / 이전 시트 이동 | ⌥→ / ⌥←, ⌃PageDown / ⌃PageUp | Ctrl+PageDown / Ctrl+PageUp | `PD-291` |
| 시트 그룹 선택 확장 / 축소 | ⌥⇧→ / ⌥⇧←, ⌃⇧PageDown / ⌃⇧PageUp | Ctrl+Shift+PageDown / Ctrl+Shift+PageUp | `PD-346` |
| 열 전체 선택 | Ctrl+Space | Ctrl+Space | |
| 행 전체 선택 | Shift+Space | Shift+Space | |
| 자동 필터 전환 | ⇧⌘L | Ctrl+Shift+L | |
| 선택 범위 일괄 입력 | ⌘Enter | Ctrl+Enter | 단일 셀은 제자리 확정, 다중 셀/다중 범위는 상대 참조 이동과 함께 채움 |

## 슬라이드

슬라이드 모듈에서만 동작한다. 첫째·둘째 줄과 캔버스 개체 클립보드(`slide-clipboard.js`, `PD-357`)·그룹(`PD-394`)·서식 복사(`PD-398`)는 입력란·`#slide-presenter-notes`·인라인 편집(`contenteditable`) 밖에서만 잡는다.

| 동작 | 키 |
| --- | --- |
| 처음부터 슬라이드 쇼 | F5 |
| 현재 슬라이드부터 슬라이드 쇼 | Shift+F5 |
| 슬라이드 위로 이동(썸네일 목록 안) | Alt+↑ (macOS는 ⌥↑) |
| 슬라이드 아래로 이동(썸네일 목록 안) | Alt+↓ (macOS는 ⌥↓) |
| 슬라이드 지우기(썸네일 목록 안) | Delete |
| 캔버스 개체 잘라내기 / 복사 / 붙여넣기 / 복제 | ⌘X / ⌘C / ⌘V / ⌘D (Ctrl+X / Ctrl+C / Ctrl+V / Ctrl+D) |
| 개체 그룹 / 그룹 해제 | ⌥⌘G / ⇧⌥⌘G (Windows·Linux는 Ctrl+G / Ctrl+Shift+G, `PD-394`) |
| 글꼴 크기 크게 / 작게(선택한 글자 또는 선택한 개체 전체, 인라인 편집 중에도 동작, `PD-443`) | ⇧⌘> / ⇧⌘< (Ctrl+Shift+> / Ctrl+Shift+<) |
| 개체 서식 복사 / 서식 붙여넣기 | ⇧⌘C / ⇧⌘V (Ctrl+Shift+C / Ctrl+Shift+V, 복사는 데스크톱 앱만, `PD-398`) |
| 애니메이션 복사 끝내기(도구줄 단추를 두 번 눌러 계속 붙이는 중) | Esc (`PD-445`. 애니메이션 복사·선택 창·사용자 지정 슬라이드 쇼·구역·대/소문자 바꾸기·모든 서식 지우기·다시 설정은 메뉴 항목이고 키는 없다) |
| 사용자 지정 슬라이드 쇼 재생 중 | 슬라이드 쇼와 같은 키(→·↓·Space 다음, ←·↑ 이전, Home·End 쇼의 처음·끝, Esc 끝, `PD-445`) |

## 보드(BOARD)

보드 모듈에서 캔버스 노드·연결선 편집 시 입력란·인라인 편집(`contenteditable`) 밖에서 동작한다(`board-style-bar.js`, `PD-357`).

| 동작 | 키 |
| --- | --- |
| 선택 요소·내부 연결선 잘라내기 / 복사 / 붙여넣기 / 복제 | ⌘X / ⌘C / ⌘V / ⌘D (Ctrl+X / Ctrl+C / Ctrl+V / Ctrl+D) |
| 선택 요소 지우기 | Delete / Backspace |

## macOS 메뉴 막대

macOS 메뉴 막대(`crates/easyoffice-desktop/src/native_menu/`)에 묶인 가속키는 위 모듈별 표와 모두 같다(`table:cell-select`의 옛 `⌥⌘T`는 공식 `Ctrl+Alt+T` 새 탭과 겹쳐 `PD-396`에서 제거했다).

Windows와 Linux는 앱 창 안의 메뉴 줄을 쓰므로 편집 키(복사 등)는 편집기가 처리한다.

## 한글 편집기

HWP·HWPX 편집기(rhwp-studio)가 자체로 처리하는 키다. 편집기에 입력 포커스가 있을 때만 동작한다. 아래 표에서 Ctrl은 macOS에서 ⌘, Alt는 ⌥이다. 한글 IME 상태에서도 같은 물리 키로 동작한다.

핵심 항목만 적었다. 전체는 `shortcut-map.ts`에 있다.

| 분류 | 동작 | 키 |
| --- | --- | --- |
| 편집 | 전체 선택 | Ctrl+A |
| 편집 | 지우기 | Ctrl+E |
| 편집 | 모양 복사 | Alt+C |
| 파일 | 새 문서 | Alt+N |
| 서식 | 글자 모양 | Alt+L |
| 서식 | 문단 모양 | Alt+T |
| 서식 | 스타일 | F6 |
| 서식 | 글꼴 크기 키우기 / 줄이기 | Alt+Shift+E / Alt+Shift+R, Ctrl+] / Ctrl+[ |
| 서식 | 줄 간격 줄이기 / 늘리기 | Alt+Shift+A / Alt+Shift+Z |
| 서식 | 장평 줄이기 / 늘리기 | Alt+Shift+J / Alt+Shift+K |
| 서식 | 자간 줄이기 / 늘리기 | Alt+Shift+N / Alt+Shift+W |
| 정렬 | 왼쪽 | Ctrl+Shift+L |
| 정렬 | 양쪽 | Ctrl+Shift+M |
| 정렬 | 오른쪽 | Alt+Shift+H |
| 정렬 | 가운데 | Alt+Shift+C |
| 정렬 | 배분 | Alt+Shift+D |
| 쪽 | 쪽 설정 | F7 |
| 쪽 | 쪽 나누기 | Ctrl+Enter |
| 쪽 | 단 나누기 | Ctrl+Shift+Enter |
| 쪽 | 단 설정 | Ctrl+Alt+Enter |
| 검색 | 찾기 | Ctrl+F |
| 검색 | 찾아 바꾸기 | Ctrl+F2 |
| 검색 | 다시 찾기 | Ctrl+L |
| 검색 | 쪽 이동 | Alt+G |
| 입력 | 문자표 | Alt+F10 |
| 입력 | 날짜/시간 문자열 / 코드 / 형식 | Ctrl+K,D / Ctrl+K,C / Ctrl+K,F (PD-447) |
| 입력 | 필드 입력 | Ctrl+K,E (PD-447) |
| 서식 | 개요 번호 모양 | Ctrl+K,O (PD-447) |
| 서식 | 개요 적용/해제 | Ctrl+Insert (PD-452) |
| 표 | 표 나누기 / 표 붙이기 | Ctrl+N,A / Ctrl+N,Z (Ctrl+M,A / Ctrl+M,Z도 된다, PD-447) |
| 표 | 줄/칸 추가 | Alt+Enter |
| 표 | 줄/칸 지우기 | Alt+Delete |
| 표 | 왼쪽에 칸 추가하기 | Alt+Insert |
| 표 | 블록 평균 | Ctrl+Shift+A |
| 표 | 블록 곱 | Ctrl+Shift+P |
| 보기 | 도구 상자 | Ctrl+F1 |

한글 편집기 안에서 셸로 넘어가는 키는 열기, 새로 만들기, 닫기, 끝내기, 저장, 다른 이름으로 저장, 최근 문서, 인쇄다(PDF로 저장하기에는 키가 없다. 공식 Ctrl+E는 편집기의 지우기, PD-396). 명령 팔레트(Ctrl+/)와 하이퍼링크(Ctrl+K)는 넘기지 않고 편집기가 자체 키로 처리한다. 위 "셸 공통" 표의 동작이 실행된다. Ctrl 조합만 넘기고 입력한 글자는 넘기지 않는다.
