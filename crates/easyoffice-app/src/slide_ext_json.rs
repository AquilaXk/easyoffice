//! JSON form of the slide extensions (`PD-394`): per-element effects (`rot`, `flipH`, `flipV`, `dash`,
//! `outline`, `shadow`, `para`) and per-slide state (`hidden`, `background`, `footer`, `groups`,
//! `anims`). Parsing is Fail-Closed: unknown names, out-of-range numbers and oversized lists are errors.

use std::fmt::Write;

use easyoffice_formats::{
    base64_codec, canonical_motion_path, check_guides, check_spans, clean_face, is_valid_src_pad,
    normalize_hex_color, validate_view_props, AnimClass, AnimDir, AnimEffect, AnimStart,
    ColorScheme, DeckSettings, EasyOfficeError, ElementFx, RichImage, RichImageCrop, SlideAnim,
    SlideBackground, SlideBullet, SlideDash, SlideDate, SlideExt, SlideFooter, SlideGroup,
    SlideGuide, SlideMath, SlideNumberStyle, SlideOutline, SlideParaFmt, SlideShadow,
    SlideTextAnchor, SlideTextDir, StrictJsonValue, TableSpan, TextEffects, TextGlow,
    TextReflection, TextWarp, COLOR_SCHEME_SLOTS, DEFAULT_ANIM_MS, GUIDE_UNITS_PER_PT,
    MAX_ADVANCE_MS, MAX_CROP_SIDE, MAX_GUIDE_POS, MAX_SLIDE_ANIMS, MAX_SLIDE_GROUPS,
    MAX_SLIDE_TOTAL_IMAGE_BYTES,
};

use crate::convert_structured::{as_array, as_object, field, invalid, opt_str, Budget, JsonObject};
use crate::slide_action_json::{parse_action, write_action};
use crate::slide_comments_json::{parse_comments, write_comments};
use crate::slide_image_table::{image_by_ref, ImageRefs, ImageTable};
use crate::slide_parity_json as parity;

fn num(obj: &JsonObject, key: &str) -> Result<Option<f64>, EasyOfficeError> {
    let Some(v) = field(obj, key) else {
        return Ok(None);
    };
    let StrictJsonValue::Number(raw) = v else {
        return Err(invalid(format!("슬라이드 '{key}'는 숫자여야 합니다.")));
    };
    raw.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(Some)
        .ok_or_else(|| invalid(format!("슬라이드 '{key}' 숫자가 올바르지 않습니다.")))
}

fn flag(obj: &JsonObject, key: &str) -> Result<bool, EasyOfficeError> {
    match field(obj, key) {
        None => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid(format!("슬라이드 '{key}'는 true/false여야 합니다."))),
    }
}

fn hex(obj: &JsonObject, key: &str) -> Result<String, EasyOfficeError> {
    let raw =
        opt_str(obj, key)?.ok_or_else(|| invalid(format!("슬라이드 '{key}' 색이 필요합니다.")))?;
    normalize_hex_color(raw)
        .ok_or_else(|| invalid(format!("슬라이드 '{key}'는 RRGGBB 색이어야 합니다: {raw}")))
}

/// A typeface name: an empty one is none, one that [`clean_face`] would change is refused.
fn face(obj: &JsonObject, key: &str) -> Result<Option<String>, EasyOfficeError> {
    match opt_str(obj, key)? {
        None | Some("") => Ok(None),
        Some(raw) if clean_face(raw).as_deref() == Some(raw) => Ok(Some(raw.to_string())),
        Some(_) => Err(invalid(format!(
            "슬라이드 '{key}' 글꼴 이름이 올바르지 않습니다."
        ))),
    }
}

fn named<T>(
    obj: &JsonObject,
    key: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<Option<T>, EasyOfficeError> {
    opt_str(obj, key)?
        .map(|s| parse(s).ok_or_else(|| invalid(format!("지원하지 않는 슬라이드 '{key}' 값: {s}"))))
        .transpose()
}

fn parse_bullet(v: &StrictJsonValue) -> Result<SlideBullet, EasyOfficeError> {
    let o = as_object(v, "bullet")?;
    match opt_str(o, "kind")? {
        None | Some("none") => Ok(SlideBullet::None),
        Some("char") => {
            let mut chars = opt_str(o, "char")?.unwrap_or("").chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Ok(SlideBullet::Char(c)),
                _ => Err(invalid("글머리 기호 'char'는 한 글자여야 합니다.")),
            }
        }
        Some("number") => Ok(SlideBullet::Number(
            named(o, "style", SlideNumberStyle::parse)?.unwrap_or(SlideNumberStyle::ArabicPeriod),
        )),
        Some(other) => Err(invalid(format!("지원하지 않는 글머리 기호 종류: {other}"))),
    }
}

