//! JSON parsing and serialization for slide parity extensions (`PD-427` / `PD-428`):
//! - Deck settings: `fontScheme`, `masterDefaults`, `masterElements`
//! - Element effects: `fillExt`, `paragraphs`, `mediaOpts`, WordArt `fill` & `extrusionPt`
//! - Slide extensions: `bulletLevels`, animation `sound`

use std::fmt::Write;

use easyoffice_formats::{
    base64_codec, clean_face, normalize_hex_color, EasyOfficeError, HandoutFooter,
    MasterTextDefaults, MediaPlaybackOpts, RichImage, SlideAnimSound, SlideBullet, SlideDate,
    SlideElementFill, SlideNumberStyle, SlideParaFmt, SlideRichParagraph, SlideTextAlign,
    SlideTextRun, StrictJsonValue, TextEffects, ThemeFontScheme, DEFAULT_MASTER_BODY_PT,
    DEFAULT_MASTER_TITLE_PT, MAX_MEDIA_TRIM_MS, MAX_SLIDE_OUTLINE_LEVEL, MAX_SLIDE_RICH_PARAS,
    MAX_SLIDE_RUNS_PER_PARA, MAX_SLIDE_TOTAL_IMAGE_BYTES, MAX_SPACING_CPT, MAX_TEXT_EXTRUSION_PT,
};

use crate::convert_structured::{as_array, as_object, field, invalid, opt_str, JsonObject};
use crate::slide_image_table::{image_by_ref, ImageRefs, ImageTable};

/// `spc` of an element or a run: whole hundredths of a point within the `ST_TextPoint` range. A run keeps a zero (no spacing
/// where its element has some); an element has none for zero.
pub(crate) fn parse_spc(obj: &JsonObject) -> Result<Option<i32>, EasyOfficeError> {
    match num(obj, "spc")? {
        None => Ok(None),
        Some(v) if v.fract() == 0.0 && v.abs() <= f64::from(MAX_SPACING_CPT) => Ok(Some(v as i32)),
        Some(_) => Err(invalid(format!(
            "슬라이드 문자 간격 'spc'는 -{MAX_SPACING_CPT}~{MAX_SPACING_CPT}의 정수여야 합니다."
        ))),
    }
}

/// `,"strike":true` and `,"spc":N` of an element or a run.
pub(crate) fn write_char_fields(out: &mut String, strike: Option<bool>, spacing_cpt: Option<i32>) {
    if let Some(s) = strike {
        let _ = write!(out, ",\"strike\":{s}");
    }
    if let Some(v) = spacing_cpt {
        let _ = write!(out, ",\"spc\":{v}");
    }
}

pub(crate) fn num(obj: &JsonObject, key: &str) -> Result<Option<f64>, EasyOfficeError> {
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

fn flag_def(obj: &JsonObject, key: &str, def: bool) -> Result<bool, EasyOfficeError> {
    match field(obj, key) {
        None => Ok(def),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid(format!("슬라이드 '{key}'는 true/false여야 합니다."))),
    }
}

