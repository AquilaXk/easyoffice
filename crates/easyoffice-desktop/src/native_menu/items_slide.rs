//! Native menu items for the presentation (slide) window, split from `items.rs`.

use super::items::item;
use super::MenuItemSpec;

macro_rules! sl {
    ($id:literal, $label:literal, $act:literal) => {
        item($id, $label, None, concat!("slide-act:", $act))
    };
}

pub const SLIDE_ITEMS: &[MenuItemSpec] = &[
    item(
        "page:slide-master",
        "슬라이드 마스터",
        None,
        "studio-cmd:slide-mod-master",
    ),
    item(
        "page:slide-snap",
        "스마트 가이드",
        None,
        "studio-cmd:slide-mod-snap",
    ),
    item(
        "page:slide-transition",
        "전환 효과",
        None,
        "studio-cmd:slide-mod-transition",
    ),
    item(
        "page:slide-presenter",
        "발표자 보기",
        None,
        "studio-cmd:slide-mod-presenter",
    ),
    item(
        "slide:insert-textbox",
        "텍스트 상자",
        None,
        "slide-act:insert-textbox",
    ),
    item(
        "slide:insert-picture",
        "그림",
        None,
        "slide-act:insert-picture",
    ),
    item(
        "slide:bring-front",
        "맨 앞으로 가져오기",
        None,
        "slide-act:bring-front",
    ),
    sl!("slide:bring-forward", "앞으로 가져오기", "bring-forward"),
    sl!("slide:send-backward", "뒤로 보내기", "send-backward"),
    item(
        "slide:send-back",
        "맨 뒤로 보내기",
        None,
        "slide-act:send-back",
    ),
    sl!("slide:align-left", "왼쪽 맞춤", "align-left"),
    sl!("slide:align-center", "가운데 맞춤", "align-center"),
    sl!("slide:align-right", "오른쪽 맞춤", "align-right"),
    sl!("slide:align-top", "위쪽 맞춤", "align-top"),
    sl!("slide:align-middle", "중간 맞춤", "align-middle"),
    sl!("slide:align-bottom", "아래쪽 맞춤", "align-bottom"),
    sl!("slide:distribute-h", "가로 간격을 동일하게", "distribute-h"),
    sl!("slide:distribute-v", "세로 간격을 동일하게", "distribute-v"),
    item(
        "slide:delete-element",
        "개체 삭제",
        None,
        "slide-act:delete-element",
    ),
];