fn parse_para(v: &StrictJsonValue) -> Result<SlideParaFmt, EasyOfficeError> {
    let o = as_object(v, "para")?;
    let pct = num(o, "lineSpacingPct")?;
    if pct.is_some_and(|p| p.fract() != 0.0 || !(0.0..=f64::from(u16::MAX)).contains(&p)) {
        return Err(invalid("줄 간격은 정수 %여야 합니다."));
    }
    Ok(SlideParaFmt {
        justify: flag(o, "justify")?,
        bullet: field(o, "bullet").map_or(Ok(SlideBullet::None), parse_bullet)?,
        line_spacing_pct: pct.map(|p| p as u16),
        space_before_pt: num(o, "spaceBeforePt")?,
        space_after_pt: num(o, "spaceAfterPt")?,
    })
}

/// `math` of a text box (PD-408): the OMML, which has to pass the word processor's reader and bounds, and the picture a reader
/// without equations shows, by `imageRef`. The linear text is the one the reader finds, not one the request names.
fn parse_math(v: &StrictJsonValue, images: &ImageRefs) -> Result<SlideMath, EasyOfficeError> {
    let o = as_object(v, "math")?;
    let omml = opt_str(o, "omml")?.ok_or_else(|| invalid("수식에 'omml'이 필요합니다."))?;
    SlideMath::checked(omml, image_by_ref(o, images)?)
        .ok_or_else(|| invalid("수식(OMML)이 올바르지 않거나 허용 범위를 벗어났습니다."))
}

fn parse_shadow(o: &JsonObject) -> Result<SlideShadow, EasyOfficeError> {
    let alpha = num(o, "alphaPct")?.unwrap_or(40.0);
    if !(0.0..=100.0).contains(&alpha) {
        return Err(invalid("그림자 투명도는 0~100%여야 합니다."));
    }
    Ok(SlideShadow {
        color: hex(o, "color")?,
        alpha_pct: alpha.round() as u8,
        blur_pt: num(o, "blurPt")?.unwrap_or(4.0),
        dist_pt: num(o, "distPt")?.unwrap_or(3.0),
        angle_deg: num(o, "angleDeg")?.unwrap_or(45.0).rem_euclid(360.0),
    })
}

fn percent(o: &JsonObject, key: &str, default: f64) -> Result<u8, EasyOfficeError> {
    let v = num(o, key)?.unwrap_or(default);
    if (0.0..=100.0).contains(&v) {
        Ok(v.round() as u8)
    } else {
        Err(invalid(format!("글자 효과 '{key}'는 0~100%여야 합니다.")))
    }
}

/// `wordArt` of a text box or shape (PD-408): the warp preset with its adjust values, the outline, shadow, reflection and glow
/// of the text. A preset the editor does not offer, an adjust value past its bound or a number out of range refuses the save.
fn parse_text_fx(
    v: &StrictJsonValue,
    images: &ImageRefs,
    total_img_bytes: &mut usize,
) -> Result<TextEffects, EasyOfficeError> {
    let o = as_object(v, "wordArt")?;
    let warp = field(o, "warp")
        .map(|w| {
            let w = as_object(w, "warp")?;
            let preset = opt_str(w, "preset")?
                .ok_or_else(|| invalid("글자 변환에 'preset'이 필요합니다."))?;
            let mut adj = Vec::new();
            if let Some(a) = field(w, "adj") {
                for (name, value) in as_object(a, "adj")? {
                    let n = match value {
                        StrictJsonValue::Number(raw) => raw.parse::<i32>().ok(),
                        _ => None,
                    };
                    adj.push((
                        name.clone(),
                        n.ok_or_else(|| invalid("글자 변환 조정값은 정수여야 합니다."))?,
                    ));
                }
            }
            TextWarp::checked(preset, &adj).ok_or_else(|| {
                invalid(format!(
                    "지원하지 않거나 범위를 벗어난 글자 변환입니다: {preset}"
                ))
            })
        })
        .transpose()?;
    let fx = TextEffects {
        warp,
        outline: field(o, "outline")
            .map(|v| {
                let o = as_object(v, "outline")?;
                Ok::<_, EasyOfficeError>(SlideOutline {
                    color: hex(o, "color")?,
                    width_pt: num(o, "widthPt")?.unwrap_or(0.75),
                })
            })
            .transpose()?,
        shadow: field(o, "shadow")
            .map(|v| parse_shadow(as_object(v, "shadow")?))
            .transpose()?,
        reflection: field(o, "reflection")
            .map(|v| {
                let o = as_object(v, "reflection")?;
                Ok::<_, EasyOfficeError>(TextReflection {
                    alpha_pct: percent(o, "alphaPct", 50.0)?,
                    size_pct: percent(o, "sizePct", 55.0)?,
                    dist_pt: num(o, "distPt")?.unwrap_or(0.0),
                })
            })
            .transpose()?,
        glow: field(o, "glow")
            .map(|v| {
                let o = as_object(v, "glow")?;
                Ok::<_, EasyOfficeError>(TextGlow {
                    color: hex(o, "color")?,
                    radius_pt: num(o, "radiusPt")?.unwrap_or(8.0),
                    alpha_pct: percent(o, "alphaPct", 60.0)?,
                })
            })
            .transpose()?,
        fill: field(o, "fill")
            .map(|fv| parity::parse_fill_ext(fv, images, total_img_bytes))
            .transpose()?,
        extrusion_pt: parity::parse_extrusion(o)?,
    };
    fx.validate()?;
    Ok(fx)
}

