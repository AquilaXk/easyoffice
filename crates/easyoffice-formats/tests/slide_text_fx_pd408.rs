//! PD-408: the equation of a text box (`mc:AlternateContent` with `a14:m`), the WordArt of a text body (`a:prstTxWarp`, run
//! outline, glow, shadow, reflection) and the motion path and trigger of an animation survive a PPTX round trip, and hostile
//! input (an equation past its bounds, a path with too many commands or numbers that are not numbers, a trigger that names
//! nothing) is left out or refused instead of read.

use easyoffice_formats::{
    deflate_zlib, AnimClass, AnimDir, AnimEffect, AnimStart, ElementFx, IeeeCrc32, OdfCodec,
    OoxmlCodec, RichImage, RichSlide, RichSlideDeck, SlideAnim, SlideBox, SlideElement, SlideExt,
    SlideMath, SlideOutline, SlideShadow, SlideTextAlign, TextEffects, TextGlow, TextReflection,
    TextWarp, ZipArchiveCodec, ZipSecurityPolicy,
};

const FRACTION: &str = "<m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath>";

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = IeeeCrc32::update(IeeeCrc32::checksum(kind), data);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

fn png() -> Vec<u8> {
    let raw: Vec<u8> = (0..2)
        .flat_map(|_| [0u8, 37, 99, 235, 255, 37, 99, 235, 255])
        .collect();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    bytes.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    bytes.extend_from_slice(&png_chunk(b"IDAT", &deflate_zlib(&raw)));
    bytes.extend_from_slice(&png_chunk(b"IEND", &[]));
    bytes
}

fn text_box(id: &str, text: &str) -> SlideElement {
    SlideElement::TextBox {
        id: id.into(),
        rect: SlideBox {
            x: 40.0,
            y: 60.0,
            w: 300.0,
            h: 80.0,
        },
        text: text.into(),
        font_size_pt: 28.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Left,
        color: Some("1F2937".into()),
        fill: None,
        role: None,
    }
}