fn opt_hex(obj: &JsonObject, key: &str) -> Result<Option<String>, EasyOfficeError> {
    let Some(raw) = opt_str(obj, key)? else {
        return Ok(None);
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    normalize_hex_color(raw)
        .map(Some)
        .ok_or_else(|| invalid(format!("슬라이드 '{key}'는 RRGGBB 색이어야 합니다: {raw}")))
}

fn push_f64(out: &mut String, v: f64) {
    let r = (v * 1000.0).round() / 1000.0;
    let _ = write!(out, "{}", if r == 0.0 { 0.0 } else { r });
}

pub(crate) fn parse_font_scheme(
    obj: &JsonObject,
) -> Result<Option<ThemeFontScheme>, EasyOfficeError> {
    let Some(v) = field(obj, "fontScheme") else {
        return Ok(None);
    };
    let o = as_object(v, "fontScheme")?;
    let name = opt_str(o, "name")?.unwrap_or("EasyOffice");
    let mj_lt = opt_str(o, "majorLatin")?
        .ok_or_else(|| invalid("테마 글꼴에 'majorLatin'이 필요합니다."))?;
    let mj_ea = opt_str(o, "majorEa")?.unwrap_or(mj_lt);
    let mn_lt = opt_str(o, "minorLatin")?
        .ok_or_else(|| invalid("테마 글꼴에 'minorLatin'이 필요합니다."))?;
    let mn_ea = opt_str(o, "minorEa")?.unwrap_or(mn_lt);
    let fs = ThemeFontScheme::checked(name, mj_lt, mj_ea, mn_lt, mn_ea)
        .ok_or_else(|| invalid("테마 글꼴 이름이 올바르지 않습니다."))?;
    fs.validate()?;
    Ok(Some(fs))
}

pub(crate) fn write_font_scheme(
    out: &mut String,
    fs: &ThemeFontScheme,
    push_str: fn(&mut String, &str),
) {
    out.push_str(",\"fontScheme\":{\"name\":");
    push_str(out, &fs.name);
    out.push_str(",\"majorLatin\":");
    push_str(out, &fs.major_latin);
    out.push_str(",\"majorEa\":");
    push_str(out, &fs.major_ea);
    out.push_str(",\"minorLatin\":");
    push_str(out, &fs.minor_latin);
    out.push_str(",\"minorEa\":");
    push_str(out, &fs.minor_ea);
    out.push('}');
}

pub(crate) fn parse_master_defaults(
    obj: &JsonObject,
) -> Result<Option<MasterTextDefaults>, EasyOfficeError> {
    let Some(v) = field(obj, "masterDefaults") else {
        return Ok(None);
    };
    let o = as_object(v, "masterDefaults")?;
    let md = MasterTextDefaults {
        title_size_pt: num(o, "titleSizePt")?.unwrap_or(DEFAULT_MASTER_TITLE_PT),
        title_color: opt_hex(o, "titleColor")?,
        body_size_pt: num(o, "bodySizePt")?.unwrap_or(DEFAULT_MASTER_BODY_PT),
        body_color: opt_hex(o, "bodyColor")?,
    };
    md.validate()?;
    Ok((!md.is_default()).then_some(md))
}

pub(crate) fn write_master_defaults(
    out: &mut String,
    md: &MasterTextDefaults,
    push_str: fn(&mut String, &str),
) {
    out.push_str(",\"masterDefaults\":{\"titleSizePt\":");
    push_f64(out, md.title_size_pt);
    if let Some(c) = &md.title_color {
        out.push_str(",\"titleColor\":");
        push_str(out, c);
    }
    out.push_str(",\"bodySizePt\":");
    push_f64(out, md.body_size_pt);
    if let Some(c) = &md.body_color {
        out.push_str(",\"bodyColor\":");
        push_str(out, c);
    }
    out.push('}');
}

pub(crate) fn parse_fill_ext(
    v: &StrictJsonValue,
    images: &ImageRefs,
    total_img_bytes: &mut usize,
) -> Result<SlideElementFill, EasyOfficeError> {
    let o = as_object(v, "fillExt")?;
    match opt_str(o, "kind")? {
        Some("gradient") => {
            let from = opt_hex(o, "from")?
                .ok_or_else(|| invalid("그라데이션 채우기에 'from' 색이 필요합니다."))?;
            let to = opt_hex(o, "to")?
                .ok_or_else(|| invalid("그라데이션 채우기에 'to' 색이 필요합니다."))?;
            let angle = num(o, "angleDeg")?.unwrap_or(0.0).rem_euclid(360.0).round() as u16 % 360;
            let f = SlideElementFill::Gradient {
                from,
                to,
                angle_deg: angle,
            };
            f.validate()?;
            Ok(f)
        }
        Some("picture") => {
            if let Some(shared) = image_by_ref(o, images)? {
                return Ok(SlideElementFill::Picture(shared));
            }
            let b64 = opt_str(o, "dataBase64")?
                .or(opt_str(o, "data")?)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    invalid("그림 채우기에 'imageRef' 또는 'dataBase64'가 필요합니다.")
                })?;
            let bytes = base64_codec::decode(b64)
                .ok_or_else(|| invalid("그림 채우기 Base64 디코딩에 실패했습니다."))?;
            *total_img_bytes = total_img_bytes.saturating_add(bytes.len());
            if *total_img_bytes > MAX_SLIDE_TOTAL_IMAGE_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "슬라이드 전체 이미지 크기가 상한(128 MiB)을 초과했습니다.".to_string(),
                ));
            }
            Ok(SlideElementFill::Picture(RichImage::new(bytes, "")?))
        }
        other => Err(invalid(format!(
            "지원하지 않는 채우기 확장 유형: {}",
            other.unwrap_or("")
        ))),
    }
}

