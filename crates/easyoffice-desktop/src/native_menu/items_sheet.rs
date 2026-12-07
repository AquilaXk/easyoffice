//! The cell shift dialogs, the zoom to the selection and the trace arrows came with PD-448; 오류 검사, 수식 계산, 조사식 창 and the 병합하고 가운데 맞춤 gallery with PD-454.
//! The items of the spreadsheet window's menu bar that came with PD-400 (`items.rs` is at its line ceiling): the 지우기
//! list, 서식 복사 and 서식 붙여넣기, 수식 표시; and the 채우기 list and 눈금선 of PD-444. Each runs the page menu item `data-sheet-act="<act>"` of the same name, as
//! the `sa!` items of `items.rs` do.

use super::items::item;
use super::MenuItemSpec;

macro_rules! sa {
    ($id:literal, $label:literal, $act:literal) => {
        item($id, $label, None, concat!("sheet-act:", $act))
    };
}

macro_rules! cf {
    ($label:literal, $action:literal) => {
        item(
            concat!("format:cf-", $action),
            $label,
            None,
            concat!("sheet-cf:", $action),
        )
    };
}

pub const SHEET_ITEMS: &[MenuItemSpec] = &[
    cf!("보다 큼…", "quick-greater"),
    cf!("보다 작음…", "quick-less"),
    cf!("다음 값의 사이에 있음…", "quick-between"),
    cf!("같음…", "quick-equal"),
    cf!("텍스트 포함…", "quick-text"),
    cf!("발생 날짜…", "quick-date"),
    cf!("중복 값…", "quick-dup"),
    cf!("기타 규칙…", "more-highlight"),
    cf!("상위 10개 항목…", "quick-top"),
    cf!("상위 10%…", "quick-top-percent"),
    cf!("하위 10개 항목…", "quick-bottom"),
    cf!("하위 10%…", "quick-bottom-percent"),
    cf!("평균 초과…", "quick-above"),
    cf!("평균 미만…", "quick-below"),
    cf!("기타 규칙…", "more-top"),
    cf!("파랑 그라데이션 데이터 막대", "bar-grad-blue"),
    cf!("녹색 그라데이션 데이터 막대", "bar-grad-green"),
    cf!("빨강 그라데이션 데이터 막대", "bar-grad-red"),
    cf!("주황 그라데이션 데이터 막대", "bar-grad-orange"),
    cf!("하늘색 그라데이션 데이터 막대", "bar-grad-lightblue"),
    cf!("보라 그라데이션 데이터 막대", "bar-grad-purple"),
    cf!("파랑 단색 데이터 막대", "bar-solid-blue"),
    cf!("녹색 단색 데이터 막대", "bar-solid-green"),
    cf!("빨강 단색 데이터 막대", "bar-solid-red"),
    cf!("주황 단색 데이터 막대", "bar-solid-orange"),
    cf!("하늘색 단색 데이터 막대", "bar-solid-lightblue"),
    cf!("보라 단색 데이터 막대", "bar-solid-purple"),
    cf!("기타 규칙…", "more-bar"),
    cf!("녹색 - 노랑 - 빨강 색조", "scale-gyr"),
    cf!("빨강 - 노랑 - 녹색 색조", "scale-ryg"),
    cf!("녹색 - 흰색 - 빨강 색조", "scale-gwr"),
    cf!("빨강 - 흰색 - 녹색 색조", "scale-rwg"),
    cf!("파랑 - 흰색 - 빨강 색조", "scale-bwr"),
    cf!("빨강 - 흰색 - 파랑 색조", "scale-rwb"),
    cf!("흰색 - 빨강 색조", "scale-wr"),
    cf!("빨강 - 흰색 색조", "scale-rw"),
    cf!("녹색 - 흰색 색조", "scale-gw"),
    cf!("흰색 - 녹색 색조", "scale-wg"),
    cf!("녹색 - 노랑 색조", "scale-gy"),
    cf!("노랑 - 녹색 색조", "scale-yg"),
    cf!("기타 규칙…", "more-scale"),
    cf!("화살표 3개", "icons-3arrows"),
    cf!("회색 화살표 3개", "icons-3arrowsgray"),
    cf!("삼각형 3개", "icons-3triangles"),
    cf!("회색 화살표 4개", "icons-4arrowsgray"),
    cf!("화살표 4개", "icons-4arrows"),
    cf!("회색 화살표 5개", "icons-5arrowsgray"),
    cf!("화살표 5개", "icons-5arrows"),
    cf!("신호등 3개", "icons-3trafficlights1"),
    cf!("신호등(속 빈 원) 3개", "icons-3trafficlights2"),
    cf!("표지 3개", "icons-3signs"),
    cf!("신호등 4개", "icons-4trafficlights"),
    cf!("빨강에서 검정 4개", "icons-4redtoblack"),
    cf!("기호 3개", "icons-3symbols"),
    cf!("기호(굵게) 3개", "icons-3symbols2"),
    cf!("깃발 3개", "icons-3flags"),
    cf!("별 3개", "icons-3stars"),
    cf!("등급 막대 4개", "icons-4rating"),
    cf!("등급 막대 5개", "icons-5rating"),
    cf!("4분면 5개", "icons-5quarters"),
    cf!("상자 5개", "icons-5boxes"),
    cf!("기타 규칙…", "more-icons"),
    cf!("새 규칙…", "new"),
    cf!("선택한 셀에서 규칙 지우기", "clear-selection"),
    cf!("전체 시트에서 규칙 지우기", "clear-sheet"),
    cf!("이 표에서 규칙 지우기", "clear-table"),
    cf!("이 피벗 테이블에서 규칙 지우기", "clear-pivot"),
    cf!("규칙 관리…", "manage"),
    sa!("format:row-height", "행 높이…", "row-height"),
    sa!("format:row-autofit", "행 높이 자동 맞춤", "row-autofit"),
    sa!("format:col-width", "열 너비…", "col-width"),
    sa!("format:col-autofit", "열 너비 자동 맞춤", "col-autofit"),
    item(
        "format:cell-format",
        "셀 서식…",
        Some("CmdOrCtrl+1"),
        "sheet-numfmt:dialog",
    ),
    sa!("sheet:insert-picture", "그림", "insert-picture"),
    sa!("sheet:note-insert", "메모 삽입", "note-insert"),
    sa!(
        "sheet:note-toggle-all",
        "메모 표시/숨기기",
        "note-toggle-all"
    ),
    sa!("sheet:view-formula-bar", "수식 입력줄", "view-formula-bar"),
    sa!("sheet:view-headings", "머리글", "view-headings"),
    sa!("sheet:freeze-first-row", "첫 행 고정", "freeze-first-row"),
    sa!("sheet:freeze-first-col", "첫 열 고정", "freeze-first-col"),
    sa!("sheet:freeze-clear", "틀 고정 취소", "freeze-clear"),
    sa!("sheet:tab-insert", "시트 삽입", "tab-insert"),
    sa!("sheet:tab-delete", "시트 삭제", "tab-delete"),
    sa!("sheet:tab-rename", "시트 이름 바꾸기", "tab-rename"),
    sa!("sheet:tab-move-copy", "시트 이동/복사…", "tab-move-copy"),
    sa!("sheet:tab-hide", "시트 숨기기", "tab-hide"),
    sa!("sheet:tab-unhide", "시트 숨기기 취소…", "tab-unhide"),
    sa!("sheet:link-remove", "하이퍼링크 제거", "link-remove"),
    sa!("sheet:name-define", "이름 정의…", "name-define"),
    sa!("sheet:name-manage", "이름 관리자", "name-manage"),
    sa!("sheet:calc-auto", "자동", "calc-auto"),
    sa!(
        "sheet:calc-auto-no-table",
        "데이터 테이블을 제외한 자동",
        "calc-auto-no-table"
    ),
    sa!("sheet:calc-manual", "수동", "calc-manual"),
    sa!("sheet:calc-now", "지금 계산", "calc-now"),
    sa!("sheet:calc-sheet", "시트 계산", "calc-sheet"),
    sa!("sheet:protect", "시트 보호", "sheet-protect"),
    sa!(
        "sheet:protect-workbook",
        "통합 문서 보호",
        "workbook-protect"
    ),
    sa!("sheet:protect-ranges", "범위 편집 허용", "range-allow"),
    sa! { "sheet:name-create", "선택 영역에서 만들기…", "name-create" },
    sa!("sheet:name-paste", "이름 붙여넣기…", "name-paste"),
    sa!("sheet:page-setup", "페이지 설정…", "page-setup"),
    sa!("sheet:break-insert", "페이지 나누기 삽입", "break-insert"),
    sa!("sheet:break-remove", "페이지 나누기 제거", "break-remove"),
    sa! { "sheet:break-reset", "모든 페이지 나누기 원래대로", "break-reset" },
    sa!("sheet:print-area-set", "인쇄 영역 설정", "print-area-set"),
    sa! { "sheet:print-area-clear", "인쇄 영역 해제", "print-area-clear" },
    sa!("sheet:group", "그룹", "group"),
    sa!("sheet:ungroup", "그룹 해제", "ungroup"),
    sa!("sheet:hide-detail", "세부 정보 숨기기", "hide-detail"),
    sa!("sheet:show-detail", "세부 정보 표시", "show-detail"),
    sa!("sheet:outline-clear", "윤곽 지우기", "outline-clear"),
    sa!("sheet:subtotal", "부분합…", "subtotal"),
    sa!("sheet:row-insert-above", "시트 행 삽입", "row-insert-above"),
    sa!("sheet:col-insert-left", "시트 열 삽입", "col-insert-left"),
    sa!("sheet:row-delete", "시트 행 삭제", "row-delete"),
    sa!("sheet:col-delete", "시트 열 삭제", "col-delete"),
    sa!("sheet:row-hide", "행 숨기기", "row-hide"),
    sa!("sheet:row-unhide", "행 숨기기 취소", "row-unhide"),
    sa!("sheet:col-hide", "열 숨기기", "col-hide"),
    sa!("sheet:col-unhide", "열 숨기기 취소", "col-unhide"),
    sa!("sheet:tab-color", "탭 색…", "tab-color"),
    sa!("sheet:merge", "셀 병합", "merge"),
    sa!("sheet:unmerge", "셀 병합 해제", "unmerge"),
    sa!("sheet:sort", "사용자 지정 정렬…", "sort-dialog"),
    item(
        "sheet:filter",
        "필터",
        Some("CmdOrCtrl+Shift+L"),
        "sheet-act:filter-toggle",
    ),
    sa!("sheet:filter-reapply", "다시 적용", "filter-reapply"),
    sa!("sheet:filter-clear", "필터 지우기", "filter-clear"),
    sa!(
        "sheet:remove-duplicates",
        "중복된 항목 제거…",
        "dedupe-dialog"
    ),
    sa!("sheet:text-to-columns", "텍스트 나누기…", "text-to-columns"),
    sa!("sheet:fill-down", "아래쪽", "fill-down"),
    sa!("sheet:fill-right", "오른쪽", "fill-right"),
    sa!("sheet:fill-up", "위쪽", "fill-up"),
    sa!("sheet:fill-left", "왼쪽", "fill-left"),
    sa!("sheet:fill-series", "계열…", "fill-series"),
    sa!("sheet:view-gridlines", "눈금선", "view-gridlines"),
    sa!("sheet:clear-all", "모두 지우기", "clear-all"),
    sa!("sheet:clear-formats", "서식 지우기", "clear-formats"),
    sa!("sheet:clear-contents", "내용 지우기", "clear-contents"),
    sa!("sheet:clear-notes", "메모 지우기", "clear-notes"),
    sa!("sheet:clear-links", "하이퍼링크 지우기", "clear-links"),
    sa!("sheet:format-painter", "서식 복사", "format-painter"),
    sa!("sheet:format-paste", "서식 붙여넣기", "format-paste"),
    sa!("sheet:view-formulas", "수식 표시", "view-formulas"),
    sa!("sheet:adv-filter", "고급 필터…", "adv-filter"),
    sa!("sheet:goal-seek", "목표값 찾기…", "goal-seek"),
    sa!(
        "sheet:scenario-manager",
        "시나리오 관리자…",
        "scenario-manager"
    ),
    sa!("sheet:data-table", "데이터 테이블…", "data-table"),
    sa!("sheet:solver", "해 찾기…", "solver"),
    sa!("sheet:flash-fill", "빠른 채우기", "flash-fill"),
    sa!("sheet:consolidate", "통합…", "consolidate"),
    sa!("sheet:spark-line", "꺾은선형", "spark-line"),
    sa!("sheet:spark-column", "열", "spark-column"),
    sa!("sheet:spark-winloss", "승패", "spark-winloss"),
    sa!("sheet:cell-styles", "셀 스타일…", "cell-styles"),
    sa!("sheet:insert-textbox", "텍스트 상자", "insert-textbox"),
    sa!("sheet:cell-insert", "셀 삽입…", "cell-insert"),
    sa!("sheet:cell-delete", "셀 삭제…", "cell-delete"),
    sa!(
        "sheet:zoom-selection",
        "선택 영역 확대/축소",
        "zoom-selection"
    ),
    sa!(
        "sheet:trace-precedents",
        "참조되는 셀 추적",
        "trace-precedents"
    ),
    sa!(
        "sheet:trace-dependents",
        "참조하는 셀 추적",
        "trace-dependents"
    ),
    sa!("sheet:trace-clear", "연결선 제거", "trace-clear"),
    sa!("sheet:error-check", "오류 검사…", "error-check"),
    sa!("sheet:formula-eval", "수식 계산…", "formula-eval"),
    sa!("sheet:watch-window", "조사식 창", "watch-window"),
    sa!("sheet:merge-center", "병합하고 가운데 맞춤", "merge-center"),
    sa!("sheet:merge-across", "전체 병합", "merge-across"),
    sa!("sheet:select-objects", "개체 선택", "select-objects"),
    sa!("sheet:select-pane", "선택 창…", "select-pane"),
    sa!(
        "sheet:arrange-select-pane",
        "선택 창…",
        "arrange-select-pane"
    ),
    sa!(
        "sheet:obj-bring-front",
        "맨 앞으로 가져오기",
        "obj-bring-front"
    ),
    sa!(
        "sheet:obj-bring-forward",
        "앞으로 가져오기",
        "obj-bring-forward"
    ),
    sa!(
        "sheet:obj-send-backward",
        "뒤로 보내기",
        "obj-send-backward"
    ),
    sa!("sheet:obj-send-back", "맨 뒤로 보내기", "obj-send-back"),
    sa!("sheet:obj-align-left", "왼쪽 맞춤", "obj-align-left"),
    sa!("sheet:obj-align-center", "가운데 맞춤", "obj-align-center"),
    sa!("sheet:obj-align-right", "오른쪽 맞춤", "obj-align-right"),
    sa!("sheet:obj-align-top", "위쪽 맞춤", "obj-align-top"),
    sa!("sheet:obj-align-middle", "중간 맞춤", "obj-align-middle"),
    sa!("sheet:obj-align-bottom", "아래쪽 맞춤", "obj-align-bottom"),
    sa!(
        "sheet:obj-distribute-h",
        "가로 간격을 동일하게",
        "obj-distribute-h"
    ),
    sa!(
        "sheet:obj-distribute-v",
        "세로 간격을 동일하게",
        "obj-distribute-v"
    ),
    sa!("sheet:obj-group", "그룹", "obj-group"),
    sa!("sheet:obj-ungroup", "그룹 해제", "obj-ungroup"),
    sa!("sheet:obj-regroup", "다시 그룹", "obj-regroup"),
    sa!(
        "sheet:obj-rotate-right",
        "오른쪽으로 90° 회전",
        "obj-rotate-right"
    ),
    sa!(
        "sheet:obj-rotate-left",
        "왼쪽으로 90° 회전",
        "obj-rotate-left"
    ),
    sa!("sheet:obj-flip-h", "좌우 대칭", "obj-flip-h"),
    sa!("sheet:obj-flip-v", "상하 대칭", "obj-flip-v"),
    sa!("sheet:page-background", "배경…", "page-background"),
    sa!(
        "sheet:page-background-clear",
        "배경 삭제",
        "page-background-clear"
    ),
    sa!("sheet:view-normal", "기본", "view-normal"),
    sa!(
        "sheet:view-page-break-preview",
        "페이지 나누기 미리 보기",
        "view-page-break-preview"
    ),
    sa!(
        "sheet:view-page-layout",
        "페이지 레이아웃",
        "view-page-layout"
    ),
    sa!(
        "sheet:insert-pivot-chart",
        "피벗 차트…",
        "insert-pivot-chart"
    ),
    sa!("sheet:insert-equation", "수식…", "insert-equation"),
    sa!("sheet:theme", "테마…", "sheet-theme"),
    sa!("sheet:forecast-sheet", "예측 시트…", "forecast-sheet"),
    sa!("sheet:data-analysis", "데이터 분석…", "data-analysis"),
];
