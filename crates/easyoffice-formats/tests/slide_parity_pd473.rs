//! PD-473: ODP full parity (7 new animations + options, `presentation:event-listener` actions,
//! `office:annotation` comments, `style:writing-mode` / `draw:textarea-vertical-align` /
//! `style:columns`, per-run rich paragraphs, Fontwork text warp), PPTX modern comments
//! (`ppt/authors.xml`, `ppt/comments/modernComment*.xml`), and `p14:*` 3D/extended slide
//! transitions across PPTX, ODP, and hostile inputs.

use easyoffice_formats::{
    odp_unsaved_extras_warnings, AnimClass, AnimDir, AnimEffect, AnimStart, OdfCodec, OoxmlCodec,
    RichSlide, RichSlideDeck, SlideAction, SlideAnim, SlideBox, SlideBullet, SlideComment,
    SlideElement, SlideExt, SlideJump, SlideParaFmt, SlideRichParagraph, SlideShapeType,
    SlideTextAlign, SlideTextAnchor, SlideTextDir, SlideTextRun, SlideTransition, TextColumns,
    TextEffects, TextGlow, TextWarp, ZipArchiveCodec, ZipSecurityPolicy, MAX_COMMENT_TEXT_BYTES,
    MAX_SLIDE_COMMENTS, TEXT_WARP_PRESETS,
};

fn box_at(x: f64, y: f64) -> SlideBox {
    SlideBox {
        x,
        y,
        w: 320.0,
        h: 120.0,
    }
}

fn textbox(id: &str, text: &str) -> SlideElement {
    SlideElement::TextBox {
        id: id.into(),
        rect: box_at(40.0, 60.0),
        text: text.into(),
        font_size_pt: 20.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Left,
        color: Some("112233".into()),
        fill: None,
        role: None,
    }
}

fn shape(id: &str, shape_type: SlideShapeType, text: &str) -> SlideElement {
    SlideElement::Shape {
        id: id.into(),
        rect: box_at(400.0, 60.0),
        shape_type,
        text: text.into(),
        fill: Some("EEF2FF".into()),
        stroke: Some("2563EB".into()),
        stroke_width_pt: 1.5,
        color: Some("111111".into()),
        font_size_pt: 16.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Center,
    }
}

fn zip_part(bytes: &[u8], path: &str) -> Option<String> {
    ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
        .expect("unpack")
        .into_iter()
        .find(|e| e.path == path)
        .map(|e| String::from_utf8(e.data).expect("utf8"))
}