pub(crate) fn write_fill_ext(
    out: &mut String,
    key: &str,
    fill: &SlideElementFill,
    table: &ImageTable,
    push_str: fn(&mut String, &str),
) {
    match fill {
        SlideElementFill::Gradient {
            from,
            to,
            angle_deg,
        } => {
            let _ = write!(
                out,
                ",\"{key}\":{{\"kind\":\"gradient\",\"from\":\"{from}\",\"to\":\"{to}\",\"angleDeg\":{angle_deg}}}"
            );
        }
        SlideElementFill::Picture(img) => {
            let _ = write!(out, ",\"{key}\":{{\"kind\":\"picture\",\"imageRef\":");
            push_str(out, &table.id_of(img));
            out.push('}');
        }
    }
}

pub(crate) fn parse_extrusion(obj: &JsonObject) -> Result<Option<f64>, EasyOfficeError> {
    let Some(v) = num(obj, "extrusionPt")? else {
        return Ok(None);
    };
    if !(0.0..=MAX_TEXT_EXTRUSION_PT).contains(&v) {
        return Err(invalid(format!(
            "글자 3차원 깊이는 0~{MAX_TEXT_EXTRUSION_PT}pt여야 합니다."
        )));
    }
    Ok((v > 0.0).then_some(v))
}

pub(crate) fn parse_rich_paragraphs(
    v: &StrictJsonValue,
) -> Result<Vec<SlideRichParagraph>, EasyOfficeError> {
    let arr = as_array(v, "paragraphs")?;
    if arr.len() > MAX_SLIDE_RICH_PARAS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 문단 수가 상한({MAX_SLIDE_RICH_PARAS})을 초과했습니다."
        )));
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let o = as_object(item, "paragraphs[]")?;
        let lvl = num(o, "level")?.unwrap_or(0.0);
        if lvl.fract() != 0.0 || !(0.0..=f64::from(MAX_SLIDE_OUTLINE_LEVEL)).contains(&lvl) {
            return Err(invalid("문단 들여쓰기 수준은 0~4 정수여야 합니다."));
        }
        let align = opt_str(o, "align")?
            .map(|s| {
                SlideTextAlign::parse(s)
                    .ok_or_else(|| invalid(format!("알 수 없는 문단 정렬 값: {s}")))
            })
            .transpose()?;
        let para = field(o, "para").map(parse_para_mini).transpose()?;
        let raw_runs =
            field(o, "runs").ok_or_else(|| invalid("서식 문단에 'runs' 배열이 필요합니다."))?;
        let run_arr = as_array(raw_runs, "runs")?;
        if run_arr.len() > MAX_SLIDE_RUNS_PER_PARA {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "슬라이드 문단 런 수가 상한({MAX_SLIDE_RUNS_PER_PARA})을 초과했습니다."
            )));
        }
        let mut runs = Vec::with_capacity(run_arr.len());
        for rv in run_arr {
            let ro = as_object(rv, "runs[]")?;
            let opt_b = |k: &str| -> Result<Option<bool>, EasyOfficeError> {
                match field(ro, k) {
                    None => Ok(None),
                    Some(v) => v
                        .as_bool()
                        .map(Some)
                        .ok_or_else(|| invalid(format!("런 '{k}'는 true/false여야 합니다."))),
                }
            };
            let face_opt = |k: &str| -> Result<Option<String>, EasyOfficeError> {
                match opt_str(ro, k)? {
                    None | Some("") => Ok(None),
                    Some(s) if clean_face(s).as_deref() == Some(s) => Ok(Some(s.to_string())),
                    Some(_) => Err(invalid(format!("런 '{k}' 글꼴 이름이 올바르지 않습니다."))),
                }
            };
            let run = SlideTextRun {
                text: opt_str(ro, "text")?.unwrap_or("").to_string(),
                bold: opt_b("bold")?,
                italic: opt_b("italic")?,
                underline: opt_b("underline")?,
                color: opt_hex(ro, "color")?,
                font_size_pt: num(ro, "fontSizePt")?,
                font: face_opt("font")?,
                east_font: face_opt("eastFont")?,
                strike: opt_b("strike")?,
                spacing_cpt: parse_spc(ro)?,
            };
            run.validate()?;
            runs.push(run);
        }
        let p = SlideRichParagraph {
            level: lvl as u8,
            align,
            para,
            runs,
        };
        p.validate()?;
        out.push(p);
    }
    Ok(out)
}

