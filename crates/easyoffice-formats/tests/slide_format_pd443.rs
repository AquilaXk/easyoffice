//! Strikethrough, character spacing, transition duration and transition sound of a slide deck (PD-443): PPTX and ODP round
//! trips and the limits the readers and the validator keep against hostile values.

use easyoffice_formats::{
    AnimDir, EasyOfficeError, ElementFx, MediaClip, MediaFormat, OdfCodec, OoxmlCodec, RichSlide,
    RichSlideDeck, SlideAnimSound, SlideBox, SlideElement, SlideExt, SlideRichParagraph,
    SlideShapeType, SlideTextAlign, SlideTextRun, SlideTransition, ZipArchiveCodec,
    ZipSecurityPolicy, MAX_SPACING_CPT, MAX_TRANSITION_MS,
};

fn wav(extra: usize) -> MediaClip {
    let data_bytes = (4 + extra) as u32;
    let mut buf = Vec::new();
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&8000u32.to_le_bytes());
    buf.extend_from_slice(&16000u32.to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    buf.resize(buf.len() + data_bytes as usize, 1);
    MediaClip::new(buf, MediaFormat::Wav).expect("valid wav")
}

fn text_box(id: &str, text: &str) -> SlideElement {
    SlideElement::TextBox {
        id: id.into(),
        rect: SlideBox {
            x: 40.0,
            y: 40.0,
            w: 300.0,
            h: 80.0,
        },
        text: text.into(),
        font_size_pt: 20.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Left,
        color: Some("111827".into()),
        fill: None,
        role: None,
    }
}

fn shape(id: &str) -> SlideElement {
    SlideElement::Shape {
        id: id.into(),
        rect: SlideBox {
            x: 60.0,
            y: 200.0,
            w: 200.0,
            h: 90.0,
        },
        shape_type: SlideShapeType::Rect,
        text: "도형".into(),
        fill: Some("2563EB".into()),
        stroke: None,
        stroke_width_pt: 1.0,
        color: Some("FFFFFF".into()),
        font_size_pt: 16.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Center,
    }
}

fn fx_with(id: &str, strike: bool, spacing_cpt: Option<i32>) -> ElementFx {
    let mut fx = ElementFx::new(id);
    fx.strike = strike;
    fx.spacing_cpt = spacing_cpt;
    fx
}

fn deck(elements: Vec<SlideElement>, ext: SlideExt) -> RichSlideDeck {
    RichSlideDeck {
        title: "서식".into(),
        slides: vec![RichSlide {
            title: "제목".into(),
            elements,
            transition: SlideTransition::Wipe,
            ext,
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    }
}

fn timing_ext(sound: Option<SlideAnimSound>) -> SlideExt {
    SlideExt {
        transition_dir: Some(AnimDir::Bottom),
        advance_after_ms: Some(3000),
        transition_ms: Some(1500),
        transition_sound: sound,
        ..SlideExt::default()
    }
}

fn ding() -> SlideAnimSound {
    SlideAnimSound {
        name: "ding".into(),
        audio: Some(wav(128)),
    }
}

/// The entries of a package with `part` rewritten by `edit`.
fn patched(bytes: &[u8], part: &str, edit: impl Fn(&str) -> String) -> Vec<u8> {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).expect("unpack");
    let pairs: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| {
            if e.path == part {
                let text = String::from_utf8(e.data).expect("utf8 part");
                (e.path, edit(&text).into_bytes())
            } else {
                (e.path, e.data)
            }
        })
        .collect();
    ZipArchiveCodec::pack(&pairs).expect("repack")
}

fn two_fx() -> SlideExt {
    let mut ext = timing_ext(Some(ding()));
    ext.fx = vec![
        fx_with("t1", true, Some(-150)),
        fx_with("s1", false, Some(600)),
    ];
    ext
}

#[test]
fn pptx_keeps_strike_spacing_duration_and_sound() {
    let d = deck(vec![text_box("t1", "취소선"), shape("s1")], two_fx());
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    let s = &read.slides[0];
    let t1 = s.ext.fx_of("t1").expect("t1 fx");
    assert!(t1.strike);
    assert_eq!(t1.spacing_cpt, Some(-150));
    let s1 = s.ext.fx_of("s1").expect("s1 fx");
    assert!(!s1.strike);
    assert_eq!(s1.spacing_cpt, Some(600));
    assert_eq!(s.transition, SlideTransition::Wipe);
    assert_eq!(s.ext.transition_dir, Some(AnimDir::Bottom));
    assert_eq!(s.ext.advance_after_ms, Some(3000));
    assert_eq!(s.ext.transition_ms, Some(1500));
    let snd = s.ext.transition_sound.as_ref().expect("sound");
    assert_eq!(snd.name, "ding");
    assert_eq!(
        snd.audio.as_ref().map(|c| c.bytes().to_vec()),
        ding().audio.map(|c| c.bytes().to_vec())
    );
}