fn repack_mut(bytes: &[u8], path: &str, f: impl Fn(&str) -> String) -> Vec<u8> {
    let entries: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
            .expect("unpack")
            .into_iter()
            .map(|e| {
                if e.path == path {
                    let s = String::from_utf8(e.data).expect("utf8");
                    (e.path, f(&s).into_bytes())
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    ZipArchiveCodec::pack(&entries).expect("repack")
}

#[test]
fn odp_round_trips_all_seven_new_animations_and_options() {
    let cases = [
        (AnimClass::Entrance, AnimEffect::Shape, 0),
        (AnimClass::Entrance, AnimEffect::Shape, 1),
        (AnimClass::Entrance, AnimEffect::Shape, 2),
        (AnimClass::Entrance, AnimEffect::Shape, 3),
        (AnimClass::Exit, AnimEffect::Shape, 2),
        (AnimClass::Entrance, AnimEffect::Wheel, 1),
        (AnimClass::Entrance, AnimEffect::Wheel, 2),
        (AnimClass::Entrance, AnimEffect::Wheel, 3),
        (AnimClass::Entrance, AnimEffect::Wheel, 4),
        (AnimClass::Exit, AnimEffect::Wheel, 8),
        (AnimClass::Entrance, AnimEffect::Split, 0),
        (AnimClass::Entrance, AnimEffect::Split, 1),
        (AnimClass::Entrance, AnimEffect::Split, 2),
        (AnimClass::Exit, AnimEffect::Split, 3),
        (AnimClass::Entrance, AnimEffect::Float, 0),
        (AnimClass::Exit, AnimEffect::Float, 0),
        (AnimClass::Emphasis, AnimEffect::Pulse, 0),
        (AnimClass::Emphasis, AnimEffect::LineColor, 0),
        (AnimClass::Emphasis, AnimEffect::Teeter, 0),
    ];
    let anims: Vec<SlideAnim> = cases
        .iter()
        .map(|&(class, effect, option)| SlideAnim {
            target: "t1".into(),
            class,
            effect,
            start: AnimStart::OnClick,
            duration_ms: 750,
            delay_ms: 100,
            direction: AnimDir::Bottom,
            option,
            path: None,
            trigger: None,
            sound: None,
        })
        .collect();
    let deck = RichSlideDeck {
        title: "ODP 애니메이션".into(),
        slides: vec![RichSlide {
            title: "애니메이션".into(),
            elements: vec![textbox("t1", "효과")],
            ext: SlideExt {
                anims,
                ..SlideExt::default()
            },
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    };
    assert!(odp_unsaved_extras_warnings(&deck).is_empty());
    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
    let back = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
    let got: Vec<(AnimClass, AnimEffect, u8)> = back.slides[0]
        .ext
        .anims
        .iter()
        .map(|a| (a.class, a.effect, a.option))
        .collect();
    assert_eq!(got, cases);

    // Hostile wheel subtype falls back to valid default (4 spokes).
    let evil = repack_mut(&odp, "content.xml", |x| {
        x.replace(
            "presentation:preset-sub-type=\"8\"",
            "presentation:preset-sub-type=\"99\"",
        )
    });
    let safe = OdfCodec::unpack_odp_rich(&evil).expect("opens");
    assert_eq!(safe.slides[0].ext.anims[9].option, 4);
}

#[test]
fn odp_round_trips_actions_and_blocks_hostile_event_listeners() {
    let mut s0 = RichSlide {
        title: "공통".into(),
        elements: vec![
            textbox("t1", "다음/점프"),
            shape("s1", SlideShapeType::Rect, "이전/끝"),
        ],
        ..RichSlide::default()
    };
    s0.ext.fx_mut("t1").action = SlideAction {
        click: Some(SlideJump::Slide(2)),
        hover: Some(SlideJump::Next),
    };
    s0.ext.fx_mut("s1").action = SlideAction {
        click: Some(SlideJump::First),
        hover: Some(SlideJump::Last),
    };
    let s1 = RichSlide {
        title: "공통".into(),
        ..RichSlide::default()
    };
    let mut s2 = RichSlide {
        title: "공통".into(),
        elements: vec![textbox("t2", "뒤로")],
        ..RichSlide::default()
    };
    s2.ext.fx_mut("t2").action = SlideAction {
        click: Some(SlideJump::Previous),
        hover: Some(SlideJump::Slide(0)),
    };
    let deck = RichSlideDeck {
        title: "동작".into(),
        slides: vec![s0, s1, s2],
        ..RichSlideDeck::default()
    };
    assert!(odp_unsaved_extras_warnings(&deck).is_empty());
    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
    let xml = zip_part(&odp, "content.xml").expect("content.xml");
    assert!(xml.contains("presentation:event-listener"), "{xml}");
    let back = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
    assert_eq!(
        back.slides[0].ext.fx_of("t1").expect("t1").action,
        SlideAction {
            click: Some(SlideJump::Slide(2)),
            hover: Some(SlideJump::Next),
        }
    );
    assert_eq!(
        back.slides[0].ext.fx_of("s1").expect("s1").action,
        SlideAction {
            click: Some(SlideJump::First),
            hover: Some(SlideJump::Last),
        }
    );
    assert_eq!(
        back.slides[2].ext.fx_of("t2").expect("t2").action,
        SlideAction {
            click: Some(SlideJump::Previous),
            hover: Some(SlideJump::Slide(0)),
        }
    );

    // Hostile actions (`execute`, external URL, missing slide target) are dropped fail-closed.
    let evil = repack_mut(&odp, "content.xml", |x| {
        x.replace(
            "presentation:action=\"first-page\"",
            "presentation:action=\"execute\" xlink:href=\"file:///bin/sh\"",
        )
        .replace(
            "presentation:action=\"last-page\"",
            "presentation:action=\"show\" xlink:href=\"https://evil.example/x\"",
        )
        .replace(
            "presentation:action=\"previous-page\"",
            "presentation:action=\"show\" xlink:href=\"#no-such-page\"",
        )
    });
    let safe = OdfCodec::unpack_odp_rich(&evil).expect("opens");
    assert!(safe.slides[0]
        .ext
        .fx_of("s1")
        .is_none_or(|f| f.action.is_none()));
    assert_eq!(
        safe.slides[2].ext.fx_of("t2").expect("t2").action.click,
        None
    );
}

#[test]
fn odp_round_trips_comments_and_bounds_hostile_annotations() {
    let deck = RichSlideDeck {
        title: "메모".into(),
        slides: vec![RichSlide {
            title: "첫 장".into(),
            ext: SlideExt {
                comments: vec![
                    SlideComment {
                        author: "김하나".into(),
                        text: "첫 줄\n둘째 줄".into(),
                        date: "2026-12-07T10:30:00".into(),
                    },
                    SlideComment {
                        author: "이둘".into(),
                        text: "검토 완료".into(),
                        date: String::new(),
                    },
                ],
                ..SlideExt::default()
            },
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    };
    assert!(odp_unsaved_extras_warnings(&deck).is_empty());
    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
    let xml = zip_part(&odp, "content.xml").expect("content.xml");
    assert!(xml.contains("<office:annotation "), "{xml}");
    let back = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
    assert_eq!(back.slides[0].ext.comments, deck.slides[0].ext.comments);
    assert!(back.settings.comment_loss.warnings().is_empty());

    // Hostile flood + unreadable annotations are bounded fail-closed.
    let one =
        "<office:annotation><dc:creator>홍길동</dc:creator><text:p>x</text:p></office:annotation>";
    let bad = format!(
        "<office:annotation><dc:creator></dc:creator><text:p>무명</text:p></office:annotation>\
         <office:annotation><dc:creator>홍</dc:creator><text:p>{}</text:p></office:annotation>",
        "a".repeat(MAX_COMMENT_TEXT_BYTES + 10)
    );
    let evil = repack_mut(&odp, "content.xml", |x| {
        x.replace(
            "</draw:page>",
            &format!("{bad}{}</draw:page>", one.repeat(MAX_SLIDE_COMMENTS + 5)),
        )
    });
    let safe = OdfCodec::unpack_odp_rich(&evil).expect("opens");
    assert_eq!(safe.slides[0].ext.comments.len(), MAX_SLIDE_COMMENTS);
    assert_eq!(safe.settings.comment_loss.unreadable, 2);
    assert_eq!(safe.settings.comment_loss.over_limit, 7);
}

#[test]
fn odp_round_trips_text_dir_anchor_columns_and_rejects_hostile_values() {
    for dir in [
        SlideTextDir::Rotate90,
        SlideTextDir::Rotate270,
        SlideTextDir::Stacked,
    ] {
        for anchor in [
            SlideTextAnchor::Top,
            SlideTextAnchor::Middle,
            SlideTextAnchor::Bottom,
        ] {
            let mut s = RichSlide {
                title: "서식".into(),
                elements: vec![
                    textbox("t1", "글상자"),
                    shape("s1", SlideShapeType::RoundRect, "도형"),
                ],
                ..RichSlide::default()
            };
            for id in ["t1", "s1"] {
                let fx = s.ext.fx_mut(id);
                fx.text_dir = Some(dir);
                fx.text_anchor = Some(anchor);
                fx.text_cols = Some(TextColumns {
                    count: 3,
                    spacing_cpt: 1_800,
                });
            }
            let deck = RichSlideDeck {
                title: "텍스트 본문".into(),
                slides: vec![s],
                ..RichSlideDeck::default()
            };
            assert!(odp_unsaved_extras_warnings(&deck).is_empty());
            let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
            let back = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
            for id in ["t1", "s1"] {
                let fx = back.slides[0].ext.fx_of(id).expect(id);
                assert_eq!(fx.text_dir, Some(dir), "{id} {dir:?}");
                let expected_anchor = if id == "s1" && anchor == SlideTextAnchor::Middle {
                    None
                } else {
                    Some(anchor)
                };
                assert_eq!(fx.text_anchor, expected_anchor, "{id} {anchor:?}");
                assert_eq!(
                    fx.text_cols,
                    Some(TextColumns {
                        count: 3,
                        spacing_cpt: 1_800
                    }),
                    "{id}"
                );
            }
        }
    }

    // Hostile column count and gap fail closed.
    let mut s = RichSlide {
        title: "악의".into(),
        elements: vec![textbox("t1", "열")],
        ..RichSlide::default()
    };
    s.ext.fx_mut("t1").text_cols = Some(TextColumns {
        count: 2,
        spacing_cpt: 1_200,
    });
    let odp = OdfCodec::pack_odp_rich(&RichSlideDeck {
        title: "열".into(),
        slides: vec![s],
        ..RichSlideDeck::default()
    })
    .expect("pack");
    let bad_count = repack_mut(&odp, "content.xml", |x| {
        x.replace("fo:column-count=\"2\"", "fo:column-count=\"99\"")
    });
    assert_eq!(
        OdfCodec::unpack_odp_rich(&bad_count).expect("opens").slides[0]
            .ext
            .fx_of("t1")
            .and_then(|f| f.text_cols),
        None
    );
    let bad_gap = repack_mut(&odp, "content.xml", |x| {
        x.replace("fo:column-gap=\"12.00pt\"", "fo:column-gap=\"99999pt\"")
    });
    assert_eq!(
        OdfCodec::unpack_odp_rich(&bad_gap).expect("opens").slides[0]
            .ext
            .fx_of("t1")
            .and_then(|f| f.text_cols),
        Some(TextColumns {
            count: 2,
            spacing_cpt: 0
        })
    );
}

#[test]
fn odp_round_trips_per_run_rich_paragraphs_and_cross_format_with_pptx() {
    let mut s = RichSlide {
        title: "런 서식".into(),
        elements: vec![textbox("t1", "일반 굵은빨강 취소선\n둘째 문단")],
        ..RichSlide::default()
    };
    s.ext.fx_mut("t1").paragraphs = vec![
        SlideRichParagraph {
            level: 0,
            align: Some(SlideTextAlign::Left),
            para: None,
            runs: vec![
                SlideTextRun {
                    text: "일반 ".into(),
                    bold: Some(false),
                    italic: Some(false),
                    underline: Some(false),
                    color: Some("112233".into()),
                    font_size_pt: Some(20.0),
                    font: None,
                    east_font: None,
                    strike: Some(false),
                    spacing_cpt: Some(0),
                },
                SlideTextRun {
                    text: "굵은빨강 ".into(),
                    bold: Some(true),
                    italic: Some(true),
                    underline: Some(true),
                    color: Some("DC2626".into()),
                    font_size_pt: Some(28.0),
                    font: Some("Georgia".into()),
                    east_font: None,
                    strike: Some(false),
                    spacing_cpt: Some(300),
                },
                SlideTextRun {
                    text: "취소선".into(),
                    bold: Some(false),
                    italic: Some(false),
                    underline: Some(false),
                    color: Some("112233".into()),
                    font_size_pt: Some(20.0),
                    font: None,
                    east_font: None,
                    strike: Some(true),
                    spacing_cpt: Some(-150),
                },
            ],
        },
        SlideRichParagraph {
            level: 2,
            align: Some(SlideTextAlign::Right),
            para: Some(SlideParaFmt {
                bullet: SlideBullet::Char('•'),
                ..SlideParaFmt::default()
            }),
            runs: vec![SlideTextRun {
                text: "둘째 문단".into(),
                bold: Some(false),
                italic: Some(false),
                underline: Some(false),
                color: Some("2563EB".into()),
                font_size_pt: Some(16.0),
                font: None,
                east_font: None,
                strike: Some(false),
                spacing_cpt: Some(0),
            }],
        },
    ];
    let deck = RichSlideDeck {
        title: "런".into(),
        slides: vec![s],
        ..RichSlideDeck::default()
    };
    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
    let from_odp = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
    let paras = &from_odp.slides[0].ext.fx_of("t1").expect("t1").paragraphs;
    assert_eq!(paras.len(), 2);
    assert_eq!(paras[0].runs.len(), 3);
    assert_eq!(paras[0].runs[1].bold, Some(true));
    assert_eq!(paras[0].runs[1].italic, Some(true));
    assert_eq!(paras[0].runs[1].underline, Some(true));
    assert_eq!(paras[0].runs[1].color.as_deref(), Some("DC2626"));
    assert_eq!(paras[0].runs[1].font_size_pt, Some(28.0));
    assert_eq!(paras[0].runs[1].font.as_deref(), Some("Georgia"));
    assert_eq!(paras[0].runs[1].spacing_cpt, Some(300));
    assert_eq!(paras[0].runs[2].strike, Some(true));
    assert_eq!(paras[0].runs[2].spacing_cpt, Some(-150));
    assert_eq!(paras[1].level, 2);
    assert_eq!(paras[1].align, Some(SlideTextAlign::Right));
    assert_eq!(
        paras[1].para.map(|p| p.bullet),
        Some(SlideBullet::Char('•'))
    );

    // Cross-format ODP -> PPTX -> ODP preserves runs.
    let pptx = OoxmlCodec::pack_pptx_rich(&from_odp, false).expect("pack pptx");
    let from_pptx = OoxmlCodec::unpack_pptx_rich(&pptx).expect("unpack pptx");
    let p2 = &from_pptx.slides[0].ext.fx_of("t1").expect("t1").paragraphs;
    assert_eq!(p2[0].runs[1].color.as_deref(), Some("DC2626"));
    assert_eq!(p2[0].runs[2].strike, Some(true));
    assert_eq!(p2[1].level, 2);
}

#[test]
fn odp_round_trips_all_40_text_warp_presets_and_updates_warnings() {
    for &preset in &TEXT_WARP_PRESETS {
        let warp = TextWarp::checked(preset, &[("adj".into(), 25_000)]).expect(preset);
        let mut s = RichSlide {
            title: preset.into(),
            elements: vec![
                textbox("t1", "변형"),
                shape("s1", SlideShapeType::Ellipse, "타원 변형"),
            ],
            ..RichSlide::default()
        };
        for id in ["t1", "s1"] {
            s.ext.fx_mut(id).text_fx = Some(TextEffects {
                warp: Some(warp.clone()),
                ..TextEffects::default()
            });
        }
        let deck = RichSlideDeck {
            title: "변형".into(),
            slides: vec![s],
            ..RichSlideDeck::default()
        };
        assert!(
            odp_unsaved_extras_warnings(&deck).is_empty(),
            "pure warp {preset} should save to ODP without warning"
        );
        let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
        let back = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
        assert_eq!(
            back.slides[0]
                .ext
                .fx_of("t1")
                .and_then(|f| f.text_fx.as_ref())
                .and_then(|t| t.warp.as_ref()),
            Some(&warp),
            "textbox {preset}"
        );
        assert_eq!(
            back.slides[0]
                .ext
                .fx_of("s1")
                .and_then(|f| f.text_fx.as_ref())
                .and_then(|t| t.warp.as_ref()),
            Some(&warp),
            "shape {preset}"
        );
        // Shape type is preserved alongside warp.
        assert!(matches!(
            back.slides[0].elements[1],
            SlideElement::Shape {
                shape_type: SlideShapeType::Ellipse,
                ..
            }
        ));
    }

    // Non-warp WordArt effect (glow) still warns honestly on ODP save.
    let mut s = RichSlide {
        title: "네온".into(),
        elements: vec![textbox("t1", "빛")],
        ..RichSlide::default()
    };
    s.ext.fx_mut("t1").text_fx = Some(TextEffects {
        glow: Some(TextGlow {
            color: "FFC000".into(),
            radius_pt: 8.0,
            alpha_pct: 60,
        }),
        ..TextEffects::default()
    });
    let w = odp_unsaved_extras_warnings(&RichSlideDeck {
        title: "네온".into(),
        slides: vec![s],
        ..RichSlideDeck::default()
    });
    assert!(w.iter().any(|m| m.contains("워드아트")), "{w:?}");
}

#[test]
fn pptx_modern_comments_round_trip_without_loss_warnings_and_handle_replies_and_hostile_inputs() {
    let deck = RichSlideDeck {
        title: "현대식 메모".into(),
        slides: vec![
            RichSlide {
                title: "1".into(),
                ext: SlideExt {
                    comments: vec![
                        SlideComment {
                            author: "김하나".into(),
                            text: "첫 스레드\n줄바꿈".into(),
                            date: "2026-12-07T09:15:00.250".into(),
                        },
                        SlideComment {
                            author: "이둘".into(),
                            text: "답글 내용".into(),
                            date: "2026-12-07T09:20:00".into(),
                        },
                    ],
                    ..SlideExt::default()
                },
                ..RichSlide::default()
            },
            RichSlide {
                title: "2".into(),
                ..RichSlide::default()
            },
        ],
        ..RichSlideDeck::default()
    };
    let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack pptx");
    // Package writes both modern (`ppt/authors.xml`, `ppt/comments/modernComment1.xml`) and legacy parts.
    assert!(zip_part(&pptx, "ppt/authors.xml").is_some());
    assert!(zip_part(&pptx, "ppt/comments/modernComment1.xml").is_some());
    assert!(zip_part(&pptx, "ppt/comments/comment1.xml").is_some());

    // Strip legacy comments & legacy authors so ONLY modern comments remain (real modern PPTX shape).
    let modern_only_entries: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(&pptx, &ZipSecurityPolicy::default())
            .expect("unpack")
            .into_iter()
            .filter(|e| {
                e.path != "ppt/commentAuthors.xml" && e.path != "ppt/comments/comment1.xml"
            })
            .map(|e| {
                if e.path == "ppt/slides/_rels/slide1.xml.rels" {
                    let xml = String::from_utf8(e.data).expect("utf8");
                    let filtered = xml.replace(
                        "<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"../comments/comment1.xml\"/>",
                        "",
                    );
                    (e.path, filtered.into_bytes())
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    let modern_only = ZipArchiveCodec::pack(&modern_only_entries).expect("repack modern-only");
    let opened = OoxmlCodec::unpack_pptx_rich(&modern_only).expect("unpack modern-only");
    assert_eq!(opened.slides[0].ext.comments, deck.slides[0].ext.comments);
    assert_eq!(opened.settings.comment_loss.modern_slides, 0);
    assert!(
        opened.settings.comment_loss.warnings().is_empty(),
        "{:?}",
        opened.settings.comment_loss.warnings()
    );

    // Threaded `<p188:replyLst><p188:reply>` and Z-suffixed `created` timestamp are read cleanly.
    let with_reply = repack_mut(&modern_only, "ppt/comments/modernComment1.xml", |x| {
        x.replace(
            "created=\"2026-12-07T09:15:00.250\"",
            "created=\"2026-12-07T09:15:00.250Z\"",
        )
        .replacen(
            "</p188:txBody></p188:cm>",
            "</p188:txBody><p188:replyLst><p188:reply id=\"{00000000-0000-4000-9999-000000000001}\" authorId=\"{00000000-0000-4000-8000-000000000002}\" created=\"2026-12-07T10:00:00Z\"><p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>중첩 답글</a:t></a:r></a:p></p188:txBody></p188:reply></p188:replyLst></p188:cm>",
            1,
        )
    });
    let opened_reply = OoxmlCodec::unpack_pptx_rich(&with_reply).expect("unpack reply");
    assert_eq!(opened_reply.slides[0].ext.comments.len(), 3);
    assert_eq!(
        opened_reply.slides[0].ext.comments[0].date,
        "2026-12-07T09:15:00.250"
    );
    assert_eq!(opened_reply.slides[0].ext.comments[1].author, "이둘");
    assert_eq!(opened_reply.slides[0].ext.comments[1].text, "중첩 답글");
    assert_eq!(
        opened_reply.slides[0].ext.comments[1].date,
        "2026-12-07T10:00:00"
    );

    // Hostile modern comments: unknown author + over-limit flood.
    let flood_item = "<p188:cm id=\"{1}\" authorId=\"{00000000-0000-4000-8000-000000000001}\"><p188:txBody><a:p><a:r><a:t>f</a:t></a:r></a:p></p188:txBody></p188:cm>";
    let hostile = repack_mut(&modern_only, "ppt/comments/modernComment1.xml", |x| {
        x.replace(
            "authorId=\"{00000000-0000-4000-8000-000000000001}\"",
            "authorId=\"{unknown}\"",
        )
        .replace(
            "</p188:cmLst>",
            &format!(
                "{}</p188:cmLst>",
                flood_item.repeat(MAX_SLIDE_COMMENTS + 10)
            ),
        )
    });
    let opened_hostile = OoxmlCodec::unpack_pptx_rich(&hostile).expect("opens");
    assert_eq!(
        opened_hostile.slides[0].ext.comments.len(),
        MAX_SLIDE_COMMENTS
    );
    assert_eq!(opened_hostile.settings.comment_loss.unreadable, 1);
    assert_eq!(opened_hostile.settings.comment_loss.over_limit, 11);
    assert_eq!(opened_hostile.settings.comment_loss.modern_slides, 0);
}

#[test]
fn p14_extended_transitions_round_trip_across_pptx_and_odp() {
    let cases = [
        (SlideTransition::Cube, Some(AnimDir::Bottom), Some(1200)),
        (SlideTransition::Rotate, Some(AnimDir::Right), Some(900)),
        (SlideTransition::Flip, Some(AnimDir::Right), Some(750)),
        (SlideTransition::Gallery, Some(AnimDir::Left), None),
        (SlideTransition::Doors, Some(AnimDir::Top), Some(800)),
        (SlideTransition::Window, Some(AnimDir::Left), Some(600)),
        (SlideTransition::Vortex, Some(AnimDir::Top), Some(1500)),
        (SlideTransition::Ripple, None, Some(1000)),
        (SlideTransition::Honeycomb, None, Some(1100)),
        (SlideTransition::Flash, None, Some(500)),
    ];
    let slides: Vec<RichSlide> = cases
        .iter()
        .enumerate()
        .map(|(i, &(tr, dir, ms))| RichSlide {
            title: format!("전환 {i}"),
            transition: tr,
            ext: SlideExt {
                transition_dir: dir,
                transition_ms: ms,
                advance_after_ms: Some(3000),
                ..SlideExt::default()
            },
            ..RichSlide::default()
        })
        .collect();
    let deck = RichSlideDeck {
        title: "확장 전환".into(),
        slides,
        ..RichSlideDeck::default()
    };

    let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack pptx");
    let s1 = zip_part(&pptx, "ppt/slides/slide1.xml").expect("slide1");
    assert!(
        s1.contains("Requires=\"p14\"")
            && s1.contains("<p14:prism dir=\"d\" isContent=\"0\" isInverted=\"0\"/>")
            && s1.contains("<mc:Fallback><p:transition"),
        "{s1}"
    );
    let from_pptx = OoxmlCodec::unpack_pptx_rich(&pptx).expect("unpack pptx");
    for (i, &(tr, dir, ms)) in cases.iter().enumerate() {
        assert_eq!(from_pptx.slides[i].transition, tr, "pptx slide {i}");
        assert_eq!(from_pptx.slides[i].ext.transition_dir, dir, "pptx dir {i}");
        assert_eq!(from_pptx.slides[i].ext.transition_ms, ms, "pptx ms {i}");
    }

    let odp = OdfCodec::pack_odp_rich(&from_pptx).expect("pack odp");
    let from_odp = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
    for (i, &(tr, dir, ms)) in cases.iter().enumerate() {
        assert_eq!(from_odp.slides[i].transition, tr, "odp slide {i}");
        assert_eq!(from_odp.slides[i].ext.transition_dir, dir, "odp dir {i}");
        assert_eq!(from_odp.slides[i].ext.transition_ms, ms, "odp ms {i}");
    }
    assert!(odp_unsaved_extras_warnings(&deck).is_empty());

    // Hostile unknown p14 transition falls back gracefully without crashing.
    let hostile = repack_mut(&pptx, "ppt/slides/slide1.xml", |x| {
        x.replace(
            "<p14:prism dir=\"d\" isContent=\"0\" isInverted=\"0\"/>",
            "<p14:unknownAlien dir=\"z\"/>",
        )
    });
    let safe = OoxmlCodec::unpack_pptx_rich(&hostile).expect("opens");
    assert_eq!(safe.slides[0].transition, SlideTransition::Fade);
}

fn single_slide(elements: Vec<SlideElement>) -> RichSlideDeck {
    RichSlideDeck {
        title: "테스트".into(),
        slides: vec![RichSlide {
            title: "슬라이드 1".into(),
            elements,
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    }
}

#[test]
fn pptx_coexisting_legacy_and_modern_comments_preserve_unique_entries_without_duplicating_mirrors()
{
    let mut deck = single_slide(vec![]);
    deck.slides[0].ext.comments = vec![
        SlideComment {
            author: "김하나".into(),
            text: "공통 메모".into(),
            date: "2026-12-07T09:15:00.250".into(),
        },
        SlideComment {
            author: "이둘".into(),
            text: "둘째 메모".into(),
            date: String::new(),
        },
    ];
    let dual = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack dual");

    // EasyOffice dual-written PPTX deduplicates mirrored entries 1-for-1.
    let round = OoxmlCodec::unpack_pptx_rich(&dual).expect("unpack dual");
    assert_eq!(round.slides[0].ext.comments, deck.slides[0].ext.comments);
    assert_eq!(round.settings.comment_loss.kept, 2);
    assert_eq!(round.settings.comment_loss.modern_slides, 0);

    // Coexisting legacy + modern where an external presentation app added a modern reply (with 7-digit fractional Z date)
    // AND legacy also carries an older legacy-only comment: all unique entries survive.
    let with_modern_reply = repack_mut(&dual, "ppt/comments/modernComment1.xml", |x| {
        x.replacen(
            "</p188:txBody></p188:cm>",
            "</p188:txBody><p188:replyLst><p188:reply id=\"{00000000-0000-4000-9999-000000000009}\" authorId=\"{00000000-0000-4000-8000-000000000002}\" created=\"2026-12-07T10:20:30.1234567Z\"><p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>현대식 답글</a:t></a:r></a:p></p188:txBody></p188:reply></p188:replyLst></p188:cm>",
            1,
        )
    });
    let mixed = repack_mut(&with_modern_reply, "ppt/comments/comment1.xml", |x| {
        x.replace(
            "</p:cmLst>",
            "<p:cm authorId=\"0\" dt=\"2026-12-06T08:00:00\" idx=\"9\"><p:pos x=\"10\" y=\"10\"/><p:text>구형 전용 메모</p:text></p:cm></p:cmLst>",
        )
    });
    let opened = OoxmlCodec::unpack_pptx_rich(&mixed).expect("unpack mixed");
    let texts: Vec<&str> = opened.slides[0]
        .ext
        .comments
        .iter()
        .map(|c| c.text.as_str())
        .collect();
    assert_eq!(
        texts,
        vec!["공통 메모", "둘째 메모", "구형 전용 메모", "현대식 답글"]
    );
    assert_eq!(
        opened.slides[0].ext.comments[3].date,
        "2026-12-07T10:20:30.123"
    );
    assert_eq!(opened.settings.comment_loss.kept, 4);
    assert_eq!(opened.settings.comment_loss.modern_slides, 0);
}

#[test]
fn pptx_p14_transition_timing_is_not_wiped_by_minimal_mc_fallback() {
    let mut deck = single_slide(vec![]);
    deck.slides[0].transition = SlideTransition::Cube;
    deck.slides[0].ext.transition_dir = Some(AnimDir::Right);
    deck.slides[0].ext.transition_ms = Some(1500);
    deck.slides[0].ext.no_click_advance = true;
    deck.slides[0].ext.advance_after_ms = Some(4000);

    let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack");
    // Strip advClick/advTm from mc:Fallback only, mimicking real external presentation suites.
    let minimal_fallback = repack_mut(&pptx, "ppt/slides/slide1.xml", |x| {
        x.replace(
            "<mc:Fallback><p:transition spd=\"slow\" advClick=\"0\" advTm=\"4000\"><p:fade/></p:transition></mc:Fallback>",
            "<mc:Fallback><p:transition spd=\"slow\"><p:fade/></p:transition></mc:Fallback>",
        )
    });
    let opened = OoxmlCodec::unpack_pptx_rich(&minimal_fallback).expect("unpack");
    assert_eq!(opened.slides[0].transition, SlideTransition::Cube);
    assert_eq!(opened.slides[0].ext.transition_dir, Some(AnimDir::Right));
    assert_eq!(opened.slides[0].ext.transition_ms, Some(1500));
    assert!(opened.slides[0].ext.no_click_advance);
    assert_eq!(opened.slides[0].ext.advance_after_ms, Some(4000));
}

#[test]
fn odp_nested_spans_inherit_styles_expand_space_counts_and_skip_inline_annotations() {
    let deck = single_slide(vec![textbox("t1", "자리표시자")]);
    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");

    let nested = repack_mut(&odp, "content.xml", |x| {
        let with_styles = x.replace(
            "</office:automatic-styles>",
            "<style:style style:name=\"TOuter\" style:family=\"text\"><style:text-properties fo:font-weight=\"bold\" fo:color=\"#FF0000\"/></style:style><style:style style:name=\"TInner\" style:family=\"text\"><style:text-properties fo:font-style=\"italic\"/></style:style></office:automatic-styles>",
        );
        with_styles.replace(
            "자리표시자",
            "</text:span><text:span text:style-name=\"TOuter\">앞<text:s text:c=\"3\"/><text:span text:style-name=\"TInner\">중간</text:span>뒤<office:annotation><dc:creator>숨김</dc:creator><text:p>주석본문</text:p></office:annotation></text:span><text:span>",
        )
    });
    let opened = OdfCodec::unpack_odp_rich(&nested).expect("unpack nested odp");
    let text = match &opened.slides[0].elements[0] {
        SlideElement::TextBox { text, .. } => text.as_str(),
        other => panic!("expected textbox, got {other:?}"),
    };
    assert!(
        !text.contains("주석본문"),
        "inline annotation leaked: {text}"
    );
    assert_eq!(text, "앞   중간뒤");

    let fx = opened.slides[0].ext.fx_of("t1").expect("fx");
    assert_eq!(fx.paragraphs.len(), 1);
    let runs = &fx.paragraphs[0].runs;
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert_eq!(runs[0].text, "앞   ");
    assert_eq!(runs[0].bold, Some(true));
    assert_eq!(runs[0].color.as_deref(), Some("FF0000"));
    assert_eq!(runs[1].text, "중간");
    assert_eq!(runs[1].bold, Some(true));
    assert_eq!(runs[1].italic, Some(true));
    assert_eq!(runs[1].color.as_deref(), Some("FF0000"));
    assert_eq!(runs[2].text, "뒤");
    assert_eq!(runs[2].bold, Some(true));
    assert_eq!(runs[2].italic, None);
    assert_eq!(runs[2].color.as_deref(), Some("FF0000"));
}

#[test]
fn pptx_modern_comments_preserve_parent_body_when_reply_lst_precedes_tx_body() {
    // `[MS-PPTX]` §2.16.3.3 CT_Comment sequence: pos -> replyLst -> txBody.
    let mut deck = single_slide(vec![]);
    deck.slides[0].ext.comments = vec![
        SlideComment {
            author: "김하나".into(),
            text: "부모 본문".into(),
            date: "2026-12-07T09:15:00.250".into(),
        },
        SlideComment {
            author: "이둘".into(),
            text: "보조 작성자 등록".into(),
            date: String::new(),
        },
    ];
    let packed = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack");
    // Strip legacy comment relationship so the reader consumes modernComment1.xml directly.
    let modern_only_entries: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(&packed, &ZipSecurityPolicy::default())
            .expect("unpack zip")
            .into_iter()
            .filter(|e| e.path != "ppt/comments/comment1.xml")
            .map(|e| {
                if e.path == "ppt/slides/_rels/slide1.xml.rels" {
                    let xml = String::from_utf8(e.data).expect("utf8");
                    let filtered = xml.replace(
                        "<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"../comments/comment1.xml\"/>",
                        "",
                    );
                    (e.path, filtered.into_bytes())
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    let modern_only = ZipArchiveCodec::pack(&modern_only_entries).expect("repack modern-only");

    let standard_order_xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
        "<p188:cmLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
        "xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\">",
        "<p188:cm id=\"{00000000-0000-4000-9000-000000000001}\" ",
        "authorId=\"{00000000-0000-4000-8000-000000000001}\" created=\"2026-12-07T09:15:00.250Z\">",
        "<p188:pos x=\"10\" y=\"10\"/>",
        "<p188:replyLst>",
        "<p188:reply id=\"{00000000-0000-4000-9999-000000000001}\" ",
        "authorId=\"{00000000-0000-4000-8000-000000000002}\" created=\"2026-12-07T10:00:00Z\">",
        "<p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>답글 1</a:t></a:r></a:p></p188:txBody>",
        "</p188:reply>",
        "<p188:reply id=\"{00000000-0000-4000-9999-000000000002}\" ",
        "authorId=\"{00000000-0000-4000-8000-000000000001}\" created=\"2026-12-07T10:05:00Z\">",
        "<p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>답글 2</a:t></a:r></a:p></p188:txBody>",
        "</p188:reply>",
        "</p188:replyLst>",
        "<p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>부모 본문</a:t></a:r></a:p></p188:txBody>",
        "</p188:cm></p188:cmLst>"
    );
    let standard = repack_mut(&modern_only, "ppt/comments/modernComment1.xml", |_| {
        standard_order_xml.to_string()
    });
    let opened = OoxmlCodec::unpack_pptx_rich(&standard).expect("unpack standard order");
    assert_eq!(opened.slides[0].ext.comments.len(), 3);
    assert_eq!(opened.slides[0].ext.comments[0].author, "김하나");
    assert_eq!(opened.slides[0].ext.comments[0].text, "부모 본문");
    assert_eq!(
        opened.slides[0].ext.comments[0].date,
        "2026-12-07T09:15:00.250"
    );
    assert_eq!(opened.slides[0].ext.comments[1].author, "이둘");
    assert_eq!(opened.slides[0].ext.comments[1].text, "답글 1");
    assert_eq!(opened.slides[0].ext.comments[2].author, "김하나");
    assert_eq!(opened.slides[0].ext.comments[2].text, "답글 2");
    assert_eq!(opened.settings.comment_loss.kept, 3);
    assert_eq!(opened.settings.comment_loss.unreadable, 0);
    assert_eq!(opened.settings.comment_loss.over_limit, 0);

    // Reply flood inside a single cm with replyLst preceding txBody stays bounded and preserves parent first.
    let one_reply = "<p188:reply id=\"{r}\" authorId=\"{00000000-0000-4000-8000-000000000002}\" created=\"2026-12-07T10:00:00Z\"><p188:txBody><a:p><a:r><a:t>폭주 답글</a:t></a:r></a:p></p188:txBody></p188:reply>";
    let flood_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p188:cmLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\"><p188:cm id=\"{{c}}\" authorId=\"{{00000000-0000-4000-8000-000000000001}}\"><p188:pos x=\"10\" y=\"10\"/><p188:replyLst>{}</p188:replyLst><p188:txBody><a:p><a:r><a:t>부모 본문</a:t></a:r></a:p></p188:txBody></p188:cm></p188:cmLst>",
        one_reply.repeat(MAX_SLIDE_COMMENTS + 5)
    );
    let flooded = repack_mut(&modern_only, "ppt/comments/modernComment1.xml", |_| {
        flood_xml.clone()
    });
    let opened_flood = OoxmlCodec::unpack_pptx_rich(&flooded).expect("unpack reply flood");
    assert_eq!(
        opened_flood.slides[0].ext.comments.len(),
        MAX_SLIDE_COMMENTS
    );
    assert_eq!(opened_flood.slides[0].ext.comments[0].text, "부모 본문");
    assert_eq!(
        opened_flood.settings.comment_loss.kept as usize,
        MAX_SLIDE_COMMENTS
    );
    assert_eq!(opened_flood.settings.comment_loss.unreadable, 0);
    assert_eq!(opened_flood.settings.comment_loss.over_limit, 6);
}

#[test]
fn pptx_basic_transition_with_p14_dur_keeps_timing_and_effect_across_minimal_mc_fallback() {
    let mut deck = RichSlideDeck {
        title: "기본 전환 폴백".into(),
        slides: vec![
            RichSlide {
                title: "Fade".into(),
                transition: SlideTransition::Fade,
                ext: SlideExt {
                    transition_ms: Some(1500),
                    no_click_advance: true,
                    advance_after_ms: Some(4000),
                    ..SlideExt::default()
                },
                ..RichSlide::default()
            },
            RichSlide {
                title: "Wipe".into(),
                transition: SlideTransition::Wipe,
                ext: SlideExt {
                    transition_dir: Some(AnimDir::Bottom),
                    transition_ms: Some(2000),
                    no_click_advance: true,
                    advance_after_ms: Some(5000),
                    ..SlideExt::default()
                },
                ..RichSlide::default()
            },
        ],
        ..RichSlideDeck::default()
    };
    let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack");
    let stripped1 = repack_mut(&pptx, "ppt/slides/slide1.xml", |x| {
        x.replace(
            "<mc:Fallback><p:transition spd=\"slow\" advClick=\"0\" advTm=\"4000\"><p:fade/></p:transition></mc:Fallback>",
            "<mc:Fallback><p:transition spd=\"slow\"><p:fade/></p:transition></mc:Fallback>",
        )
    });
    let stripped = repack_mut(&stripped1, "ppt/slides/slide2.xml", |x| {
        x.replace(
            "<mc:Fallback><p:transition spd=\"slow\" advClick=\"0\" advTm=\"5000\"><p:wipe dir=\"d\"/></p:transition></mc:Fallback>",
            "<mc:Fallback><p:transition spd=\"slow\"><p:fade/></p:transition></mc:Fallback>",
        )
    });
    let opened = OoxmlCodec::unpack_pptx_rich(&stripped).expect("unpack");
    assert_eq!(opened.slides[0].transition, SlideTransition::Fade);
    assert_eq!(opened.slides[0].ext.transition_ms, Some(1500));
    assert!(opened.slides[0].ext.no_click_advance);
    assert_eq!(opened.slides[0].ext.advance_after_ms, Some(4000));

    assert_eq!(opened.slides[1].transition, SlideTransition::Wipe);
    assert_eq!(opened.slides[1].ext.transition_dir, Some(AnimDir::Bottom));
    assert_eq!(opened.slides[1].ext.transition_ms, Some(2000));
    assert!(opened.slides[1].ext.no_click_advance);
    assert_eq!(opened.slides[1].ext.advance_after_ms, Some(5000));

    // Timing-only transition with p14:dur also preserves advClick/advTm across minimal fallback.
    deck.slides.truncate(1);
    deck.slides[0].transition = SlideTransition::None;
    let timing_pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack timing");
    let timing_minimal = repack_mut(&timing_pptx, "ppt/slides/slide1.xml", |x| {
        x.replace(
            "<mc:Fallback><p:transition spd=\"slow\" advClick=\"0\" advTm=\"4000\"></p:transition></mc:Fallback>",
            "<mc:Fallback><p:transition spd=\"slow\"></p:transition></mc:Fallback>",
        )
    });
    let opened_timing = OoxmlCodec::unpack_pptx_rich(&timing_minimal).expect("unpack timing");
    assert_eq!(opened_timing.slides[0].transition, SlideTransition::None);
    assert_eq!(opened_timing.slides[0].ext.transition_ms, Some(1500));
    assert!(opened_timing.slides[0].ext.no_click_advance);
    assert_eq!(opened_timing.slides[0].ext.advance_after_ms, Some(4000));
}

#[test]
fn odp_single_oversized_utf8_text_node_is_bounded_on_char_boundary() {
    let deck = single_slide(vec![textbox("t1", "자리표시자")]);
    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
    // 12,000 Korean chars = 36,000 UTF-8 bytes (> MAX_SLIDE_TEXT_BYTES = 32,768).
    let huge_utf8 = "한".repeat(12_000);
    let huge_odp = repack_mut(&odp, "content.xml", |x| x.replace("자리표시자", &huge_utf8));
    let opened = OdfCodec::unpack_odp_rich(&huge_odp).expect("bounded utf8 text unpacks cleanly");
    let text = match &opened.slides[0].elements[0] {
        SlideElement::TextBox { text, .. } => text.as_str(),
        other => panic!("expected textbox, got {other:?}"),
    };
    // 32,768 / 3 = 10,922 chars = 32,766 bytes.
    assert_eq!(text.len(), 32_766);
    assert!(text.chars().all(|c| c == '한'));
    if let Some(fx) = opened.slides[0].ext.fx_of("t1") {
        let run_bytes: usize = fx
            .paragraphs
            .iter()
            .flat_map(|p| p.runs.iter())
            .map(|r| r.text.len())
            .sum();
        assert_eq!(run_bytes, 32_766);
    }
}

#[test]
fn pptx_modern_comments_unreadable_replies_do_not_starve_valid_replies_and_merge_with_legacy() {
    let mut deck = single_slide(vec![]);
    deck.slides[0].ext.comments = vec![
        SlideComment {
            author: "김하나".into(),
            text: "부모 본문".into(),
            date: "2026-12-07T09:15:00.250".into(),
        },
        SlideComment {
            author: "이둘".into(),
            text: "보조 작성자".into(),
            date: String::new(),
        },
    ];
    let dual = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack dual");

    // 1) Coexisting legacy + modern where replyLst precedes txBody deduplicates parent 1-for-1 and appends replies.
    let standard_coexist_xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
        "<p188:cmLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
        "xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\">",
        "<p188:cm id=\"{c1}\" authorId=\"{00000000-0000-4000-8000-000000000001}\" created=\"2026-12-07T09:15:00.250Z\">",
        "<p188:pos x=\"10\" y=\"10\"/>",
        "<p188:replyLst>",
        "<p188:reply id=\"{r1}\" authorId=\"{00000000-0000-4000-8000-000000000002}\" created=\"2026-12-07T10:00:00Z\">",
        "<p188:txBody><a:p><a:r><a:t>선행 답글</a:t></a:r></a:p></p188:txBody>",
        "</p188:reply>",
        "</p188:replyLst>",
        "<p188:txBody><a:p><a:r><a:t>부모 본문</a:t></a:r></a:p></p188:txBody>",
        "</p188:cm></p188:cmLst>"
    );
    let dual_standard = repack_mut(&dual, "ppt/comments/modernComment1.xml", |_| {
        standard_coexist_xml.to_string()
    });
    let opened_dual = OoxmlCodec::unpack_pptx_rich(&dual_standard).expect("unpack dual standard");
    let texts: Vec<&str> = opened_dual.slides[0]
        .ext
        .comments
        .iter()
        .map(|c| c.text.as_str())
        .collect();
    assert_eq!(texts, vec!["부모 본문", "보조 작성자", "선행 답글"]);
    assert_eq!(opened_dual.settings.comment_loss.kept, 3);
    assert_eq!(opened_dual.settings.comment_loss.unreadable, 0);
    assert_eq!(opened_dual.settings.comment_loss.over_limit, 0);

    // Strip legacy comments to test modern-only reader directly.
    let modern_only_entries: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(&dual, &ZipSecurityPolicy::default())
            .expect("unpack zip")
            .into_iter()
            .filter(|e| e.path != "ppt/comments/comment1.xml")
            .map(|e| {
                if e.path == "ppt/slides/_rels/slide1.xml.rels" {
                    let xml = String::from_utf8(e.data).expect("utf8");
                    let filtered = xml.replace(
                        "<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"../comments/comment1.xml\"/>",
                        "",
                    );
                    (e.path, filtered.into_bytes())
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    let modern_only = ZipArchiveCodec::pack(&modern_only_entries).expect("repack modern-only");

    // 2) 10 unreadable replies before (MAX_SLIDE_COMMENTS - 1) valid replies must NOT starve valid replies.
    let bad_reply = "<p188:reply id=\"{bad}\" authorId=\"{unknown}\"><p188:txBody><a:p><a:r><a:t>무효</a:t></a:r></a:p></p188:txBody></p188:reply>";
    let good_reply = "<p188:reply id=\"{ok}\" authorId=\"{00000000-0000-4000-8000-000000000002}\"><p188:txBody><a:p><a:r><a:t>유효 답글</a:t></a:r></a:p></p188:txBody></p188:reply>";
    let mixed_replies_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p188:cmLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\"><p188:cm id=\"{{c}}\" authorId=\"{{00000000-0000-4000-8000-000000000001}}\"><p188:pos x=\"10\" y=\"10\"/><p188:replyLst>{}{}</p188:replyLst><p188:txBody><a:p><a:r><a:t>부모 본문</a:t></a:r></a:p></p188:txBody></p188:cm></p188:cmLst>",
        bad_reply.repeat(10),
        good_reply.repeat(MAX_SLIDE_COMMENTS - 1),
    );
    let starved = repack_mut(&modern_only, "ppt/comments/modernComment1.xml", |_| {
        mixed_replies_xml.clone()
    });
    let opened_starved = OoxmlCodec::unpack_pptx_rich(&starved).expect("unpack starved");
    assert_eq!(
        opened_starved.slides[0].ext.comments.len(),
        MAX_SLIDE_COMMENTS
    );
    assert_eq!(opened_starved.slides[0].ext.comments[0].text, "부모 본문");
    assert_eq!(opened_starved.settings.comment_loss.unreadable, 10);
    assert_eq!(opened_starved.settings.comment_loss.over_limit, 0);

    // 3) Malformed nested empty <p188:cm/> inside outer <p188:cm> does not prematurely close outer comment.
    let nested_cm_xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
        "<p188:cmLst xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
        "xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\">",
        "<p188:cm id=\"{outer}\" authorId=\"{00000000-0000-4000-8000-000000000001}\">",
        "<p188:cm id=\"{inner}\"/>",
        "<p188:txBody><a:p><a:r><a:t>바깥 본문</a:t></a:r></a:p></p188:txBody>",
        "</p188:cm></p188:cmLst>"
    );
    let nested = repack_mut(&modern_only, "ppt/comments/modernComment1.xml", |_| {
        nested_cm_xml.to_string()
    });
    let opened_nested = OoxmlCodec::unpack_pptx_rich(&nested).expect("unpack nested");
    assert_eq!(opened_nested.slides[0].ext.comments.len(), 1);
    assert_eq!(opened_nested.slides[0].ext.comments[0].text, "바깥 본문");
}

#[test]
fn pptx_mc_transition_timing_only_choice_and_multi_choice_fallback() {
    let mut deck = single_slide(vec![]);
    deck.slides[0].transition = SlideTransition::Fade;
    deck.slides[0].ext.transition_ms = Some(1500);
    deck.slides[0].ext.no_click_advance = true;
    deck.slides[0].ext.advance_after_ms = Some(4000);
    let base_pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack");

    // 1) Timing-only Choice (None) with p14:dur must NOT be overwritten by Fallback's <p:fade/>.
    let timing_only = repack_mut(&base_pptx, "ppt/slides/slide1.xml", |x| {
        x.replace(
            "<p:transition spd=\"slow\" p14:dur=\"1500\" advClick=\"0\" advTm=\"4000\"><p:fade/></p:transition>",
            "<p:transition spd=\"slow\" p14:dur=\"1500\" advClick=\"0\" advTm=\"4000\"/>",
        )
    });
    let opened_none = OoxmlCodec::unpack_pptx_rich(&timing_only).expect("unpack timing-only");
    assert_eq!(opened_none.slides[0].transition, SlideTransition::None);
    assert_eq!(opened_none.slides[0].ext.transition_ms, Some(1500));
    assert!(opened_none.slides[0].ext.no_click_advance);
    assert_eq!(opened_none.slides[0].ext.advance_after_ms, Some(4000));

    // 2) 3-branch MC (unsupported p159 Choice -> supported p14 Choice with timing -> Fallback):
    //    winning second Choice's effect, dir, p14:dur, advClick, advTm survive and Fallback is ignored.
    let multi_choice_xml = concat!(
        "<mc:Choice xmlns:p159=\"urn:example:p159\" Requires=\"p159\">",
        "<p:transition spd=\"slow\"><p159:morph option=\"byObject\"/></p:transition></mc:Choice>",
        "<mc:Choice xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\" Requires=\"p14\">",
        "<p:transition spd=\"slow\" p14:dur=\"1500\" advClick=\"0\" advTm=\"4000\"><p14:vortex dir=\"l\"/></p:transition></mc:Choice>",
        "<mc:Fallback><p:transition spd=\"slow\" advTm=\"9999\"><p:fade/></p:transition></mc:Fallback>"
    );
    let multi_choice = repack_mut(&base_pptx, "ppt/slides/slide1.xml", |x| {
        let start = x.find("<mc:Choice").expect("choice start");
        let end = x.find("</mc:AlternateContent>").expect("ac end");
        format!("{}{multi_choice_xml}{}", &x[..start], &x[end..])
    });
    let opened_multi = OoxmlCodec::unpack_pptx_rich(&multi_choice).expect("unpack multi-choice");
    assert_eq!(opened_multi.slides[0].transition, SlideTransition::Vortex);
    assert_eq!(
        opened_multi.slides[0].ext.transition_dir,
        Some(AnimDir::Left)
    );
    assert_eq!(opened_multi.slides[0].ext.transition_ms, Some(1500));
    assert!(opened_multi.slides[0].ext.no_click_advance);
    assert_eq!(opened_multi.slides[0].ext.advance_after_ms, Some(4000));

    // 3) Supported Choice with trailing <p:extLst> must still ignore conflicting Fallback.
    let with_ext_lst = repack_mut(&base_pptx, "ppt/slides/slide1.xml", |x| {
        x.replace(
            "<p:fade/></p:transition></mc:Choice><mc:Fallback><p:transition spd=\"slow\" advClick=\"0\" advTm=\"4000\"><p:fade/></p:transition></mc:Fallback>",
            "<p:fade/><p:extLst><p:ext uri=\"{0000}\"><p15:custom/></p:ext></p:extLst></p:transition></mc:Choice><mc:Fallback><p:transition spd=\"slow\"><p:push dir=\"r\"/></p:transition></mc:Fallback>",
        )
    });
    let opened_ext = OoxmlCodec::unpack_pptx_rich(&with_ext_lst).expect("unpack extLst");
    assert_eq!(opened_ext.slides[0].transition, SlideTransition::Fade);
    assert_eq!(opened_ext.slides[0].ext.transition_dir, None);
    assert_eq!(opened_ext.slides[0].ext.transition_ms, Some(1500));
    assert!(opened_ext.slides[0].ext.no_click_advance);
    assert_eq!(opened_ext.slides[0].ext.advance_after_ms, Some(4000));
}