/// Effects found on one element object; `None` when it carries none.
pub(crate) fn parse_element_fx(
    obj: &JsonObject,
    id: &str,
    images: &ImageRefs,
    total_img_bytes: &mut usize,
) -> Result<Option<ElementFx>, EasyOfficeError> {
    let mut fx = ElementFx::new(id);
    fx.math = field(obj, "math")
        .map(|v| parse_math(v, images))
        .transpose()?;
    fx.text_fx = field(obj, "wordArt")
        .map(|v| parse_text_fx(v, images, total_img_bytes))
        .transpose()?
        .filter(|t| !t.is_empty());
    fx.fill_ext = field(obj, "fillExt")
        .map(|v| parity::parse_fill_ext(v, images, total_img_bytes))
        .transpose()?;
    fx.paragraphs = field(obj, "paragraphs")
        .map(parity::parse_rich_paragraphs)
        .transpose()?
        .unwrap_or_default();
    fx.media_opts = field(obj, "mediaOpts")
        .map(parity::parse_media_opts)
        .transpose()?
        .filter(|m| !m.is_default());
    fx.rotation_deg = num(obj, "rot")?.unwrap_or(0.0).rem_euclid(360.0);
    fx.flip_h = flag(obj, "flipH")?;
    fx.flip_v = flag(obj, "flipV")?;
    fx.dash = named(obj, "dash", SlideDash::parse)?.unwrap_or_default();
    if let Some(v) = field(obj, "outline") {
        let o = as_object(v, "outline")?;
        fx.outline = Some(SlideOutline {
            color: hex(o, "color")?,
            width_pt: num(o, "widthPt")?.unwrap_or(0.75),
        });
    }
    fx.shadow = field(obj, "shadow")
        .map(|v| parse_shadow(as_object(v, "shadow")?))
        .transpose()?;
    fx.para = field(obj, "para")
        .map(parse_para)
        .transpose()?
        .filter(|p| !p.is_default());
    fx.font = face(obj, "font")?;
    fx.east_font = face(obj, "eastFont")?;
    fx.strike = flag(obj, "strike")?;
    fx.spacing_cpt = parity::parse_spc(obj)?.filter(|v| *v != 0);
    fx.text_dir = named(obj, "textDir", SlideTextDir::parse)?;
    fx.text_anchor = named(obj, "textAnchor", SlideTextAnchor::parse)?;
    fx.action = parse_action(obj)?;
    fx.src_pad = field(obj, "srcPad").map(parse_src_pad).transpose()?;
    fx.crop = field(obj, "crop")
        .map(parse_crop)
        .transpose()?
        .filter(|c| !c.is_none());
    Ok((!fx.is_default()).then_some(fx))
}

/// `crop` of a picture: the part of each side cut away, whole thousandths of a percent; a side past 99%, or sides that leave
/// less than 1% of the picture, refuse the save (Fail-Closed).
fn parse_crop(v: &StrictJsonValue) -> Result<RichImageCrop, EasyOfficeError> {
    let o = as_object(v, "crop")?;
    let side = |key: &str| -> Result<u32, EasyOfficeError> {
        let n = num(o, key)?.unwrap_or(0.0);
        if n.fract() != 0.0 || !(0.0..=f64::from(MAX_CROP_SIDE)).contains(&n) {
            return Err(invalid(format!(
                "그림 자르기 '{key}'는 0~{MAX_CROP_SIDE}의 정수여야 합니다."
            )));
        }
        Ok(n as u32)
    };
    let crop = RichImageCrop {
        left: side("left")?,
        top: side("top")?,
        right: side("right")?,
        bottom: side("bottom")?,
    };
    if crop.is_valid() {
        Ok(crop)
    } else {
        Err(invalid("그림 자르기가 그림을 1% 미만으로 남깁니다."))
    }
}

/// `srcPad` of a picture: `[l, t, r, b]` of a padded `a:srcRect` (some side negative), kept as the file had it. A value
/// outside the limits of [`is_valid_src_pad`] refuses the save (Fail-Closed).
fn parse_src_pad(v: &StrictJsonValue) -> Result<[i32; 4], EasyOfficeError> {
    let items = as_array(v, "srcPad")?;
    let mut rect = [0i32; 4];
    if items.len() != rect.len() {
        return Err(invalid("그림 여백 'srcPad'는 숫자 네 개여야 합니다."));
    }
    for (slot, item) in rect.iter_mut().zip(items) {
        let StrictJsonValue::Number(raw) = item else {
            return Err(invalid("그림 여백 'srcPad'는 숫자 네 개여야 합니다."));
        };
        *slot = raw
            .parse::<i32>()
            .map_err(|_| invalid("그림 여백 'srcPad'는 정수여야 합니다."))?;
    }
    if is_valid_src_pad(rect) {
        Ok(rect)
    } else {
        Err(invalid("그림 여백 'srcPad'가 허용 범위를 벗어났습니다."))
    }
}

