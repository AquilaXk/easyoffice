//! Word-processor (`DOC`) macOS native menu bar and submenus (`PD-420`).
//!
//! Kept outside `bars.rs` (mirroring `hwp.rs` and `pages.rs`) so every DOC page menu item
//! has a 1:1 native macOS menu entry without crowding `bars.rs`.

use super::{
    menu, MenuSpec, TokenSubmenu, APP, EXPORT_DOC, HELP, NEW_DOCS, PASTE, S, SELECT_ALL, SEPARATOR,
    THEME, WINDOW,
};

pub const DOC_PASTE_OPTS: &str = "@doc-paste-opts";
pub const DOC_EQUATION: &str = "@doc-equation";
pub const DOC_DROPCAP: &str = "@doc-dropcap";
pub const DOC_TEXT_CASE: &str = "@doc-text-case";
pub const DOC_IMAGE_FMT: &str = "@doc-image-fmt";
pub const DOC_COLUMNS: &str = "@doc-columns";
pub const DOC_SECTION_BREAK: &str = "@doc-section-break";
pub const DOC_HYPHENATION: &str = "@doc-hyphenation";
pub const DOC_NOTE_NAV: &str = "@doc-note-nav";
pub const DOC_TOC_ADD: &str = "@doc-toc-add";
pub const DOC_CITE_STYLE: &str = "@doc-cite-style";
pub const DOC_ARRANGE: &str = "@doc-arrange";
pub const DOC_MARKUP: &str = "@doc-markup";

/// Submenus belonging to the word-processor (`DOC`) native menu bar.
pub const DOC_SUBMENUS: [TokenSubmenu; 13] = [
    TokenSubmenu {
        token: DOC_ARRANGE,
        title: "정렬",
        lines: &[
            "page:doc-obj-front",
            "page:doc-obj-forward",
            "page:doc-obj-backward",
            "page:doc-obj-back",
            "page:doc-obj-select-pane",
            SEPARATOR,
            "page:doc-obj-align-left",
            "page:doc-obj-align-center",
            "page:doc-obj-align-right",
            "page:doc-obj-dist-h",
            "page:doc-obj-dist-v",
            SEPARATOR,
            "page:doc-obj-group",
            "page:doc-obj-ungroup",
            "page:doc-obj-regroup",
            "page:doc-obj-lock",
        ],
    },
    TokenSubmenu {
        token: DOC_MARKUP,
        title: "변경 내용 표시",
        lines: &[
            "tool:doc-markup-all",
            "tool:doc-markup-simple",
            "tool:doc-markup-none",
            "tool:doc-markup-original",
        ],
    },
    TokenSubmenu {
        token: DOC_CITE_STYLE,
        title: "인용 스타일",
        lines: &[
            "insert:doc-cite-style-apa",
            "insert:doc-cite-style-mla",
            "insert:doc-cite-style-chicago",
            "insert:doc-cite-style-ieee",
        ],
    },
    TokenSubmenu {
        token: DOC_PASTE_OPTS,
        title: "붙여넣기 옵션",
        lines: &[
            "edit:doc-paste-keep",
            "edit:doc-paste-merge",
            "edit:doc-paste-picture",
            "edit:doc-paste-text",
        ],
    },
    TokenSubmenu {
        token: DOC_NOTE_NAV,
        title: "다음 각주",
        lines: &[
            "insert:doc-note-next-fn",
            "insert:doc-note-prev-fn",
            "insert:doc-note-next-en",
            "insert:doc-note-prev-en",
        ],
    },
    TokenSubmenu {
        token: DOC_TOC_ADD,
        title: "텍스트 추가",
        lines: &[
            "insert:doc-toc-lvl0",
            "insert:doc-toc-lvl1",
            "insert:doc-toc-lvl2",
            "insert:doc-toc-lvl3",
        ],
    },
    TokenSubmenu {
        token: DOC_EQUATION,
        title: "수식",
        lines: &[
            "insert:doc-equation",
            SEPARATOR,
            "insert:doc-eq-circle-area",
            "insert:doc-eq-binomial",
            "insert:doc-eq-quadratic",
            "insert:doc-eq-pythagorean",
            "insert:doc-eq-fourier",
            "insert:doc-eq-taylor",
            SEPARATOR,
            "insert:doc-eq-ink",
        ],
    },
    TokenSubmenu {
        token: DOC_DROPCAP,
        title: "드롭 캡",
        lines: &[
            "insert:doc-dropcap-none",
            "insert:doc-dropcap-drop",
            "insert:doc-dropcap-margin",
            SEPARATOR,
            "insert:doc-dropcap-options",
        ],
    },
    TokenSubmenu {
        token: DOC_TEXT_CASE,
        title: "대/소문자 바꾸기",
        lines: &[
            "format:doc-case-sentence",
            "format:doc-case-lower",
            "format:doc-case-upper",
            "format:doc-case-title",
            "format:doc-case-toggle",
        ],
    },
    TokenSubmenu {
        token: DOC_IMAGE_FMT,
        title: "그림 서식",
        lines: &[
            "format:doc-img-inline",
            "format:doc-img-square",
            "format:doc-img-top-bottom",
            "format:doc-img-behind",
            "format:doc-img-front",
            SEPARATOR,
            "format:doc-img-crop",
            "format:doc-img-rot-r",
            "format:doc-img-rot-l",
        ],
    },
    TokenSubmenu {
        token: DOC_COLUMNS,
        title: "단",
        lines: &[
            "page:doc-cols-1",
            "page:doc-cols-2",
            "page:doc-cols-3",
            "page:doc-cols-left",
            "page:doc-cols-right",
            SEPARATOR,
            "page:columns",
        ],
    },
    TokenSubmenu {
        token: DOC_SECTION_BREAK,
        title: "구역 나누기",
        lines: &[
            "page:doc-sec-next",
            "page:doc-sec-cont",
            "page:doc-sec-even",
            "page:doc-sec-odd",
        ],
    },
    TokenSubmenu {
        token: DOC_HYPHENATION,
        title: "하이픈 넣기",
        lines: &[
            "page:doc-hyphen-none",
            "page:doc-hyphen-auto",
            SEPARATOR,
            "page:doc-hyphen-options",
        ],
    },
];

