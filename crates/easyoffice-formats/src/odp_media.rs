// 참조 규격: OASIS ODF 1.3 Part 1 `draw:plugin`(`xlink:href`, `draw:mime-type`)과 `draw:frame` 안의 대체 그림 `draw:image`.
// 참조할 허용 라이선스 구현이 없어(3단계 판단은 `rich_slide_media.rs` 머리 주석) 규격의 요소 모양만 따랐고 코드를 가져오지 않았다.

//! ODP audio and video (`PD-404`): a clip is a `draw:frame` with a `draw:plugin` that names a part of the package and a
//! `draw:image` poster. A `draw:plugin` that points outside the package is never followed.

use std::collections::HashMap;

use crate::rich_image::safe_package_path;
use crate::rich_slide_media::{ClipParts, ClipReads, MediaClip};
use crate::ZipArchiveEntry;

/// `<draw:plugin>` of a clip, which `parts` stores as a package part.
pub(crate) fn plugin_xml(parts: &mut ClipParts, clip: &MediaClip) -> String {
    format!(
        "<draw:plugin xlink:href=\"{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\" draw:mime-type=\"{}\"/>",
        parts.add(clip),
        clip.format().mime()
    )
}

/// The clip a `draw:plugin` names: a part of the package of an allowed format. A link that leaves the package (a URL, an absolute
/// or parent path), a missing part, a format or size not allowed are counted in `dropped` and give no clip.
pub(crate) fn read_plugin(
    href: &str,
    clips: &mut ClipReads,
    entry_map: &HashMap<&str, &ZipArchiveEntry>,
) -> Option<MediaClip> {
    let Some(path) = safe_package_path(href) else {
        clips.drop_one();
        return None;
    };
    clips.get(
        &path,
        entry_map.get(path.as_str()).map(|e| e.data.as_slice()),
    )
}