/// Merged cells (`merges`) of a table object, PD-402: `None` when it has none. A span outside the `rows` x `cols`
/// grid, over another span or over the table limits refuses the save (Fail-Closed).
pub(crate) fn parse_table_fx(
    obj: &JsonObject,
    id: &str,
    rows: usize,
    cols: usize,
) -> Result<Option<ElementFx>, EasyOfficeError> {
    let Some(list) = field(obj, "merges") else {
        return Ok(None);
    };
    let int = |o: &JsonObject, key: &str| -> Result<u16, EasyOfficeError> {
        let v = num(o, key)?.ok_or_else(|| invalid(format!("표 병합에 '{key}'가 필요합니다.")))?;
        if v.fract() != 0.0 || !(0.0..=f64::from(u16::MAX)).contains(&v) {
            return Err(invalid(format!(
                "표 병합 '{key}'는 0 이상의 정수여야 합니다."
            )));
        }
        Ok(v as u16)
    };
    let mut spans = Vec::new();
    for item in as_array(list, "merges")? {
        let o = as_object(item, "merges")?;
        spans.push(TableSpan {
            row: int(o, "row")?,
            col: int(o, "col")?,
            row_span: int(o, "rowSpan")?,
            col_span: int(o, "colSpan")?,
        });
    }
    check_spans(&spans, rows, cols)?;
    let mut fx = ElementFx::new(id);
    fx.spans = spans;
    Ok((!fx.is_default()).then_some(fx))
}

/// Background pictures decoded so far by their base64 text.
pub(crate) type BackgroundCache = std::collections::HashMap<String, RichImage>;

fn parse_background(
    v: &StrictJsonValue,
    total_img_bytes: &mut usize,
    cache: &mut BackgroundCache,
    images: &ImageRefs,
) -> Result<SlideBackground, EasyOfficeError> {
    let o = as_object(v, "background")?;
    match opt_str(o, "kind")? {
        Some("solid") => Ok(SlideBackground::Solid(hex(o, "color")?)),
        Some("gradient") => {
            let angle = num(o, "angleDeg")?
                .unwrap_or(90.0)
                .rem_euclid(360.0)
                .round() as u16
                % 360;
            Ok(SlideBackground::Gradient {
                from: hex(o, "from")?,
                to: hex(o, "to")?,
                angle_deg: angle,
            })
        }
        Some("picture") => {
            if let Some(shared) = image_by_ref(o, images)? {
                return Ok(SlideBackground::Picture(shared));
            }
            let b64 = opt_str(o, "dataBase64")?
                .filter(|s| !s.is_empty())
                .or(opt_str(o, "data")?.filter(|s| !s.is_empty()))
                .ok_or_else(|| invalid("슬라이드 배경 그림에 'data'가 필요합니다."))?;
            // Slides that carry the same picture share one decoded buffer and count once.
            if let Some(img) = cache.get(b64) {
                return Ok(SlideBackground::Picture(img.clone()));
            }
            let bytes = base64_codec::decode(b64)
                .ok_or_else(|| invalid("슬라이드 배경 그림 Base64 디코딩에 실패했습니다."))?;
            *total_img_bytes = total_img_bytes.saturating_add(bytes.len());
            if *total_img_bytes > MAX_SLIDE_TOTAL_IMAGE_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "슬라이드 전체 이미지 크기가 상한(128 MiB)을 초과했습니다.".to_string(),
                ));
            }
            let img = RichImage::new(bytes, "")?;
            cache.insert(b64.to_string(), img.clone());
            Ok(SlideBackground::Picture(img))
        }
        other => Err(invalid(format!(
            "지원하지 않는 슬라이드 배경 종류: {}",
            other.unwrap_or("(없음)")
        ))),
    }
}

fn parse_footer(v: &StrictJsonValue) -> Result<SlideFooter, EasyOfficeError> {
    let o = as_object(v, "footer")?;
    let date = match field(o, "date") {
        None => SlideDate::None,
        Some(d) => {
            let d = as_object(d, "footer.date")?;
            match opt_str(d, "kind")? {
                Some("auto") => SlideDate::Auto,
                Some("fixed") => SlideDate::Fixed(opt_str(d, "text")?.unwrap_or("").to_string()),
                other => {
                    return Err(invalid(format!(
                        "지원하지 않는 날짜 종류: {}",
                        other.unwrap_or("(없음)")
                    )))
                }
            }
        }
    };
    Ok(SlideFooter {
        number: flag(o, "number")?,
        date,
        text: opt_str(o, "text")?.map(str::to_string),
    })
}

