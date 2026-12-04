use easyoffice_formats::{
    encode_slide_pdf, AnimClass, AnimDir, AnimEffect, AnimStart, ColorScheme, DeckSettings,
    EasyOfficeError, ElementFx, MasterTextDefaults, MediaClip, MediaFormat, MediaPlaybackOpts,
    OdfCodec, OoxmlCodec, RichImage, RichImageCrop, RichSlide, RichSlideDeck, SlideAnim,
    SlideAnimSound, SlideBox, SlideElement, SlideElementFill, SlideExt, SlideGuide,
    SlideMasterLayout, SlideRichParagraph, SlideShapeType, SlideTextAlign, SlideTextRun,
    TextEffects, ThemeFontScheme, ZipArchiveCodec, ZipArchiveEntry, ZipSecurityPolicy,
    MAX_MASTER_ELEMENTS,
};

fn tiny_png() -> RichImage {
    // Minimal 1x1 RGB PNG (verified CRC).
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    RichImage::new(PNG.to_vec(), "dot").expect("valid png")
}

fn tiny_wav(extra_samples: usize) -> MediaClip {
    let data_bytes = (4 + extra_samples * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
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
    buf.resize(buf.len() + data_bytes as usize, 0);
    MediaClip::new(buf, MediaFormat::Wav).expect("valid wav")
}

#[test]
fn pptx_roundtrip_master_theme_fills_wordart_rich_text_media_and_sound() {
    let img = tiny_png();
    let wav = tiny_wav(64);
    let mut slide = RichSlide {
        title: "슬라이드 제목".to_string(),
        bullets: vec!["수준 0".into(), "수준 1".into(), "수준 2".into()],
        layout: SlideMasterLayout::TitleAndContent,
        elements: vec![
            SlideElement::Shape {
                id: "s-grad".into(),
                rect: SlideBox {
                    x: 40.0,
                    y: 40.0,
                    w: 220.0,
                    h: 90.0,
                },
                shape_type: SlideShapeType::RoundRect,
                text: "그라데이션 도형".into(),
                fill: None,
                stroke: Some("1D4ED8".into()),
                stroke_width_pt: 2.0,
                color: Some("FFFFFF".into()),
                font_size_pt: 16.0,
                bold: true,
                italic: false,
                underline: false,
                align: SlideTextAlign::Center,
            },
            SlideElement::TextBox {
                id: "t-rich".into(),
                rect: SlideBox {
                    x: 40.0,
                    y: 160.0,
                    w: 400.0,
                    h: 120.0,
                },
                text: "굵게보통\n들여쓰기".into(),
                font_size_pt: 18.0,
                bold: false,
                italic: false,
                underline: false,
                align: SlideTextAlign::Left,
                color: Some("111827".into()),
                fill: None,
                role: None,
            },
            SlideElement::TextBox {
                id: "t-wa".into(),
                rect: SlideBox {
                    x: 320.0,
                    y: 40.0,
                    w: 260.0,
                    h: 80.0,
                },
                text: "입체 워드아트".into(),
                font_size_pt: 32.0,
                bold: true,
                italic: false,
                underline: false,
                align: SlideTextAlign::Center,
                color: Some("2563EB".into()),
                fill: None,
                role: None,
            },
            SlideElement::Image {
                id: "m-clip".into(),
                rect: SlideBox {
                    x: 480.0,
                    y: 200.0,
                    w: 180.0,
                    h: 120.0,
                },
                image: img.clone(),
                alt: "오디오".into(),
            },
        ],
        ext: SlideExt {
            bullet_levels: vec![0, 1, 2],
            anims: vec![
                SlideAnim {
                    target: "s-grad".into(),
                    class: AnimClass::Entrance,
                    effect: AnimEffect::Fade,
                    start: AnimStart::OnClick,
                    duration_ms: 600,
                    delay_ms: 0,
                    direction: AnimDir::Bottom,
                    option: 0,
                    path: None,
                    trigger: None,
                    sound: Some(SlideAnimSound {
                        name: "chime".into(),
                        audio: None,
                    }),
                },
                SlideAnim {
                    target: "t-wa".into(),
                    class: AnimClass::Entrance,
                    effect: AnimEffect::Zoom,
                    start: AnimStart::AfterPrevious,
                    duration_ms: 500,
                    delay_ms: 100,
                    direction: AnimDir::Bottom,
                    option: 0,
                    path: None,
                    trigger: None,
                    sound: Some(SlideAnimSound {
                        name: "custom.wav".into(),
                        audio: Some(wav.clone()),
                    }),
                },
            ],
            ..SlideExt::default()
        },
        ..RichSlide::default()
    };

    let mut fx_grad = ElementFx::new("s-grad");
    fx_grad.fill_ext = Some(SlideElementFill::Gradient {
        from: "2563EB".into(),
        to: "7C3AED".into(),
        angle_deg: 45,
    });
    let mut fx_rich = ElementFx::new("t-rich");
    fx_rich.paragraphs = vec![
        SlideRichParagraph {
            level: 0,
            align: Some(SlideTextAlign::Left),
            para: None,
            runs: vec![
                SlideTextRun {
                    text: "굵게".into(),
                    bold: Some(true),
                    color: Some("DC2626".into()),
                    ..SlideTextRun::default()
                },
                SlideTextRun {
                    text: "보통".into(),
                    bold: Some(false),
                    italic: Some(true),
                    ..SlideTextRun::default()
                },
            ],
        },
        SlideRichParagraph {
            level: 2,
            align: Some(SlideTextAlign::Right),
            para: None,
            runs: vec![SlideTextRun {
                text: "들여쓰기".into(),
                font_size_pt: Some(14.0),
                ..SlideTextRun::default()
            }],
        },
    ];
    let mut fx_wa = ElementFx::new("t-wa");
    fx_wa.text_fx = Some(TextEffects {
        fill: Some(SlideElementFill::Gradient {
            from: "F59E0B".into(),
            to: "EF4444".into(),
            angle_deg: 90,
        }),
        extrusion_pt: Some(12.0),
        ..TextEffects::default()
    });
    let mut fx_media = ElementFx::new("m-clip");
    fx_media.media = Some(wav.clone());
    fx_media.media_opts = Some(MediaPlaybackOpts {
        auto_play: true,
        loop_playback: true,
        volume_pct: 65,
        hide_during_show: true,
        trim_start_ms: 500,
        trim_end_ms: Some(4500),
    });
    slide.ext.fx = vec![fx_grad, fx_rich, fx_wa, fx_media];

    let deck = RichSlideDeck {
        title: "완성 덱".into(),
        slides: vec![slide],
        settings: DeckSettings {
            font_scheme: ThemeFontScheme::checked(
                "나눔",
                "Arial",
                "나눔고딕",
                "Calibri",
                "나눔바른고딕",
            ),
            master_defaults: Some(MasterTextDefaults {
                title_size_pt: 40.0,
                title_color: Some("1E3A8A".into()),
                body_size_pt: 24.0,
                body_color: Some("334155".into()),
            }),
            master_elements: vec![
                SlideElement::TextBox {
                    id: "m-brand".into(),
                    rect: SlideBox {
                        x: 20.0,
                        y: 12.0,
                        w: 160.0,
                        h: 24.0,
                    },
                    text: "마스터 머리글".into(),
                    font_size_pt: 11.0,
                    bold: true,
                    italic: false,
                    underline: false,
                    align: SlideTextAlign::Left,
                    color: Some("64748B".into()),
                    fill: None,
                    role: None,
                },
                SlideElement::Image {
                    id: "m-logo".into(),
                    rect: SlideBox {
                        x: 880.0,
                        y: 12.0,
                        w: 40.0,
                        h: 40.0,
                    },
                    image: img,
                    alt: "로고".into(),
                },
            ],
            ..DeckSettings::default()
        },
        ..RichSlideDeck::default()
    };

    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack pptx");
    let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack pptx");

    assert_eq!(read.settings.font_scheme, deck.settings.font_scheme);
    assert_eq!(read.settings.master_defaults, deck.settings.master_defaults);
    assert_eq!(read.settings.master_elements.len(), 2);

    let s0 = &read.slides[0];
    assert_eq!(s0.ext.bullet_levels, vec![0, 1, 2]);
    let fg = s0.ext.fx_of("s-grad").expect("grad fx");
    assert_eq!(
        fg.fill_ext,
        Some(SlideElementFill::Gradient {
            from: "2563EB".into(),
            to: "7C3AED".into(),
            angle_deg: 45,
        })
    );
    let fr = s0.ext.fx_of("t-rich").expect("rich fx");
    assert_eq!(fr.paragraphs.len(), 2);
    assert_eq!(fr.paragraphs[0].runs.len(), 2);
    assert_eq!(fr.paragraphs[0].runs[0].bold, Some(true));
    assert_eq!(fr.paragraphs[0].runs[0].color.as_deref(), Some("DC2626"));
    assert_eq!(fr.paragraphs[0].runs[1].italic, Some(true));
    assert_eq!(fr.paragraphs[1].level, 2);
    assert_eq!(fr.paragraphs[1].align, Some(SlideTextAlign::Right));

    let fwa = s0
        .ext
        .fx_of("t-wa")
        .and_then(|f| f.text_fx.as_ref())
        .expect("wordart");
    assert_eq!(
        fwa.fill,
        Some(SlideElementFill::Gradient {
            from: "F59E0B".into(),
            to: "EF4444".into(),
            angle_deg: 90,
        })
    );
    assert_eq!(fwa.extrusion_pt, Some(12.0));

    let fm = s0
        .ext
        .fx_of("m-clip")
        .and_then(|f| f.media_opts.as_ref())
        .expect("media opts");
    assert!(fm.auto_play && fm.loop_playback && fm.hide_during_show);
    assert_eq!(fm.volume_pct, 65);
    assert_eq!(fm.trim_start_ms, 500);
    assert_eq!(fm.trim_end_ms, Some(4500));

    assert_eq!(s0.ext.anims.len(), 2);
    assert_eq!(
        s0.ext.anims[0].sound.as_ref().map(|s| s.name.as_str()),
        Some("chime")
    );
    assert!(s0.ext.anims[0].sound.as_ref().unwrap().audio.is_none());
    assert_eq!(
        s0.ext.anims[1].sound.as_ref().map(|s| s.name.as_str()),
        Some("custom.wav")
    );
    assert!(s0.ext.anims[1].sound.as_ref().unwrap().audio.is_some());

    let pdf = encode_slide_pdf(&read, "완성 PDF").expect("pdf");
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn odp_roundtrip_loop_colors_fonts_guides_crop_and_gradient_fill() {
    let img = tiny_png();
    let mut fx_txt = ElementFx::new("t1");
    fx_txt.font = Some("Georgia".into());
    fx_txt.east_font = Some("바탕".into());
    fx_txt.fill_ext = Some(SlideElementFill::Gradient {
        from: "DBEAFE".into(),
        to: "93C5FD".into(),
        angle_deg: 90,
    });
    let mut fx_img = ElementFx::new("p1");
    fx_img.crop = Some(RichImageCrop {
        left: 10_000,
        top: 20_000,
        right: 10_000,
        bottom: 0,
    });
    let slide = RichSlide {
        title: "ODP 테스트".into(),
        elements: vec![
            SlideElement::TextBox {
                id: "t1".into(),
                rect: SlideBox {
                    x: 40.0,
                    y: 40.0,
                    w: 240.0,
                    h: 80.0,
                },
                text: "서체와 그라데이션".into(),
                font_size_pt: 20.0,
                bold: false,
                italic: false,
                underline: false,
                align: SlideTextAlign::Left,
                color: Some("111827".into()),
                fill: None,
                role: None,
            },
            SlideElement::Image {
                id: "p1".into(),
                rect: SlideBox {
                    x: 320.0,
                    y: 40.0,
                    w: 200.0,
                    h: 100.0,
                },
                image: img,
                alt: "자른 그림".into(),
            },
        ],
        ext: SlideExt {
            fx: vec![fx_txt, fx_img],
            ..SlideExt::default()
        },
        ..RichSlide::default()
    };
    let colors: Vec<String> = [
        "000000", "FFFFFF", "44546A", "E7E6E6", "4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5",
        "70AD47", "0563C1", "954F72",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    let deck = RichSlideDeck {
        title: "ODP 덱".into(),
        slides: vec![slide],
        settings: DeckSettings {
            show_loop: true,
            manual_advance: true,
            color_scheme: ColorScheme::checked("Office", &colors),
            font_scheme: ThemeFontScheme::checked(
                "ODP글꼴",
                "Arial",
                "나눔고딕",
                "Georgia",
                "바탕",
            ),
            guides: vec![
                SlideGuide {
                    vertical: true,
                    pos: 2880,
                },
                SlideGuide {
                    vertical: false,
                    pos: 2160,
                },
            ],
            show_guides: true,
            ..DeckSettings::default()
        },
        ..RichSlideDeck::default()
    };
    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
    let read = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
    assert!(read.settings.show_loop);
    assert!(read.settings.manual_advance);
    assert_eq!(read.settings.color_scheme, deck.settings.color_scheme);
    assert_eq!(read.settings.font_scheme, deck.settings.font_scheme);
    assert!(read.settings.show_guides);
    assert_eq!(read.settings.guides.len(), 2);
    let t1 = read.slides[0].ext.fx_of("t1").expect("t1 fx");
    assert_eq!(t1.font.as_deref(), Some("Georgia"));
    assert_eq!(t1.east_font.as_deref(), Some("바탕"));
    assert!(matches!(
        t1.fill_ext,
        Some(SlideElementFill::Gradient { .. })
    ));
    let p1 = read.slides[0].ext.fx_of("p1").expect("p1 fx");
    let crop = p1.crop.expect("odp crop");
    assert!((crop.left as i32 - 10_000).abs() <= 50);
    assert!((crop.top as i32 - 20_000).abs() <= 50);
}

#[test]
fn hostile_slide_parity_inputs_fail_closed() {
    // Master elements past limit.
    let mut deck = RichSlideDeck::default();
    deck.settings.master_elements = (0..=MAX_MASTER_ELEMENTS)
        .map(|i| SlideElement::TextBox {
            id: format!("m-{i}"),
            rect: SlideBox {
                x: 0.0,
                y: 0.0,
                w: 50.0,
                h: 20.0,
            },
            text: "x".into(),
            font_size_pt: 12.0,
            bold: false,
            italic: false,
            underline: false,
            align: SlideTextAlign::Left,
            color: None,
            fill: None,
            role: None,
        })
        .collect();
    assert!(deck.validate().is_err());

    // Invalid outline level > 4.
    let mut bad_lvl = RichSlideDeck::default();
    bad_lvl.slides.push(RichSlide {
        ext: SlideExt {
            bullet_levels: vec![5],
            ..SlideExt::default()
        },
        ..RichSlide::default()
    });
    assert!(bad_lvl.validate().is_err());

    // Invalid media trim end < start & volume > 100.
    let bad_media = MediaPlaybackOpts {
        trim_start_ms: 3000,
        trim_end_ms: Some(1000),
        ..MediaPlaybackOpts::default()
    };
    assert!(bad_media.validate().is_err());
    let bad_vol = MediaPlaybackOpts {
        volume_pct: 101,
        ..MediaPlaybackOpts::default()
    };
    assert!(bad_vol.validate().is_err());

    // Invalid sound name with markup.
    assert!(SlideAnimSound {
        name: "<script>".into(),
        audio: None,
    }
    .validate()
    .is_err());

    // Invalid WordArt extrusion > 144 pt.
    assert!(TextEffects {
        extrusion_pt: Some(200.0),
        ..TextEffects::default()
    }
    .validate()
    .is_err());

    // Hostile XXE DTD inside ODP settings.xml must fail closed rather than silently returning Ok.
    let clean_odp = OdfCodec::pack_odp_rich(&RichSlideDeck::default()).expect("pack odp");
    let mut entries =
        ZipArchiveCodec::unpack(&clean_odp, &ZipSecurityPolicy::default()).expect("unpack odp");
    entries.retain(|e| e.path != "settings.xml");
    entries.push(ZipArchiveEntry {
        path: "settings.xml".into(),
        data: br#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE settings [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><office:document-settings/>"#
            .to_vec(),
        crc32: 0,
    });
    let pairs: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    let hostile_odp = ZipArchiveCodec::pack(&pairs).expect("pack hostile odp");
    assert_eq!(
        OdfCodec::unpack_odp_rich(&hostile_odp),
        Err(EasyOfficeError::XxeOrExternalEntityDetected)
    );

    // Invalid UTF-8 in ODP settings.xml must also fail closed rather than silently skipping.
    let mut bad_utf8_pairs: Vec<(String, Vec<u8>)> = pairs
        .into_iter()
        .filter(|(p, _)| p != "settings.xml")
        .collect();
    bad_utf8_pairs.push(("settings.xml".into(), vec![0xFF, 0xFE, 0xFD]));
    let bad_utf8_odp = ZipArchiveCodec::pack(&bad_utf8_pairs).expect("pack bad utf8 odp");
    assert!(matches!(
        OdfCodec::unpack_odp_rich(&bad_utf8_odp),
        Err(EasyOfficeError::InvalidUtf8(_))
    ));
}