/// Returns the DOC submenu matching `token`, if any.
pub fn doc_submenu(token: &str) -> Option<&'static TokenSubmenu> {
    DOC_SUBMENUS.iter().find(|sub| sub.token == token)
}

const FILE_DOC: MenuSpec = menu(
    "파일",
    &[
        "file:new",
        NEW_DOCS,
        S,
        "file:open",
        "file:open-recent",
        "file:save",
        "file:save-as",
        EXPORT_DOC,
        S,
        "file:doc-template-new",
        "file:doc-paper",
        "file:doc-properties",
        "file:doc-encrypt",
        "file:print-preview",
        "file:print",
        S,
        "file:doc-options",
    ],
);

const EDIT_DOC: MenuSpec = menu(
    "편집",
    &[
        "edit:undo",
        "edit:redo",
        S,
        "edit:cut",
        "edit:copy",
        PASTE,
        DOC_PASTE_OPTS,
        "edit:doc-paste-special",
        SELECT_ALL,
        S,
        "edit:find",
        "edit:replace",
    ],
);

const VIEW_DOC: MenuSpec = menu(
    "보기",
    &[
        "view:zoom-in",
        "view:zoom-out",
        "view:zoom-100",
        S,
        "view:zoom-fit-page",
        "view:zoom-fit-width",
        "view:doc-reading",
        "view:doc-multipage",
        "view:doc-fullscreen",
        S,
        "view:split",
        "view:outline",
        S,
        THEME,
        "view:theme-toggle",
        S,
        "view:toolbar-labels",
        "view:ctrl-marks",
        "view:para-marks",
        "view:doc-grid",
    ],
);