fn parse_groups(
    v: &StrictJsonValue,
    budget: &mut Budget,
) -> Result<Vec<SlideGroup>, EasyOfficeError> {
    let arr = as_array(v, "groups")?;
    if arr.len() > MAX_SLIDE_GROUPS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 그룹 수가 상한({MAX_SLIDE_GROUPS})을 초과했습니다."
        )));
    }
    arr.iter()
        .map(|g| {
            let o = as_object(g, "groups[]")?;
            let members = as_array(
                field(o, "members").ok_or_else(|| invalid("그룹에 'members'가 필요합니다."))?,
                "members",
            )?;
            budget.take(members.len())?;
            Ok(SlideGroup {
                id: opt_str(o, "id")?
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| invalid("그룹에 'id'가 필요합니다."))?
                    .to_string(),
                members: members
                    .iter()
                    .map(|m| {
                        m.as_str()
                            .map(str::to_string)
                            .ok_or_else(|| invalid("그룹 구성원은 문자열이어야 합니다."))
                    })
                    .collect::<Result<_, _>>()?,
            })
        })
        .collect()
}

fn parse_anims(
    v: &StrictJsonValue,
    budget: &mut Budget,
) -> Result<Vec<SlideAnim>, EasyOfficeError> {
    let arr = as_array(v, "anims")?;
    if arr.len() > MAX_SLIDE_ANIMS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 애니메이션 수가 상한({MAX_SLIDE_ANIMS})을 초과했습니다."
        )));
    }
    budget.take(arr.len())?;
    let ms = |o: &JsonObject, key: &str, default: u32| -> Result<u32, EasyOfficeError> {
        match num(o, key)? {
            None => Ok(default),
            Some(v) if v.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&v) => Ok(v as u32),
            Some(_) => Err(invalid(format!(
                "애니메이션 '{key}'는 0 이상의 정수 ms여야 합니다."
            ))),
        }
    };
    arr.iter()
        .map(|a| {
            let o = as_object(a, "anims[]")?;
            let class = named(o, "class", AnimClass::parse)?
                .ok_or_else(|| invalid("애니메이션에 'class'가 필요합니다."))?;
            let effect = named(o, "effect", AnimEffect::parse)?
                .ok_or_else(|| invalid("애니메이션에 'effect'가 필요합니다."))?;
            Ok(SlideAnim {
                target: opt_str(o, "target")?
                    .ok_or_else(|| invalid("애니메이션에 'target'이 필요합니다."))?
                    .to_string(),
                class,
                effect,
                start: named(o, "start", AnimStart::parse)?.unwrap_or(AnimStart::OnClick),
                duration_ms: ms(o, "durationMs", DEFAULT_ANIM_MS)?,
                delay_ms: ms(o, "delayMs", 0)?,
                direction: named(o, "direction", AnimDir::parse)?.unwrap_or_default(),
                option: anim_option(o, class, effect)?,
                // The path has to be the canonical text; the editor writes it so, anything else refuses the save.
                path: opt_str(o, "path")?
                    .map(|raw| {
                        canonical_motion_path(raw)
                            .filter(|c| c == raw)
                            .ok_or_else(|| invalid("애니메이션 이동 경로가 올바르지 않거나 허용 범위를 벗어났습니다."))
                    })
                    .transpose()?,
                trigger: opt_str(o, "trigger")?
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                sound: parity::parse_anim_sound_json(o)?,
            })
        })
        .collect()
}

/// `option` of an animation (the shape, the spokes, the way a split opens): the default of the effect when it is missing; a number
/// that is not a whole byte is refused, and the engine's validator refuses one the effect does not take.
fn anim_option(
    o: &JsonObject,
    class: AnimClass,
    effect: AnimEffect,
) -> Result<u8, EasyOfficeError> {
    match num(o, "option")? {
        None => Ok(effect.default_option(class)),
        Some(v) if v.fract() == 0.0 && (0.0..=255.0).contains(&v) => Ok(v as u8),
        Some(_) => Err(invalid("애니메이션 'option'은 0~255의 정수여야 합니다.")),
    }
}

/// Slide-level extensions of one slide object plus the element effects gathered while its elements
/// were parsed.
pub(crate) fn parse_slide_ext(
    obj: &JsonObject,
    fx: Vec<ElementFx>,
    budget: &mut Budget,
    total_img_bytes: &mut usize,
    cache: &mut BackgroundCache,
    images: &ImageRefs,
) -> Result<SlideExt, EasyOfficeError> {
    Ok(SlideExt {
        hidden: flag(obj, "hidden")?,
        background: field(obj, "background")
            .map(|b| parse_background(b, total_img_bytes, cache, images))
            .transpose()?,
        footer: field(obj, "footer")
            .map(parse_footer)
            .transpose()?
            .unwrap_or_default(),
        fx,
        groups: field(obj, "groups")
            .map(|g| parse_groups(g, budget))
            .transpose()?
            .unwrap_or_default(),
        anims: field(obj, "anims")
            .map(|a| parse_anims(a, budget))
            .transpose()?
            .unwrap_or_default(),
        transition_dir: named(obj, "transitionDir", AnimDir::parse)?,
        advance_after_ms: match num(obj, "advanceAfterMs")? {
            None => None,
            Some(v) if v.fract() == 0.0 && (0.0..=f64::from(MAX_ADVANCE_MS)).contains(&v) => {
                Some(v as u32)
            }
            Some(_) => {
                return Err(invalid(
                    "슬라이드 자동 넘김 시간은 0~24시간(ms)이어야 합니다.",
                ))
            }
        },
        no_click_advance: flag(obj, "noClickAdvance")?,
        // `transitionMs` and `transitionSound` are read by `slide_transition_json.rs`, which has the media table.
        transition_ms: None,
        transition_sound: None,
        bullet_levels: parity::parse_bullet_levels(obj)?,
        comments: parse_comments(obj)?,
    })
}