#[test]
fn pptx_writes_the_standard_attributes() {
    let d = deck(vec![text_box("t1", "x")], {
        let mut ext = timing_ext(None);
        ext.fx = vec![fx_with("t1", true, Some(300))];
        ext
    });
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let entries = ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()).expect("unpack");
    let xml = entries
        .iter()
        .find(|e| e.path == "ppt/slides/slide1.xml")
        .map(|e| String::from_utf8_lossy(&e.data).into_owned())
        .expect("slide1");
    assert!(xml.contains("strike=\"sngStrike\""), "{xml}");
    assert!(xml.contains("spc=\"300\""));
    assert!(xml.contains("p14:dur=\"1500\""));
    assert!(xml.contains("<mc:Fallback><p:transition spd=\"slow\""));
}

#[test]
fn pptx_rich_runs_keep_their_own_strike_and_spacing() {
    let mut fx = fx_with("t1", false, None);
    fx.paragraphs = vec![SlideRichParagraph {
        level: 0,
        align: Some(SlideTextAlign::Left),
        para: None,
        runs: vec![
            SlideTextRun {
                text: "앞".into(),
                ..SlideTextRun::default()
            },
            SlideTextRun {
                text: "뒤".into(),
                strike: Some(true),
                spacing_cpt: Some(450),
                ..SlideTextRun::default()
            },
        ],
    }];
    let d = deck(
        vec![text_box("t1", "앞뒤")],
        SlideExt {
            fx: vec![fx],
            ..SlideExt::default()
        },
    );
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    let runs = &read.slides[0].ext.fx_of("t1").expect("fx").paragraphs[0].runs;
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].strike, Some(false));
    assert_eq!(runs[0].spacing_cpt, Some(0));
    assert_eq!(runs[1].strike, Some(true));
    assert_eq!(runs[1].spacing_cpt, Some(450));
}

#[test]
fn pptx_run_without_spacing_stays_without_it_beside_an_element_that_has_some() {
    // The element's spacing is the first run's; a later run that has none must not get it back on a save.
    let mut fx = fx_with("t1", true, Some(300));
    fx.paragraphs = vec![SlideRichParagraph {
        level: 0,
        align: Some(SlideTextAlign::Left),
        para: None,
        runs: vec![
            SlideTextRun {
                text: "앞".into(),
                strike: Some(true),
                spacing_cpt: Some(300),
                ..SlideTextRun::default()
            },
            SlideTextRun {
                text: "뒤".into(),
                strike: Some(false),
                spacing_cpt: Some(0),
                ..SlideTextRun::default()
            },
        ],
    }];
    let d = deck(
        vec![text_box("t1", "앞뒤")],
        SlideExt {
            fx: vec![fx],
            ..SlideExt::default()
        },
    );
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let once = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    let runs = &once.slides[0].ext.fx_of("t1").expect("fx").paragraphs[0].runs;
    assert_eq!(
        (runs[1].strike, runs[1].spacing_cpt),
        (Some(false), Some(0))
    );
    let again = OoxmlCodec::pack_pptx_rich(&once, false).expect("pack again");
    let twice = OoxmlCodec::unpack_pptx_rich(&again).expect("unpack again");
    assert_eq!(
        twice.slides[0].ext.fx_of("t1").expect("fx").paragraphs,
        once.slides[0].ext.fx_of("t1").expect("fx").paragraphs
    );
}

#[test]
fn pptx_hostile_values_are_dropped_on_read() {
    let d = deck(vec![text_box("t1", "x")], {
        let mut ext = timing_ext(None);
        ext.fx = vec![fx_with("t1", true, Some(300))];
        ext
    });
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    for (needle, hostile) in [
        ("spc=\"300\"", "spc=\"400001\""),
        ("spc=\"300\"", "spc=\"-2147483648\""),
        ("spc=\"300\"", "spc=\"99999999999999999999\""),
        ("spc=\"300\"", "spc=\"abc\""),
    ] {
        let evil = patched(&bytes, "ppt/slides/slide1.xml", |x| {
            x.replace(needle, hostile)
        });
        let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("still opens");
        assert_eq!(
            read.slides[0].ext.fx_of("t1").and_then(|f| f.spacing_cpt),
            None,
            "{hostile}"
        );
    }
    for hostile in [
        "p14:dur=\"60001\"",
        "p14:dur=\"-1\"",
        "p14:dur=\"4294967296\"",
        "p14:dur=\"x\"",
    ] {
        let evil = patched(&bytes, "ppt/slides/slide1.xml", |x| {
            x.replace("p14:dur=\"1500\"", hostile)
        });
        let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("still opens");
        assert_eq!(read.slides[0].ext.transition_ms, None, "{hostile}");
        assert_eq!(read.slides[0].transition, SlideTransition::Wipe);
    }
    // A double strike is not the single strikethrough the editor offers.
    let evil = patched(&bytes, "ppt/slides/slide1.xml", |x| {
        x.replace("strike=\"sngStrike\"", "strike=\"dblStrike\"")
    });
    let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("opens");
    assert!(!read.slides[0].ext.fx_of("t1").is_some_and(|f| f.strike));
}