fn parse_para_mini(v: &StrictJsonValue) -> Result<SlideParaFmt, EasyOfficeError> {
    let o = as_object(v, "para")?;
    let bullet = match field(o, "bullet") {
        None => SlideBullet::None,
        Some(bv) => {
            let bo = as_object(bv, "bullet")?;
            match opt_str(bo, "kind")? {
                None | Some("none") => SlideBullet::None,
                Some("char") => {
                    let mut chars = opt_str(bo, "char")?.unwrap_or("").chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => SlideBullet::Char(c),
                        _ => return Err(invalid("글머리 기호는 한 글자여야 합니다.")),
                    }
                }
                Some("number") => SlideBullet::Number(
                    opt_str(bo, "style")?
                        .and_then(SlideNumberStyle::parse)
                        .unwrap_or(SlideNumberStyle::ArabicPeriod),
                ),
                Some(other) => return Err(invalid(format!("지원하지 않는 글머리 기호: {other}"))),
            }
        }
    };
    let pct = num(o, "lineSpacingPct")?.map(|n| n.round() as u16);
    Ok(SlideParaFmt {
        justify: flag_def(o, "justify", false)?,
        bullet,
        line_spacing_pct: pct,
        space_before_pt: num(o, "spaceBeforePt")?,
        space_after_pt: num(o, "spaceAfterPt")?,
    })
}