/// Deck-wide settings (`showLoop`, `colorScheme`) of the top-level object.
pub(crate) fn parse_deck_settings(obj: &JsonObject) -> Result<DeckSettings, EasyOfficeError> {
    let color_scheme = field(obj, "colorScheme")
        .map(|v| {
            let o = as_object(v, "colorScheme")?;
            let colors: Vec<String> = as_array(
                field(o, "colors").ok_or_else(|| invalid("색 구성표에 'colors'가 필요합니다."))?,
                "colors",
            )?
            .iter()
            .map(|c| {
                c.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| invalid("색 구성표의 색은 문자열이어야 합니다."))
            })
            .collect::<Result<_, _>>()?;
            if colors.len() != COLOR_SCHEME_SLOTS {
                return Err(invalid(format!(
                    "색 구성표는 색 {COLOR_SCHEME_SLOTS}개여야 합니다."
                )));
            }
            ColorScheme::checked(opt_str(o, "name")?.unwrap_or(""), &colors)
                .ok_or_else(|| invalid("색 구성표의 색은 RRGGBB여야 합니다."))
        })
        .transpose()?;
    let guides = field(obj, "guides")
        .map(|v| {
            as_array(v, "guides")?
                .iter()
                .map(|item| {
                    let o = as_object(item, "guides")?;
                    let vertical = match opt_str(o, "orient")? {
                        Some("vert") => true,
                        Some("horz") => false,
                        _ => return Err(invalid("안내선 'orient'는 vert 또는 horz여야 합니다.")),
                    };
                    let pt = num(o, "posPt")?
                        .ok_or_else(|| invalid("안내선에 'posPt'가 필요합니다."))?;
                    let pos = (pt * f64::from(GUIDE_UNITS_PER_PT)).round();
                    if pos.abs() > f64::from(MAX_GUIDE_POS) {
                        return Err(invalid("안내선 위치가 슬라이드 좌표 범위를 벗어났습니다."));
                    }
                    Ok(SlideGuide {
                        vertical,
                        pos: pos as i32,
                    })
                })
                .collect::<Result<Vec<_>, EasyOfficeError>>()
        })
        .transpose()?
        .unwrap_or_default();
    check_guides(&guides)?;
    Ok(DeckSettings {
        show_loop: flag(obj, "showLoop")?,
        manual_advance: flag(obj, "manualAdvance")?,
        color_scheme,
        guides,
        show_guides: flag(obj, "showGuides")?,
        view_props: opt_str(obj, "viewProps")?
            .map(|raw| {
                // The view part of the opened file, handed back to be written with the guides patched in: the check
                // every door of the part uses (well-formed, one PresentationML `viewPr`, no DOCTYPE, 64 KiB at most).
                validate_view_props(raw)
                    .map_err(|e| invalid(format!("보기 속성(viewProps): {e}")))?;
                Ok::<_, EasyOfficeError>(raw.to_string())
            })
            .transpose()?,
        media_dropped: 0,
        comment_loss: Default::default(),
        properties: crate::convert_structured::convert_structured_word::parse_properties(obj)?,
        font_scheme: parity::parse_font_scheme(obj)?,
        master_defaults: parity::parse_master_defaults(obj)?,
        master_elements: Vec::new(),
        handout_footer: parity::parse_handout_footer(obj)?,
        // The show lists need the slide count, so the deck parser reads them (`slide_list_json.rs`).
        custom_shows: Vec::new(),
        sections: Vec::new(),
    })
}

/// `"showLoop":…,"colorScheme":…` fields, each only when the deck sets it; a leading comma comes with each.
pub(crate) fn write_deck_settings(
    out: &mut String,
    settings: &DeckSettings,
    push_str: fn(&mut String, &str),
) {
    crate::convert_structured::convert_structured_word::write_properties_json(
        out,
        &settings.properties,
        true,
    );
    if settings.show_loop {
        out.push_str(",\"showLoop\":true");
    }
    if settings.manual_advance {
        out.push_str(",\"manualAdvance\":true");
    }
    if settings.show_guides {
        out.push_str(",\"showGuides\":true");
    }
    if settings.media_dropped > 0 {
        let _ = write!(out, ",\"mediaDropped\":{}", settings.media_dropped);
    }
    if let Some(raw) = &settings.view_props {
        out.push_str(",\"viewProps\":");
        push_str(out, raw);
    }
    if !settings.guides.is_empty() {
        out.push_str(",\"guides\":[");
        for (i, g) in settings.guides.iter().enumerate() {
            let _ = write!(
                out,
                "{}{{\"orient\":\"{}\",\"posPt\":",
                if i > 0 { "," } else { "" },
                if g.vertical { "vert" } else { "horz" }
            );
            push_f64(out, f64::from(g.pos) / f64::from(GUIDE_UNITS_PER_PT));
            out.push('}');
        }
        out.push(']');
    }
    if let Some(s) = &settings.color_scheme {
        out.push_str(",\"colorScheme\":{\"name\":");
        push_str(out, &s.name);
        out.push_str(",\"colors\":[");
        for (i, c) in s.colors.iter().enumerate() {
            let _ = write!(out, "{}\"{c}\"", if i > 0 { "," } else { "" });
        }
        out.push_str("]}");
    }
    if let Some(fs) = &settings.font_scheme {
        parity::write_font_scheme(out, fs, push_str);
    }
    if let Some(md) = &settings.master_defaults {
        parity::write_master_defaults(out, md, push_str);
    }
    parity::write_handout_footer(out, &settings.handout_footer, push_str);
    crate::slide_list_json::write_show_lists(out, settings, push_str);
}

