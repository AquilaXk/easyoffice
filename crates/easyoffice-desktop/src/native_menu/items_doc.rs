//! Word-processor and shared office native menu items kept outside `items.rs` (`PD-417`, `PD-420`).

use super::items::item;
use super::MenuItemSpec;

macro_rules! sc {
    ($id:literal, $label:literal, $cmd:literal) => {
        item($id, $label, None, concat!("studio-cmd:", $cmd))
    };
}

pub const DOC_ITEMS: &[MenuItemSpec] = &[
    // 파일 / 도구
    sc!("file:doc-properties", "문서 속성…", "doc-properties"),
    sc!("file:doc-encrypt", "암호로 암호화…", "doc-encrypt"),
    sc!("file:doc-options", "옵션", "doc-options"),
    sc!(
        "file:doc-template-new",
        "서식 파일로 새로 만들기…",
        "doc-template-new"
    ),
    sc!("tool:doc-compare", "문서 비교…", "doc-compare"),
    sc!("tool:doc-review-accept", "변경 내용 수락", "review-accept"),
    sc!("tool:doc-review-reject", "변경 내용 거부", "review-reject"),
    sc!("tool:doc-review-prev", "이전 변경 내용", "review-prev"),
    sc!("tool:doc-review-next", "다음 변경 내용", "review-next"),
    // 편집
    sc!("edit:doc-paste-keep", "원본 서식 유지", "paste-keep-source"),
    sc!("edit:doc-paste-merge", "서식 병합", "paste-merge"),
    sc!("edit:doc-paste-picture", "그림", "paste-picture"),
    sc!("edit:doc-paste-text", "텍스트만 유지", "paste-text-only"),
    // Ctrl+Alt+V (⌥⌘V) is the editor's own key (`doc-paste-special.js`), so the native item carries no accelerator.
    sc!(
        "edit:doc-paste-special",
        "선택하여 붙여넣기…",
        "paste-special"
    ),
    // 보기
    sc!("view:doc-reading", "읽기 모드", "view-reading"),
    sc!("view:doc-multipage", "여러 페이지", "view-multipage"),
    sc!("view:doc-fullscreen", "전체 화면", "view-fullscreen"),
    // 삽입
    sc!("insert:doc-textbox", "텍스트 상자", "insert-textbox"),
    sc!("insert:doc-wordart", "WordArt…", "insert-wordart"),
    sc!(
        "insert:doc-form-control",
        "양식 컨트롤…",
        "insert-form-control"
    ),
    sc!("insert:doc-equation", "새 수식 삽입", "insert-equation"),
    sc!(
        "insert:doc-eq-circle-area",
        "원의 넓이",
        "insert-equation-preset-circle-area"
    ),
    sc!(
        "insert:doc-eq-binomial",
        "이항 정리",
        "insert-equation-preset-binomial"
    ),
    sc!(
        "insert:doc-eq-quadratic",
        "이차 공식",
        "insert-equation-preset-quadratic"
    ),
    sc!(
        "insert:doc-eq-pythagorean",
        "피타고라스 정리",
        "insert-equation-preset-pythagorean"
    ),
    sc!(
        "insert:doc-eq-fourier",
        "푸리에 급수",
        "insert-equation-preset-fourier"
    ),
    sc!(
        "insert:doc-eq-taylor",
        "테일러 급수",
        "insert-equation-preset-taylor"
    ),
    sc!("insert:doc-eq-ink", "잉크 수식…", "insert-equation-ink"),
    sc!("insert:doc-dropcap-none", "없음", "insert-dropcap-none"),
    sc!(
        "insert:doc-dropcap-drop",
        "텍스트에 넣기",
        "insert-dropcap-drop"
    ),
    sc!(
        "insert:doc-dropcap-margin",
        "여백에 넣기",
        "insert-dropcap-margin"
    ),
    sc!(
        "insert:doc-dropcap-options",
        "드롭 캡 옵션…",
        "insert-dropcap-options"
    ),
    sc!("insert:doc-note-next-fn", "다음 각주", "note-next-footnote"),
    sc!("insert:doc-note-prev-fn", "이전 각주", "note-prev-footnote"),
    sc!("insert:doc-note-next-en", "다음 미주", "note-next-endnote"),
    sc!("insert:doc-note-prev-en", "이전 미주", "note-prev-endnote"),
    sc!("insert:doc-note-show", "메모 표시", "note-show"),
    sc!("insert:doc-toc-lvl0", "수준 적용 안 함", "toc-add-level-0"),
    sc!("insert:doc-toc-lvl1", "수준 1", "toc-add-level-1"),
    sc!("insert:doc-toc-lvl2", "수준 2", "toc-add-level-2"),
    sc!("insert:doc-toc-lvl3", "수준 3", "toc-add-level-3"),
    sc!("insert:doc-bookmark", "책갈피…", "insert-bookmark"),
    sc!("insert:doc-xref", "상호 참조…", "insert-xref"),
    sc!("insert:doc-caption", "캡션 삽입…", "insert-caption"),
    sc!("insert:doc-figures", "그림 목차 삽입…", "insert-figures"),
    sc!("insert:doc-figures-update", "표 업데이트", "update-figures"),
    sc!("insert:doc-index-mark", "항목 표시…", "index-mark"),
    sc!("insert:doc-index", "색인 삽입…", "index-insert"),
    sc!("insert:doc-index-update", "색인 업데이트", "index-update"),
    sc!("insert:doc-citation", "인용 삽입…", "insert-citation"),
    sc!("insert:doc-cite-manage", "원본 관리…", "cite-manage"),
    sc!("insert:doc-cite-style-apa", "APA", "cite-style-apa"),
    sc!("insert:doc-cite-style-mla", "MLA", "cite-style-mla"),
    sc!(
        "insert:doc-cite-style-chicago",
        "Chicago",
        "cite-style-chicago"
    ),
    sc!("insert:doc-cite-style-ieee", "IEEE", "cite-style-ieee"),
    sc!(
        "insert:doc-bibliography",
        "참고 문헌 삽입",
        "bibliography-insert"
    ),
    sc!(
        "insert:doc-bibliography-update",
        "참고 문헌 업데이트",
        "bibliography-update"
    ),
    sc!("insert:doc-datetime", "날짜 및 시간…", "insert-datetime"),
    sc!("insert:doc-field-update", "필드 업데이트", "field-update"),
    // 서식
    sc!("format:doc-para-dialog", "단락…", "para-dialog"),
    sc!("format:doc-para-tabs", "탭…", "para-tabs"),
    sc!("format:doc-borders", "테두리 및 음영…", "format-borders"),
    sc!("format:doc-styles", "스타일…", "format-styles"),
    sc!("format:doc-textbox", "도형 서식…", "format-textbox"),
    sc!("format:doc-painter", "서식 복사", "format-painter"),
    sc!("format:doc-paste", "서식 붙여넣기", "format-paste"),
    sc!("format:doc-clear", "모든 서식 지우기", "format-clear"),
    sc!(
        "format:doc-case-sentence",
        "문장 대/소문자",
        "text-case-sentence"
    ),
    sc!("format:doc-case-lower", "소문자로", "text-case-lower"),
    sc!("format:doc-case-upper", "대문자로", "text-case-upper"),
    sc!(
        "format:doc-case-title",
        "각 단어의 첫 글자를 대문자로",
        "text-case-title"
    ),
    sc!(
        "format:doc-case-toggle",
        "대/소문자 전환",
        "text-case-toggle"
    ),
    sc!("format:doc-img-inline", "줄 안", "image-wrap-inline"),
    sc!("format:doc-img-square", "정사각형", "image-wrap-square"),
    sc!(
        "format:doc-img-top-bottom",
        "위/아래",
        "image-wrap-top-bottom"
    ),
    sc!("format:doc-img-behind", "텍스트 뒤", "image-wrap-behind"),
    sc!("format:doc-img-front", "텍스트 앞", "image-wrap-front"),
    sc!("format:doc-img-crop", "자르기", "image-crop"),
    sc!(
        "format:doc-img-rot-r",
        "오른쪽으로 90도 회전",
        "image-rotate-right"
    ),
    sc!(
        "format:doc-img-rot-l",
        "왼쪽으로 90도 회전",
        "image-rotate-left"
    ),
    // 레이아웃
    sc!("page:doc-cols-1", "하나", "layout-columns-1"),
    sc!("page:doc-cols-2", "둘", "layout-columns-2"),
    sc!("page:doc-cols-3", "셋", "layout-columns-3"),
    sc!("page:doc-cols-left", "왼쪽", "layout-columns-left"),
    sc!("page:doc-cols-right", "오른쪽", "layout-columns-right"),
    sc!("page:doc-col-break", "단 나누기", "layout-column-break"),
    sc!(
        "page:doc-sec-next",
        "다음 페이지",
        "section-break-next-page"
    ),
    sc!("page:doc-sec-cont", "연속", "section-break-continuous"),
    sc!(
        "page:doc-sec-even",
        "짝수 페이지",
        "section-break-even-page"
    ),
    sc!("page:doc-sec-odd", "홀수 페이지", "section-break-odd-page"),
    sc!("page:doc-linenumbers", "줄 번호…", "layout-linenumbers"),
    sc!(
        "page:doc-linenumbers-off",
        "현재 단락에서 사용 안 함",
        "layout-linenumbers-suppress"
    ),
    sc!(
        "page:doc-text-wrap",
        "텍스트 줄 바꿈",
        "layout-text-wrap-break"
    ),
    sc!("page:doc-hyphen-none", "없음", "layout-hyphen-none"),
    sc!("page:doc-hyphen-auto", "자동", "layout-hyphen-auto"),
    sc!(
        "page:doc-hyphen-options",
        "하이픈 넣기 옵션…",
        "layout-hyphen-options"
    ),
    sc!("page:doc-watermark", "워터마크…", "layout-watermark"),
    sc!("page:doc-page-color", "페이지 색…", "layout-page-color"),
    sc!(
        "page:doc-page-border",
        "페이지 테두리…",
        "layout-page-border"
    ),
    // 표
    sc!(
        "table:doc-header-repeat",
        "머리글 행 반복",
        "table-header-repeat"
    ),
    sc!(
        "table:doc-from-text",
        "텍스트를 표로 변환…",
        "table-from-text"
    ),
    sc!("table:doc-to-text", "표를 텍스트로 변환…", "table-to-text"),
    // PD-471: 디자인·개체 정렬·봉투/레이블/필드/규칙·검토 창/편집 제한
    sc!("page:doc-design", "테마·문서 서식…", "doc-design"),
    sc!("page:doc-obj-front", "맨 앞으로 가져오기", "doc-obj-front"),
    sc!("page:doc-obj-forward", "앞으로 가져오기", "doc-obj-forward"),
    sc!("page:doc-obj-backward", "뒤로 보내기", "doc-obj-backward"),
    sc!("page:doc-obj-back", "맨 뒤로 보내기", "doc-obj-back"),
    sc!(
        "page:doc-obj-select-pane",
        "선택 창…",
        "doc-obj-select-pane"
    ),
    sc!("page:doc-obj-align-left", "왼쪽 맞춤", "doc-obj-align-left"),
    sc!(
        "page:doc-obj-align-center",
        "가운데 맞춤",
        "doc-obj-align-center"
    ),
    sc!(
        "page:doc-obj-align-right",
        "오른쪽 맞춤",
        "doc-obj-align-right"
    ),
    sc!("page:doc-obj-dist-h", "가로 간격 동일", "doc-obj-dist-h"),
    sc!("page:doc-obj-dist-v", "세로 간격 동일", "doc-obj-dist-v"),
    sc!("page:doc-obj-group", "그룹", "doc-obj-group"),
    sc!("page:doc-obj-ungroup", "그룹 해제", "doc-obj-ungroup"),
    sc!("page:doc-obj-regroup", "다시 그룹", "doc-obj-regroup"),
    sc!("page:doc-obj-lock", "잠금", "doc-obj-lock"),
    sc!("insert:doc-envelopes", "봉투…", "doc-envelopes"),
    sc!("insert:doc-labels", "레이블…", "doc-labels"),
    sc!(
        "insert:doc-address-block",
        "주소 블록…",
        "doc-address-block"
    ),
    sc!("insert:doc-greeting-line", "인사말…", "doc-greeting-line"),
    sc!("insert:doc-mail-rules", "규칙…", "doc-mail-rules"),
    sc!("tool:doc-review-pane", "검토 창", "doc-review-pane-toggle"),
    sc!(
        "tool:doc-review-pane-h",
        "검토 창(가로)",
        "doc-review-pane-horizontal"
    ),
    sc!("tool:doc-markup-all", "모든 변경 내용", "doc-markup-all"),
    sc!(
        "tool:doc-markup-simple",
        "단순 변경 내용",
        "doc-markup-simple"
    ),
    sc!("tool:doc-markup-none", "변경 내용 없음", "doc-markup-none"),
    sc!("tool:doc-markup-original", "원본", "doc-markup-original"),
    sc!(
        "tool:doc-restrict-editing",
        "편집 제한…",
        "doc-restrict-editing"
    ),
];