fn deck_of(elements: Vec<SlideElement>, ext: SlideExt) -> RichSlideDeck {
    RichSlideDeck {
        title: "PD-408".into(),
        slides: vec![RichSlide {
            elements,
            ext,
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    }
}

fn round_trip(deck: &RichSlideDeck) -> RichSlideDeck {
    OoxmlCodec::unpack_pptx_rich(&OoxmlCodec::pack_pptx_rich(deck, false).unwrap()).unwrap()
}

fn fx_of(id: &str, edit: impl FnOnce(&mut ElementFx)) -> SlideExt {
    let mut fx = ElementFx::new(id);
    edit(&mut fx);
    SlideExt {
        fx: vec![fx],
        ..SlideExt::default()
    }
}

fn rewrite_slide(bytes: &[u8], edit: impl FnOnce(String) -> String) -> Vec<u8> {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    let mut edit = Some(edit);
    let out: Vec<_> = entries
        .into_iter()
        .map(|e| {
            let data = match (e.path == "ppt/slides/slide1.xml", edit.take()) {
                (true, Some(f)) => f(String::from_utf8(e.data).unwrap()).into_bytes(),
                (_, f) => {
                    edit = f;
                    e.data
                }
            };
            (e.path, data)
        })
        .collect();
    ZipArchiveCodec::pack_compressed(&out).unwrap()
}

fn anim(target: &str, class: AnimClass, effect: AnimEffect) -> SlideAnim {
    SlideAnim {
        target: target.into(),
        class,
        effect,
        start: AnimStart::OnClick,
        duration_ms: 1500,
        delay_ms: 0,
        direction: AnimDir::default(),
        option: 0,
        path: None,
        trigger: None,
        sound: None,
    }
}

#[test]
fn wordart_warp_outline_and_effects_round_trip() {
    let effects = TextEffects {
        warp: TextWarp::checked("textArchUp", &[("adj".into(), 10_800_000)]),
        outline: Some(SlideOutline {
            color: "C00000".into(),
            width_pt: 1.5,
        }),
        shadow: Some(SlideShadow {
            color: "000000".into(),
            alpha_pct: 40,
            blur_pt: 4.0,
            dist_pt: 3.0,
            angle_deg: 45.0,
        }),
        reflection: Some(TextReflection {
            alpha_pct: 50,
            size_pct: 55,
            dist_pt: 0.0,
        }),
        glow: Some(TextGlow {
            color: "FFC000".into(),
            radius_pt: 10.0,
            alpha_pct: 60,
        }),
        ..TextEffects::default()
    };
    let deck = deck_of(
        vec![text_box("w1", "워드아트")],
        fx_of("w1", |f| f.text_fx = Some(effects.clone())),
    );
    let read = round_trip(&deck);
    let fx = read.slides[0].ext.fx_of("w1").expect("effects kept");
    assert_eq!(fx.text_fx.as_ref(), Some(&effects));
    // The run's outline and shadow are the text's: the shape has neither.
    assert!(fx.outline.is_none() && fx.shadow.is_none(), "{fx:?}");
    assert_eq!(read.slides[0].ext.fx.len(), 1);
}

#[test]
fn shape_outline_and_wordart_outline_stay_apart() {
    let mut ext = fx_of("w1", |f| {
        f.outline = Some(SlideOutline {
            color: "0000FF".into(),
            width_pt: 2.0,
        });
        f.text_fx = Some(TextEffects {
            outline: Some(SlideOutline {
                color: "FF0000".into(),
                width_pt: 1.0,
            }),
            ..TextEffects::default()
        });
    });
    ext.anims.clear();
    let read = round_trip(&deck_of(vec![text_box("w1", "가")], ext));
    let fx = read.slides[0].ext.fx_of("w1").unwrap();
    assert_eq!(
        fx.outline.as_ref().map(|o| o.color.as_str()),
        Some("0000FF")
    );
    assert_eq!(
        fx.text_fx
            .as_ref()
            .and_then(|t| t.outline.as_ref())
            .map(|o| o.color.as_str()),
        Some("FF0000")
    );
}

#[test]
fn equation_round_trips_with_and_without_fallback_picture() {
    let plain = SlideMath::checked(FRACTION, None).expect("checked");
    let fallback = RichImage::new(png(), "").unwrap();
    let with_pic = SlideMath::checked(FRACTION, Some(fallback.clone())).unwrap();
    for math in [plain, with_pic] {
        let deck = deck_of(
            vec![text_box("q1", &math.text)],
            fx_of("q1", |f| f.math = Some(math.clone())),
        );
        deck.validate().unwrap();
        let read = round_trip(&deck);
        let got = read.slides[0]
            .ext
            .fx_of("q1")
            .and_then(|f| f.math.as_ref())
            .expect("equation kept");
        assert_eq!(got.omml, math.omml);
        assert_eq!(got.text, "ab");
        assert_eq!(
            got.fallback.as_ref().map(|i| i.bytes().to_vec()),
            math.fallback.as_ref().map(|i| i.bytes().to_vec())
        );
        match &read.slides[0].elements[0] {
            SlideElement::TextBox { text, .. } => assert_eq!(text, "ab"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn equation_past_its_bounds_is_not_read_and_not_accepted() {
    assert!(SlideMath::checked("<x:evil/>", None).is_none());
    assert!(SlideMath::checked("<m:oMath/><m:oMath/>", None).is_none());
    // A foreign element inside the equation is skipped with its content, as the word processor's reader does.
    let kept = SlideMath::checked(
        "<m:oMath><x:evil><m:t>bad</m:t></x:evil><m:r><m:t>a</m:t></m:r></m:oMath>",
        None,
    )
    .unwrap();
    assert_eq!(kept.text, "a");
    let deep = format!(
        "<m:oMath>{}{}</m:oMath>",
        "<m:e>".repeat(40),
        "</m:e>".repeat(40)
    );
    assert!(SlideMath::checked(&deep, None).is_none());
    let math = SlideMath::checked(FRACTION, None).unwrap();
    let deck = deck_of(
        vec![text_box("q1", "ab")],
        fx_of("q1", |f| f.math = Some(math)),
    );
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    let hostile = rewrite_slide(&bytes, |xml| {
        xml.replace("<m:f>", &"<m:e>".repeat(40))
            .replace("</m:f>", &"</m:e>".repeat(40))
    });
    let read = OoxmlCodec::unpack_pptx_rich(&hostile).unwrap();
    assert!(
        read.slides[0].elements.is_empty(),
        "an equation past the depth bound is left out"
    );
    // A model that carries OMML the reader would refuse is refused on save.
    let mut forged = SlideMath::checked(FRACTION, None).unwrap();
    forged.omml = deep;
    let deck = deck_of(
        vec![text_box("q1", "ab")],
        fx_of("q1", |f| f.math = Some(forged)),
    );
    assert!(deck.validate().is_err());
}

#[test]
fn motion_path_and_trigger_round_trip() {
    let mut path = anim("t1", AnimClass::Path, AnimEffect::MotionPath);
    path.path = Some("M 0 0 L 0.25 0.1 C 0.3 0.1 0.35 0.2 0.4 0.3 E".into());
    let mut triggered = anim("t2", AnimClass::Entrance, AnimEffect::Fade);
    triggered.trigger = Some("t1".into());
    let ext = SlideExt {
        anims: vec![path.clone(), triggered.clone()],
        ..SlideExt::default()
    };
    let deck = deck_of(vec![text_box("t1", "가"), text_box("t2", "나")], ext);
    deck.validate().unwrap();
    let read = round_trip(&deck);
    let anims = &read.slides[0].ext.anims;
    assert_eq!(anims.len(), 2, "{anims:?}");
    let got_path = anims
        .iter()
        .find(|a| a.effect == AnimEffect::MotionPath)
        .unwrap();
    assert_eq!(got_path.path, path.path);
    assert_eq!(got_path.class, AnimClass::Path);
    assert_eq!(got_path.trigger, None);
    let got_trigger = anims.iter().find(|a| a.effect == AnimEffect::Fade).unwrap();
    assert_eq!(got_trigger.trigger.as_deref(), Some("t1"));
    assert_eq!(got_trigger.target, "t2");
}

#[test]
fn hostile_paths_and_triggers_are_left_out_of_a_read_file() {
    let mut path = anim("t1", AnimClass::Path, AnimEffect::MotionPath);
    path.path = Some("M 0 0 L 0.25 0.1 E".into());
    let mut triggered = anim("t2", AnimClass::Entrance, AnimEffect::Fade);
    triggered.trigger = Some("t1".into());
    let ext = SlideExt {
        anims: vec![path, triggered],
        ..SlideExt::default()
    };
    let bytes = OoxmlCodec::pack_pptx_rich(
        &deck_of(vec![text_box("t1", "가"), text_box("t2", "나")], ext),
        false,
    )
    .unwrap();

    let many = format!("M 0 0 {}E", "L 0.1 0.1 ".repeat(300));
    for bad in [
        many.as_str(),
        "M 0 0 L nan 0 E",
        "M 0 0 L 1e30 0 E",
        "L 0 0 E",
        "M 0 0 Q 1 1 E",
    ] {
        let hostile = rewrite_slide(&bytes, |xml| xml.replace("M 0 0 L 0.25 0.1 E", bad));
        let read = OoxmlCodec::unpack_pptx_rich(&hostile).unwrap();
        assert!(
            read.slides[0]
                .ext
                .anims
                .iter()
                .all(|a| a.effect != AnimEffect::MotionPath),
            "{bad:?} must not become a path"
        );
    }
    // Both shapes get the id of the first one, so the trigger's `spid` no longer names the shape it did: an effect whose trigger
    // names no shape is left out instead of starting with the slide's clicks.
    let hostile = rewrite_slide(&bytes, |xml| {
        xml.replacen(
            "<p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"2\"/>",
            "<p:cond evt=\"onClick\" delay=\"0\"><p:tgtEl><p:spTgt spid=\"999\"/>",
            2,
        )
    });
    let read = OoxmlCodec::unpack_pptx_rich(&hostile).unwrap();
    assert!(
        read.slides[0]
            .ext
            .anims
            .iter()
            .all(|a| a.effect != AnimEffect::Fade),
        "{:?}",
        read.slides[0].ext.anims
    );
}

#[test]
fn model_refuses_bad_paths_presets_and_triggers() {
    let base = |edit: &dyn Fn(&mut SlideExt)| {
        let mut ext = fx_of("t1", |f| f.text_fx = Some(TextEffects::default()));
        edit(&mut ext);
        deck_of(vec![text_box("t1", "가")], ext).validate()
    };
    assert!(base(&|_| {}).is_ok());
    let mut p = anim("t1", AnimClass::Path, AnimEffect::MotionPath);
    p.path = Some("M 0 0 L 1 1 E".into());
    assert!(base(&|e| e.anims = vec![p.clone()]).is_ok());
    let mut missing_path = p.clone();
    missing_path.path = None;
    assert!(base(&|e| e.anims = vec![missing_path.clone()]).is_err());
    let mut loose = p.clone();
    loose.path = Some("M 0 0 L 1 1".into());
    assert!(
        base(&|e| e.anims = vec![loose.clone()]).is_err(),
        "only the canonical text is kept"
    );
    let mut dangling = anim("t1", AnimClass::Entrance, AnimEffect::Fade);
    dangling.trigger = Some("nope".into());
    assert!(base(&|e| e.anims = vec![dangling.clone()]).is_err());
    let mut wrong_class = anim("t1", AnimClass::Entrance, AnimEffect::MotionPath);
    wrong_class.path = Some("M 0 0 E".into());
    assert!(base(&|e| e.anims = vec![wrong_class.clone()]).is_err());
    let bad_warp = TextEffects {
        warp: Some(TextWarp {
            preset: "textEvil".into(),
            adj: vec![],
        }),
        ..TextEffects::default()
    };
    assert!(base(&|e| e.fx[0].text_fx = Some(bad_warp.clone())).is_err());
}

#[test]
fn a_path_of_256_commands_is_saved_and_opened_again() {
    // `M` and 255 segments: the bound as the model checks it, with the `E` the file writes after them.
    let path = format!("M 0 0 {}E", "L 0.1 0.1 ".repeat(255));
    let mut a = anim("t1", AnimClass::Path, AnimEffect::MotionPath);
    a.path = Some(path.clone());
    let ext = SlideExt {
        anims: vec![a],
        ..SlideExt::default()
    };
    let deck = deck_of(vec![text_box("t1", "가")], ext);
    deck.validate().expect("the canonical 256-command path");
    let read = round_trip(&deck);
    assert_eq!(
        read.slides[0].ext.anims[0].path.as_deref(),
        Some(path.as_str())
    );
    // One command more is refused by the model and left out of a file.
    let long = format!("M 0 0 {}E", "L 0.1 0.1 ".repeat(256));
    let mut b = anim("t1", AnimClass::Path, AnimEffect::MotionPath);
    b.path = Some(long.clone());
    let ext = SlideExt {
        anims: vec![b],
        ..SlideExt::default()
    };
    assert!(deck_of(vec![text_box("t1", "가")], ext).validate().is_err());
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    let hostile = rewrite_slide(&bytes, |xml| xml.replace(&path, &long));
    let read = OoxmlCodec::unpack_pptx_rich(&hostile).unwrap();
    assert!(read.slides[0].ext.anims.is_empty());
}

#[test]
fn the_equations_of_a_deck_are_bounded_in_the_model_and_in_a_file() {
    let math = SlideMath::checked(FRACTION, None).unwrap();
    let slide = |n: usize| {
        let elements: Vec<SlideElement> =
            (0..n).map(|i| text_box(&format!("q{i}"), "ab")).collect();
        let fx = (0..n)
            .map(|i| {
                let mut f = ElementFx::new(&format!("q{i}"));
                f.math = Some(math.clone());
                f
            })
            .collect();
        RichSlide {
            elements,
            ext: SlideExt {
                fx,
                ..SlideExt::default()
            },
            ..RichSlide::default()
        }
    };
    let deck = |slides: usize, per: usize| RichSlideDeck {
        title: "수식".into(),
        slides: (0..slides).map(|_| slide(per)).collect(),
        ..RichSlideDeck::default()
    };
    let full = deck(10, 200);
    full.validate().expect("2,000 equations");
    assert!(deck(11, 200).validate().is_err(), "2,200 equations");
    // A file with 5 more than the bound: the ones past it are left out, the file opens.
    let bytes = OoxmlCodec::pack_pptx_rich(&full, false).unwrap();
    let hostile = rewrite_slide(&bytes, |xml| {
        let start = xml.find("<mc:AlternateContent").unwrap();
        let end = xml.find("</mc:AlternateContent>").unwrap() + "</mc:AlternateContent>".len();
        let block = xml[start..end].to_string();
        xml.replace("</p:spTree>", &format!("{}</p:spTree>", block.repeat(5)))
    });
    let read = OoxmlCodec::unpack_pptx_rich(&hostile).unwrap();
    let total: usize = read
        .slides
        .iter()
        .map(|s| s.ext.fx.iter().filter(|f| f.math.is_some()).count())
        .sum();
    assert_eq!(total, 2_000);
}

#[test]
fn a_later_run_does_not_change_the_wordart_of_the_first() {
    let effects = TextEffects {
        outline: Some(SlideOutline {
            color: "C00000".into(),
            width_pt: 1.0,
        }),
        ..TextEffects::default()
    };
    let deck = deck_of(
        vec![text_box("w1", "가\n나")],
        fx_of("w1", |f| f.text_fx = Some(effects.clone())),
    );
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    // The second run gets another outline color: the text's effects are the first run's.
    let hostile = rewrite_slide(&bytes, |xml| {
        let at = xml.rfind("C00000").unwrap();
        format!("{}0000FF{}", &xml[..at], &xml[at + 6..])
    });
    let read = OoxmlCodec::unpack_pptx_rich(&hostile).unwrap();
    let got = read.slides[0]
        .ext
        .fx_of("w1")
        .unwrap()
        .text_fx
        .as_ref()
        .unwrap();
    assert_eq!(got.outline.as_ref().unwrap().color, "C00000");
}

#[test]
fn an_odp_save_says_what_it_leaves_out() {
    let mut path = anim("t1", AnimClass::Path, AnimEffect::MotionPath);
    path.path = Some("M 0 0 L 0.25 0.1 E".into());
    let mut triggered = anim("t2", AnimClass::Entrance, AnimEffect::Fade);
    triggered.trigger = Some("t1".into());
    let mut ext = fx_of("t1", |f| {
        f.math = SlideMath::checked(FRACTION, None);
        f.text_fx = Some(TextEffects {
            outline: Some(SlideOutline {
                color: "C00000".into(),
                width_pt: 1.0,
            }),
            ..TextEffects::default()
        });
    });
    ext.anims = vec![path, triggered];
    let deck = deck_of(vec![text_box("t1", "ab"), text_box("t2", "나")], ext);
    let (_, warnings) =
        easyoffice_formats::converter::UniversalFormatConverter::encode_rich_slides_with_warnings(
            &deck,
            easyoffice_formats::DocumentFormat::Odp,
        )
        .unwrap();
    for needle in ["이동 경로 1개", "트리거 1개", "워드아트", "수식 1개"] {
        assert!(
            warnings.iter().any(|w| w.contains(needle)),
            "{needle}: {warnings:?}"
        );
    }
    let plain = deck_of(vec![text_box("t1", "가")], SlideExt::default());
    let (_, none) =
        easyoffice_formats::converter::UniversalFormatConverter::encode_rich_slides_with_warnings(
            &plain,
            easyoffice_formats::DocumentFormat::Odp,
        )
        .unwrap();
    assert!(none.is_empty());
    let (_, pptx) =
        easyoffice_formats::converter::UniversalFormatConverter::encode_rich_slides_with_warnings(
            &deck,
            easyoffice_formats::DocumentFormat::Pptx,
        )
        .unwrap();
    assert!(pptx.is_empty(), "PPTX keeps all of it");
}

#[test]
fn odp_save_leaves_motion_paths_out_without_failing() {
    let mut path = anim("t1", AnimClass::Path, AnimEffect::MotionPath);
    path.path = Some("M 0 0 L 0.25 0.1 E".into());
    let mut fade = anim("t1", AnimClass::Entrance, AnimEffect::Fade);
    fade.start = AnimStart::AfterPrevious;
    let ext = SlideExt {
        anims: vec![path, fade],
        ..SlideExt::default()
    };
    let deck = deck_of(vec![text_box("t1", "가")], ext);
    let read = OdfCodec::unpack_odp_rich(&OdfCodec::pack_odp_rich(&deck).unwrap()).unwrap();
    assert!(read.slides[0]
        .ext
        .anims
        .iter()
        .all(|a| a.effect != AnimEffect::MotionPath));
}