fn push_f64(out: &mut String, v: f64) {
    let r = (v * 1000.0).round() / 1000.0;
    let _ = write!(out, "{}", if r == 0.0 { 0.0 } else { r });
}

/// Fields appended to an element object: nothing for an element without effects.
pub(crate) fn write_element_fx(
    out: &mut String,
    fx: Option<&ElementFx>,
    table: &ImageTable,
    push_str: fn(&mut String, &str),
) {
    let Some(fx) = fx else { return };
    crate::slide_list_json::write_object_look(out, fx, push_str);
    if let Some(m) = &fx.math {
        out.push_str(",\"math\":{\"omml\":");
        push_str(out, &m.omml);
        if let Some(img) = &m.fallback {
            out.push_str(",\"imageRef\":");
            push_str(out, &table.id_of(img));
        }
        out.push('}');
    }
    if let Some(t) = fx.text_fx.as_ref().filter(|t| !t.is_empty()) {
        parity::write_text_fx(out, t, table, push_str);
    }
    if let Some(f) = &fx.fill_ext {
        parity::write_fill_ext(out, "fillExt", f, table, push_str);
    }
    parity::write_rich_paragraphs(out, &fx.paragraphs, push_str);
    if let Some(m) = &fx.media_opts {
        parity::write_media_opts(out, m);
    }
    if fx.rotation_deg != 0.0 {
        out.push_str(",\"rot\":");
        push_f64(out, fx.rotation_deg);
    }
    if fx.flip_h {
        out.push_str(",\"flipH\":true");
    }
    if fx.flip_v {
        out.push_str(",\"flipV\":true");
    }
    if fx.dash != SlideDash::Solid {
        let _ = write!(out, ",\"dash\":\"{}\"", fx.dash.as_str());
    }
    if let Some(o) = &fx.outline {
        let _ = write!(out, ",\"outline\":{{\"color\":\"{}\",\"widthPt\":", o.color);
        push_f64(out, o.width_pt);
        out.push('}');
    }
    if let Some(s) = &fx.shadow {
        let _ = write!(
            out,
            ",\"shadow\":{{\"color\":\"{}\",\"alphaPct\":{},\"blurPt\":",
            s.color, s.alpha_pct
        );
        push_f64(out, s.blur_pt);
        out.push_str(",\"distPt\":");
        push_f64(out, s.dist_pt);
        out.push_str(",\"angleDeg\":");
        push_f64(out, s.angle_deg);
        out.push('}');
    }
    if let Some(p) = &fx.para {
        write_para(out, p, push_str);
    }
    for (key, face) in [("font", &fx.font), ("eastFont", &fx.east_font)] {
        if let Some(face) = face {
            let _ = write!(out, ",\"{key}\":");
            push_str(out, face);
        }
    }
    parity::write_char_fields(
        out,
        fx.strike.then_some(true),
        fx.spacing_cpt.filter(|v| *v != 0),
    );
    write_action(out, &fx.action);
    if let Some(dir) = fx.text_dir {
        let _ = write!(out, ",\"textDir\":\"{}\"", dir.as_str());
    }
    if let Some(anchor) = fx.text_anchor {
        let _ = write!(out, ",\"textAnchor\":\"{}\"", anchor.as_str());
    }
    if let Some([l, t, r, b]) = fx.src_pad {
        let _ = write!(out, ",\"srcPad\":[{l},{t},{r},{b}]");
    }
    if let Some(c) = fx.crop {
        let _ = write!(
            out,
            ",\"crop\":{{\"left\":{},\"top\":{},\"right\":{},\"bottom\":{}}}",
            c.left, c.top, c.right, c.bottom
        );
    }
    if !fx.spans.is_empty() {
        out.push_str(",\"merges\":[");
        for (i, s) in fx.spans.iter().enumerate() {
            let sep = if i > 0 { "," } else { "" };
            let _ = write!(
                out,
                "{sep}{{\"row\":{},\"col\":{},\"rowSpan\":{},\"colSpan\":{}}}",
                s.row, s.col, s.row_span, s.col_span
            );
        }
        out.push(']');
    }
}

