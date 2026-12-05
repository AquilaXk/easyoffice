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

pub const SHEET_ITEMS: &[MenuItemSpec] = &[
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
];