const INSERT_DOC: MenuSpec = menu(
    "삽입",
    &[
        "insert:shape",
        "insert:image",
        "insert:chart",
        S,
        "insert:footnote",
        "insert:endnote",
        DOC_NOTE_NAV,
        "insert:doc-note-show",
        "insert:symbol",
        "insert:doc-textbox",
        "insert:doc-wordart",
        "insert:doc-form-control",
        DOC_EQUATION,
        DOC_DROPCAP,
        "insert:link",
        "insert:doc-bookmark",
        "insert:doc-xref",
        "insert:doc-caption",
        "insert:doc-figures",
        "insert:doc-figures-update",
        "insert:doc-index-mark",
        "insert:doc-index",
        "insert:doc-index-update",
        "insert:doc-citation",
        "insert:doc-cite-manage",
        DOC_CITE_STYLE,
        "insert:doc-bibliography",
        "insert:doc-bibliography-update",
        "insert:doc-datetime",
        "insert:doc-field-update",
        S,
        "insert:toc",
        "insert:toc-update",
        DOC_TOC_ADD,
        "insert:mailmerge",
        "insert:doc-envelopes",
        "insert:doc-labels",
        "insert:doc-address-block",
        "insert:doc-greeting-line",
        "insert:doc-mail-rules",
    ],
);

const FORMAT_DOC: MenuSpec = menu(
    "서식",
    &[
        "format:bold",
        "format:italic",
        "format:underline",
        "format:strike",
        "format:superscript",
        "format:subscript",
        "format:font-dialog",
        "format:doc-para-dialog",
        "format:doc-para-tabs",
        "format:doc-borders",
        "format:doc-styles",
        "format:doc-textbox",
        "format:doc-painter",
        "format:doc-paste",
        "format:doc-clear",
        DOC_TEXT_CASE,
        DOC_IMAGE_FMT,
        S,
        "format:style",
        "format:doc-justify",
        S,
        "format:para-numbering",
        "format:para-bullet",
        "format:para-checklist",
        "format:indent-in",
        "format:indent-out",
    ],
);

const PAGE_DOC: MenuSpec = menu(
    "레이아웃",
    &[
        "page:doc-paper",
        "page:orientation",
        "page:margins",
        S,
        "page:doc-header",
        "page:doc-footer",
        DOC_COLUMNS,
        "page:doc-col-break",
        "page:break",
        "page:doc-text-wrap",
        DOC_SECTION_BREAK,
        "page:doc-linenumbers",
        "page:doc-linenumbers-off",
        DOC_HYPHENATION,
        "page:doc-watermark",
        "page:doc-page-color",
        "page:doc-page-border",
        "page:doc-design",
        DOC_ARRANGE,
    ],
);

const TABLE_DOC: MenuSpec = menu(
    "표",
    &[
        "table:insert",
        "table:row-above",
        "table:add-row",
        "table:col-left",
        "table:col-right",
        "table:row-delete",
        "table:col-delete",
        S,
        "table:split",
        "table:merge",
        "table:col-equal",
        S,
        "table:border-bg",
        "table:cell-props",
        "table:doc-header-repeat",
        "table:doc-from-text",
        "table:doc-to-text",
        S,
        "table:doc-formula",
        "table:sort",
    ],
);

const TOOL_DOC: MenuSpec = menu(
    "도구",
    &[
        "tool:copilot",
        "tool:diagnose",
        "tool:scrub-pii",
        "tool:review-verify",
        "tool:doc-inspect",
        "tool:a11y-check",
        "tool:bench-run",
        S,
        "tool:review-track",
        "tool:doc-review-accept",
        "tool:doc-review-reject",
        "tool:doc-review-prev",
        "tool:doc-review-next",
        "tool:review-accept-all",
        "tool:review-reject-all",
        "tool:doc-review-pane",
        "tool:doc-review-pane-h",
        DOC_MARKUP,
        "tool:doc-restrict-editing",
        "tool:review-comment",
        "tool:review-stats",
        "tool:doc-compare",
        S,
        "tool:palette",
    ],
);

pub const DOC: [&MenuSpec; 11] = [
    &APP,
    &FILE_DOC,
    &EDIT_DOC,
    &VIEW_DOC,
    &INSERT_DOC,
    &FORMAT_DOC,
    &PAGE_DOC,
    &TABLE_DOC,
    &TOOL_DOC,
    &WINDOW,
    &HELP,
];