pub(crate) fn write_rich_paragraphs(
    out: &mut String,
    paras: &[SlideRichParagraph],
    push_str: fn(&mut String, &str),
) {
    if paras.is_empty() {
        return;
    }
    out.push_str(",\"paragraphs\":[");
    for (pi, p) in paras.iter().enumerate() {
        if pi > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"level\":{}", p.level);
        if let Some(a) = p.align {
            let _ = write!(out, ",\"align\":\"{}\"", a.as_str());
        }
        if let Some(pf) = &p.para {
            let _ = write!(out, ",\"para\":{{\"justify\":{}", pf.justify);
            if let Some(pct) = pf.line_spacing_pct {
                let _ = write!(out, ",\"lineSpacingPct\":{pct}");
            }
            if let Some(v) = pf.space_before_pt {
                out.push_str(",\"spaceBeforePt\":");
                push_f64(out, v);
            }
            if let Some(v) = pf.space_after_pt {
                out.push_str(",\"spaceAfterPt\":");
                push_f64(out, v);
            }
            match pf.bullet {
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
            out.push('}');
        }
        out.push_str(",\"runs\":[");
        for (ri, r) in p.runs.iter().enumerate() {
            if ri > 0 {
                out.push(',');
            }
            out.push_str("{\"text\":");
            push_str(out, &r.text);
            if let Some(b) = r.bold {
                let _ = write!(out, ",\"bold\":{b}");
            }
            if let Some(i) = r.italic {
                let _ = write!(out, ",\"italic\":{i}");
            }
            if let Some(u) = r.underline {
                let _ = write!(out, ",\"underline\":{u}");
            }
            if let Some(c) = &r.color {
                out.push_str(",\"color\":");
                push_str(out, c);
            }
            if let Some(sz) = r.font_size_pt {
                out.push_str(",\"fontSizePt\":");
                push_f64(out, sz);
            }
            if let Some(f) = &r.font {
                out.push_str(",\"font\":");
                push_str(out, f);
            }
            if let Some(ef) = &r.east_font {
                out.push_str(",\"eastFont\":");
                push_str(out, ef);
            }
            write_char_fields(out, r.strike, r.spacing_cpt);
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push(']');
}

pub(crate) fn parse_media_opts(v: &StrictJsonValue) -> Result<MediaPlaybackOpts, EasyOfficeError> {
    let o = as_object(v, "mediaOpts")?;
    let vol = num(o, "volumePct")?.unwrap_or(80.0);
    if !(0.0..=100.0).contains(&vol) {
        return Err(invalid("미디어 볼륨은 0~100%여야 합니다."));
    }
    let st = num(o, "trimStartMs")?.unwrap_or(0.0);
    if !(0.0..=f64::from(MAX_MEDIA_TRIM_MS)).contains(&st) {
        return Err(invalid("미디어 시작 시간이 허용 범위를 벗어났습니다."));
    }
    let end = match num(o, "trimEndMs")? {
        None => None,
        Some(e) if (0.0..=f64::from(MAX_MEDIA_TRIM_MS)).contains(&e) => Some(e.round() as u32),
        Some(_) => return Err(invalid("미디어 종료 시간이 허용 범위를 벗어났습니다.")),
    };
    let opts = MediaPlaybackOpts {
        auto_play: flag_def(o, "autoPlay", false)?,
        loop_playback: flag_def(o, "loop", false)?,
        volume_pct: vol.round() as u8,
        hide_during_show: flag_def(o, "hideDuringShow", false)?,
        trim_start_ms: st.round() as u32,
        trim_end_ms: end,
    };
    opts.validate()?;
    Ok(opts)
}

pub(crate) fn write_media_opts(out: &mut String, o: &MediaPlaybackOpts) {
    if o.is_default() {
        return;
    }
    let _ = write!(
        out,
        ",\"mediaOpts\":{{\"autoPlay\":{},\"loop\":{},\"volumePct\":{},\"hideDuringShow\":{},\"trimStartMs\":{}",
        o.auto_play, o.loop_playback, o.volume_pct, o.hide_during_show, o.trim_start_ms
    );
    if let Some(end) = o.trim_end_ms {
        let _ = write!(out, ",\"trimEndMs\":{end}");
    }
    out.push('}');
}

pub(crate) fn parse_anim_sound_json(
    obj: &JsonObject,
) -> Result<Option<SlideAnimSound>, EasyOfficeError> {
    let Some(raw) = opt_str(obj, "sound")? else {
        return Ok(None);
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let name = SlideAnimSound::checked_name(raw)
        .ok_or_else(|| invalid("애니메이션 소리 이름이 올바르지 않습니다."))?;
    Ok(Some(SlideAnimSound { name, audio: None }))
}

pub(crate) fn write_text_fx(
    out: &mut String,
    t: &TextEffects,
    table: &ImageTable,
    push_str: fn(&mut String, &str),
) {
    out.push_str(",\"wordArt\":{");
    let mut first = true;
    let mut sep = |out: &mut String| {
        out.push_str(if first { "" } else { "," });
        first = false;
    };
    if let Some(w) = &t.warp {
        sep(out);
        out.push_str("\"warp\":{\"preset\":");
        push_str(out, &w.preset);
        out.push_str(",\"adj\":{");
        for (i, (name, v)) in w.adj.iter().enumerate() {
            let _ = write!(out, "{}\"{name}\":{v}", if i > 0 { "," } else { "" });
        }
        out.push_str("}}");
    }
    if let Some(o) = &t.outline {
        sep(out);
        let _ = write!(out, "\"outline\":{{\"color\":\"{}\",\"widthPt\":", o.color);
        push_f64(out, o.width_pt);
        out.push('}');
    }
    if let Some(s) = &t.shadow {
        sep(out);
        let _ = write!(
            out,
            "\"shadow\":{{\"color\":\"{}\",\"alphaPct\":{},\"blurPt\":",
            s.color, s.alpha_pct
        );
        push_f64(out, s.blur_pt);
        out.push_str(",\"distPt\":");
        push_f64(out, s.dist_pt);
        out.push_str(",\"angleDeg\":");
        push_f64(out, s.angle_deg);
        out.push('}');
    }
    if let Some(r) = &t.reflection {
        sep(out);
        let _ = write!(
            out,
            "\"reflection\":{{\"alphaPct\":{},\"sizePct\":{},\"distPt\":",
            r.alpha_pct, r.size_pct
        );
        push_f64(out, r.dist_pt);
        out.push('}');
    }
    if let Some(g) = &t.glow {
        sep(out);
        let _ = write!(out, "\"glow\":{{\"color\":\"{}\",\"radiusPt\":", g.color);
        push_f64(out, g.radius_pt);
        let _ = write!(out, ",\"alphaPct\":{}}}", g.alpha_pct);
    }
    if let Some(fill) = &t.fill {
        let mut tmp = String::new();
        write_fill_ext(&mut tmp, "fill", fill, table, push_str);
        sep(out);
        out.push_str(tmp.trim_start_matches(','));
    }
    if let Some(pt) = t.extrusion_pt.filter(|&p| p > 0.0) {
        sep(out);
        out.push_str("\"extrusionPt\":");
        push_f64(out, pt);
    }
    out.push('}');
}

pub(crate) fn parse_bullet_levels(obj: &JsonObject) -> Result<Vec<u8>, EasyOfficeError> {
    let Some(v) = field(obj, "bulletLevels") else {
        return Ok(Vec::new());
    };
    let arr = as_array(v, "bulletLevels")?;
    if arr.len() > MAX_SLIDE_RICH_PARAS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 개요 수준 수가 상한({MAX_SLIDE_RICH_PARAS})을 초과했습니다."
        )));
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let StrictJsonValue::Number(raw) = item else {
            return Err(invalid("bulletLevels 항목은 정수여야 합니다."));
        };
        let lvl = raw
            .parse::<u8>()
            .ok()
            .filter(|&l| l <= MAX_SLIDE_OUTLINE_LEVEL)
            .ok_or_else(|| invalid("bulletLevels 항목은 0~4여야 합니다."))?;
        out.push(lvl);
    }
    Ok(out)
}