#[test]
fn pptx_sound_that_is_not_audio_or_not_in_the_package_is_dropped() {
    let d = deck(vec![text_box("t1", "x")], timing_ext(Some(ding())));
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    // A relationship id the part does not have.
    let evil = patched(&bytes, "ppt/slides/slide1.xml", |x| {
        x.replace("r:embed=\"rId", "r:embed=\"rIdMissing")
    });
    let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("opens");
    assert!(read.slides[0].ext.transition_sound.is_none());
}

#[test]
fn odp_keeps_strike_spacing_duration_and_sound() {
    let d = deck(vec![text_box("t1", "취소선"), shape("s1")], two_fx());
    let bytes = OdfCodec::pack_odp_rich(&d).expect("pack");
    let read = OdfCodec::unpack_odp_rich(&bytes).expect("unpack");
    let s = &read.slides[0];
    let t1 = s.ext.fx_of("t1").expect("t1 fx");
    assert!(t1.strike);
    assert_eq!(t1.spacing_cpt, Some(-150));
    let s1 = s.ext.fx_of("s1");
    assert!(!s1.is_some_and(|f| f.strike));
    assert_eq!(s1.and_then(|f| f.spacing_cpt), Some(600));
    assert_eq!(s.ext.advance_after_ms, Some(3000));
    assert_eq!(s.ext.transition_ms, Some(1500));
    let snd = s.ext.transition_sound.as_ref().expect("sound");
    assert_eq!(
        snd.audio.as_ref().map(|c| c.bytes().to_vec()),
        ding().audio.map(|c| c.bytes().to_vec())
    );
}

#[test]
fn odp_writes_the_standard_attributes() {
    let d = deck(vec![text_box("t1", "x"), shape("s1")], two_fx());
    let bytes = OdfCodec::pack_odp_rich(&d).expect("pack");
    let entries = ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()).expect("unpack");
    let xml = entries
        .iter()
        .find(|e| e.path == "content.xml")
        .map(|e| String::from_utf8_lossy(&e.data).into_owned())
        .expect("content");
    assert!(xml.contains("style:text-line-through-style=\"solid\""));
    assert!(xml.contains("fo:letter-spacing=\"-1.50pt\""));
    assert!(xml.contains("smil:dur=\"PT00H00M01.500S\""));
    assert!(xml.contains("presentation:transition-speed=\"slow\""));
    assert!(xml.contains("<presentation:sound xlink:href=\"Media/media1.wav\""));
}

#[test]
fn odp_hostile_values_are_dropped_on_read() {
    let d = deck(vec![text_box("t1", "x"), shape("s1")], two_fx());
    let bytes = OdfCodec::pack_odp_rich(&d).expect("pack");
    for hostile in ["PT99H00M00S", "PT00H01M00.001S", "garbage", "PT-1S"] {
        let evil = patched(&bytes, "content.xml", |x| {
            x.replace(
                "smil:dur=\"PT00H00M01.500S\"",
                &format!("smil:dur=\"{hostile}\""),
            )
        });
        let read = OdfCodec::unpack_odp_rich(&evil).expect("opens");
        assert_eq!(read.slides[0].ext.transition_ms, None, "{hostile}");
    }
    for hostile in ["1e9pt", "4000.01pt", "-99999999cm", "NaNpt"] {
        let evil = patched(&bytes, "content.xml", |x| {
            x.replace(
                "fo:letter-spacing=\"-1.50pt\"",
                &format!("fo:letter-spacing=\"{hostile}\""),
            )
        });
        let read = OdfCodec::unpack_odp_rich(&evil).expect("opens");
        assert_eq!(
            read.slides[0].ext.fx_of("t1").and_then(|f| f.spacing_cpt),
            None,
            "{hostile}"
        );
    }
    // A sound that leaves the package, or names a part that is missing, is no sound and is counted as dropped.
    for href in [
        "../../etc/passwd.wav",
        "http://example.invalid/a.wav",
        "/abs/a.wav",
        "Media/none.wav",
    ] {
        let evil = patched(&bytes, "content.xml", |x| {
            x.replace(
                "xlink:href=\"Media/media1.wav\"",
                &format!("xlink:href=\"{href}\""),
            )
        });
        let read = OdfCodec::unpack_odp_rich(&evil).expect("opens");
        assert!(read.slides[0].ext.transition_sound.is_none(), "{href}");
        assert!(read.settings.media_dropped >= 1, "{href}");
    }
}