fn write_para(out: &mut String, p: &SlideParaFmt, push_str: fn(&mut String, &str)) {
    let _ = write!(out, ",\"para\":{{\"justify\":{}", p.justify);
    match p.bullet {
        SlideBullet::None => {}
        SlideBullet::Char(c) => {
            out.push_str(",\"bullet\":{\"kind\":\"char\",\"char\":");
            push_str(out, &c.to_string());
            out.push('}');
        }
        SlideBullet::Number(n) => {
            let _ = write!(
                out,
                ",\"bullet\":{{\"kind\":\"number\",\"style\":\"{}\"}}",
                n.as_str()
            );
        }
    }
    if let Some(pct) = p.line_spacing_pct {
        let _ = write!(out, ",\"lineSpacingPct\":{pct}");
    }
    for (key, v) in [
        ("spaceBeforePt", p.space_before_pt),
        ("spaceAfterPt", p.space_after_pt),
    ] {
        if let Some(v) = v {
            let _ = write!(out, ",\"{key}\":");
            push_f64(out, v);
        }
    }
    out.push('}');
}

/// Fields appended to a slide object: hidden flag, background, footer, groups and animations.
pub(crate) fn write_slide_ext(
    out: &mut String,
    ext: &SlideExt,
    table: &ImageTable,
    push_str: fn(&mut String, &str),
) {
    if ext.hidden {
        out.push_str(",\"hidden\":true");
    }
    if let Some(dir) = ext.transition_dir {
        let _ = write!(out, ",\"transitionDir\":\"{}\"", dir.as_str());
    }
    if let Some(ms) = ext.advance_after_ms {
        let _ = write!(out, ",\"advanceAfterMs\":{ms}");
    }
    if ext.no_click_advance {
        out.push_str(",\"noClickAdvance\":true");
    }
    match &ext.background {
        None => {}
        Some(SlideBackground::Solid(c)) => {
            let _ = write!(
                out,
                ",\"background\":{{\"kind\":\"solid\",\"color\":\"{c}\"}}"
            );
        }
        Some(SlideBackground::Gradient {
            from,
            to,
            angle_deg,
        }) => {
            let _ = write!(out, ",\"background\":{{\"kind\":\"gradient\",\"from\":\"{from}\",\"to\":\"{to}\",\"angleDeg\":{angle_deg}}}");
        }
        Some(SlideBackground::Picture(img)) => {
            out.push_str(",\"background\":{\"kind\":\"picture\",\"imageRef\":");
            push_str(out, &table.id_of(img));
            out.push('}');
        }
    }
    let f = &ext.footer;
    if !f.is_default() {
        let _ = write!(out, ",\"footer\":{{\"number\":{}", f.number);
        match &f.date {
            SlideDate::None => {}
            SlideDate::Auto => out.push_str(",\"date\":{\"kind\":\"auto\"}"),
            SlideDate::Fixed(t) => {
                out.push_str(",\"date\":{\"kind\":\"fixed\",\"text\":");
                push_str(out, t);
                out.push('}');
            }
        }
        if let Some(t) = &f.text {
            out.push_str(",\"text\":");
            push_str(out, t);
        }
        out.push('}');
    }
    if !ext.groups.is_empty() {
        out.push_str(",\"groups\":[");
        for (i, g) in ext.groups.iter().enumerate() {
            out.push_str(if i > 0 { ",{\"id\":" } else { "{\"id\":" });
            push_str(out, &g.id);
            out.push_str(",\"members\":[");
            for (j, m) in g.members.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                push_str(out, m);
            }
            out.push_str("]}");
        }
        out.push(']');
    }
    if !ext.anims.is_empty() {
        out.push_str(",\"anims\":[");
        for (i, a) in ext.anims.iter().enumerate() {
            out.push_str(if i > 0 {
                ",{\"target\":"
            } else {
                "{\"target\":"
            });
            push_str(out, &a.target);
            let _ = write!(
                out,
                ",\"class\":\"{}\",\"effect\":\"{}\",\"start\":\"{}\",\"durationMs\":{},\"delayMs\":{},\"direction\":\"{}\",\"option\":{}",
                a.class.as_str(),
                a.effect.as_str(),
                a.start.as_str(),
                a.duration_ms,
                a.delay_ms,
                a.direction.as_str(),
                a.option
            );
            // The canonical path holds only digits, signs, dots, spaces and command letters: no escaping.
            if let Some(path) = &a.path {
                let _ = write!(out, ",\"path\":\"{path}\"");
            }
            if let Some(trigger) = &a.trigger {
                out.push_str(",\"trigger\":");
                push_str(out, trigger);
            }
            if let Some(sound) = &a.sound {
                out.push_str(",\"sound\":");
                push_str(out, &sound.name);
            }
            out.push('}');
        }
        out.push(']');
    }
    write_comments(out, &ext.comments, push_str);
    if !ext.bullet_levels.is_empty() {
        out.push_str(",\"bulletLevels\":[");
        for (i, &lvl) in ext.bullet_levels.iter().enumerate() {
            let _ = write!(out, "{}{lvl}", if i > 0 { "," } else { "" });
        }
        out.push(']');
    }
}
