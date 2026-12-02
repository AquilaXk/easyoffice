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
    sc!(
        "file:doc-template-new",
        "서식 파일로 새로 만들기…",
        "doc-template-new"
    ),
    sc!("tool:doc-compare", "문서 비교…", "doc-compare"),
    // 편집
    sc!("edit:doc-paste-text", "텍스트만 유지", "paste-text-only"),
    // 보기
    sc!("view:doc-multipage", "여러 페이지", "view-multipage"),
    sc!("view:doc-fullscreen", "전체 화면", "view-fullscreen"),
    // 삽입
    sc!("insert:doc-textbox", "텍스트 상자", "insert-textbox"),
    sc!(
        "insert:doc-form-control",
        "양식 컨트롤…",
        "insert-form-control"
    ),
    sc!("insert:doc-equation", "수식", "insert-equation"),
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
    sc!("insert:doc-bookmark", "책갈피…", "insert-bookmark"),
    sc!("insert:doc-xref", "상호 참조…", "insert-xref"),
    sc!("insert:doc-caption", "캡션 삽입…", "insert-caption"),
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
        "문장의 첫 글자를 대문자로",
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
    sc!("page:doc-hyphen-none", "없음", "layout-hyphen-none"),
    sc!("page:doc-hyphen-auto", "자동", "layout-hyphen-auto"),
    sc!(
        "page:doc-hyphen-options",
        "하이픈 넣기 옵션…",
        "layout-hyphen-options"
    ),
    sc!("page:doc-watermark", "워터마크…", "layout-watermark"),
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
];