#[test]
fn odp_sound_that_is_a_video_is_dropped() {
    let d = deck(vec![text_box("t1", "x"), shape("s1")], two_fx());
    let bytes = OdfCodec::pack_odp_rich(&d).expect("pack");
    let mut mp4 = vec![0, 0, 0, 20];
    mp4.extend_from_slice(b"ftypisom");
    mp4.extend_from_slice(&[0; 8]);
    let entries = ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()).expect("unpack");
    let pairs: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| match e.path.as_str() {
            "Media/media1.wav" => ("Media/media1.mp4".to_string(), mp4.clone()),
            "content.xml" => (
                e.path,
                String::from_utf8(e.data)
                    .expect("utf8")
                    .replace("media1.wav", "media1.mp4")
                    .into_bytes(),
            ),
            _ => (e.path, e.data),
        })
        .collect();
    let evil = ZipArchiveCodec::pack(&pairs).expect("repack");
    let read = OdfCodec::unpack_odp_rich(&evil).expect("opens");
    assert!(read.slides[0].ext.transition_sound.is_none());
}

#[test]
fn the_validator_refuses_values_outside_the_limits() {
    let spacing = |v: i32| {
        let ext = SlideExt {
            fx: vec![fx_with("t1", false, Some(v))],
            ..SlideExt::default()
        };
        deck(vec![text_box("t1", "x")], ext).validate()
    };
    assert!(spacing(MAX_SPACING_CPT).is_ok());
    assert!(spacing(-MAX_SPACING_CPT).is_ok());
    assert!(matches!(
        spacing(MAX_SPACING_CPT + 1),
        Err(EasyOfficeError::InvalidArgument(_))
    ));
    assert!(spacing(i32::MIN).is_err());

    let run_spacing = SlideTextRun {
        text: "a".into(),
        spacing_cpt: Some(MAX_SPACING_CPT + 1),
        ..SlideTextRun::default()
    };
    assert!(run_spacing.validate().is_err());

    let with_ms = |ms: u32| {
        let ext = SlideExt {
            transition_ms: Some(ms),
            ..SlideExt::default()
        };
        deck(vec![], ext).validate()
    };
    assert!(with_ms(MAX_TRANSITION_MS).is_ok());
    assert!(with_ms(MAX_TRANSITION_MS + 1).is_err());

    // A transition sound is an audio clip: a name alone, a video clip or a markup name is refused.
    let with_sound = |s: SlideAnimSound| {
        let ext = SlideExt {
            transition_sound: Some(s),
            ..SlideExt::default()
        };
        deck(vec![], ext).validate()
    };
    assert!(with_sound(ding()).is_ok());
    assert!(with_sound(SlideAnimSound {
        name: "chime".into(),
        audio: None,
    })
    .is_err());
    let mut mp4 = vec![0, 0, 0, 20];
    mp4.extend_from_slice(b"ftypisom");
    mp4.extend_from_slice(&[0; 8]);
    assert!(with_sound(SlideAnimSound {
        name: "v".into(),
        audio: Some(MediaClip::new(mp4, MediaFormat::Mp4).expect("mp4")),
    })
    .is_err());
    assert!(with_sound(SlideAnimSound {
        name: "<b>".into(),
        audio: Some(wav(8)),
    })
    .is_err());
}

#[test]
fn transition_sounds_count_toward_the_deck_media_total() {
    // Two distinct 6 MiB clips are 12 MiB: past the 10 MiB deck total.
    let big = |fill: u8| {
        let mut c = wav(6 * 1024 * 1024 - 48);
        let mut bytes = c.bytes().to_vec();
        *bytes.last_mut().expect("bytes") = fill;
        c = MediaClip::new(bytes, MediaFormat::Wav).expect("wav");
        SlideAnimSound {
            name: "big".into(),
            audio: Some(c),
        }
    };
    let mut d = deck(vec![], timing_ext(Some(big(1))));
    assert!(d.validate().is_ok());
    let mut second = d.slides[0].clone();
    second.ext.transition_sound = Some(big(2));
    d.slides.push(second);
    assert!(matches!(
        d.validate(),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}