/// Parses `handoutFooter` from deck JSON (Fail-Closed on invalid types or oversized strings).
pub(crate) fn parse_handout_footer(obj: &JsonObject) -> Result<HandoutFooter, EasyOfficeError> {
    let Some(v) = field(obj, "handoutFooter") else {
        return Ok(HandoutFooter::default());
    };
    if matches!(v, StrictJsonValue::Null) {
        return Ok(HandoutFooter::default());
    }
    let o = as_object(v, "handoutFooter")?;
    let date = match field(o, "date") {
        None | Some(StrictJsonValue::Null) => SlideDate::None,
        Some(d) => {
            let d = as_object(d, "handoutFooter.date")?;
            match opt_str(d, "kind")? {
                Some("auto") => SlideDate::Auto,
                Some("fixed") => {
                    let t = opt_str(d, "text")?.unwrap_or("").trim();
                    if t.is_empty() {
                        SlideDate::Auto
                    } else {
                        SlideDate::Fixed(t.to_string())
                    }
                }
                other => {
                    return Err(invalid(format!(
                        "지원하지 않는 유인물 날짜 종류: {}",
                        other.unwrap_or("(없음)")
                    )));
                }
            }
        }
    };
    let header = opt_str(o, "header")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let footer = opt_str(o, "footer")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let page_number = flag_def(o, "pageNumber", false)?;
    let hf = HandoutFooter {
        date,
        header,
        footer,
        page_number,
    };
    hf.validate()?;
    Ok(hf)
}

/// Serializes `handoutFooter` onto deck JSON when non-default.
pub(crate) fn write_handout_footer(
    out: &mut String,
    hf: &HandoutFooter,
    push_str: fn(&mut String, &str),
) {
    if hf.is_default() {
        return;
    }
    out.push_str(",\"handoutFooter\":{");
    let mut first = true;
    let sep = |out: &mut String, first: &mut bool| {
        if !*first {
            out.push(',');
        }
        *first = false;
    };
    match &hf.date {
        SlideDate::None => {}
        SlideDate::Auto => {
            sep(out, &mut first);
            out.push_str("\"date\":{\"kind\":\"auto\"}");
        }
        SlideDate::Fixed(t) => {
            sep(out, &mut first);
            out.push_str("\"date\":{\"kind\":\"fixed\",\"text\":");
            push_str(out, t);
            out.push('}');
        }
    }
    if let Some(h) = hf.header.as_deref().filter(|s| !s.is_empty()) {
        sep(out, &mut first);
        out.push_str("\"header\":");
        push_str(out, h);
    }
    if let Some(f) = hf.footer.as_deref().filter(|s| !s.is_empty()) {
        sep(out, &mut first);
        out.push_str("\"footer\":");
        push_str(out, f);
    }
    if hf.page_number {
        sep(out, &mut first);
        out.push_str("\"pageNumber\":true");
    }
    out.push('}');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_bullet_levels_rejects_arrays_beyond_budget() {
        let items: Vec<StrictJsonValue> = (0..=MAX_SLIDE_RICH_PARAS)
            .map(|_| StrictJsonValue::Number("0".to_string()))
            .collect();
        let obj = vec![("bulletLevels".to_string(), StrictJsonValue::Array(items))];
        assert!(matches!(
            parse_bullet_levels(&obj),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
    }
}
