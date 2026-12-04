//! PD-449: the 메모 of a slide are saved to PPTX (`ppt/comments/comment<N>.xml`, `ppt/commentAuthors.xml`) and read back with
//! their authors, texts and dates. Hostile lists, texts, names and dates are refused or left out instead of being kept.

use easyoffice_formats::{
    EasyOfficeError, OoxmlCodec, RichSlide, RichSlideDeck, SlideComment, SlideExt, ZipArchiveCodec,
    ZipSecurityPolicy, MAX_COMMENT_TEXT_BYTES, MAX_DECK_COMMENTS, MAX_SLIDE_COMMENTS,
};

fn comment(author: &str, text: &str, date: &str) -> SlideComment {
    SlideComment {
        author: author.into(),
        text: text.into(),
        date: date.into(),
    }
}

fn slide(title: &str, notes: &str, comments: Vec<SlideComment>) -> RichSlide {
    RichSlide {
        title: title.into(),
        notes: notes.into(),
        ext: SlideExt {
            comments,
            ..SlideExt::default()
        },
        ..RichSlide::default()
    }
}

fn deck(slides: Vec<RichSlide>) -> RichSlideDeck {
    RichSlideDeck {
        title: "메모".into(),
        slides,
        ..RichSlideDeck::default()
    }
}

fn part(bytes: &[u8], path: &str) -> Option<String> {
    ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
        .expect("unpack")
        .into_iter()
        .find(|e| e.path == path)
        .map(|e| String::from_utf8(e.data).expect("utf8"))
}

fn repacked(bytes: &[u8], path: &str, edit: impl Fn(&str) -> String) -> Vec<u8> {
    let pairs: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
            .expect("unpack")
            .into_iter()
            .map(|e| {
                if e.path == path {
                    (
                        e.path,
                        edit(&String::from_utf8(e.data).expect("utf8")).into_bytes(),
                    )
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    ZipArchiveCodec::pack(&pairs).expect("repack")
}

fn sample() -> RichSlideDeck {
    deck(vec![
        slide(
            "첫째",
            "발표자 노트",
            vec![
                comment("김하나", "첫 메모\n두 번째 줄", "2026-12-04T10:30:00"),
                comment("이둘", "다른 사람 메모", "2026-12-04T11:00:00.123"),
                comment("김하나", "또 한 장", ""),
            ],
        ),
        slide("둘째", "", vec![]),
        slide(
            "셋째",
            "",
            vec![comment("이둘", "셋째 장 메모", "2026-12-05T09:00:00")],
        ),
    ])
}

#[test]
fn comments_survive_a_pptx_round_trip_with_notes_beside_them() {
    let d = sample();
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let back = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    for (i, s) in d.slides.iter().enumerate() {
        assert_eq!(back.slides[i].ext.comments, s.ext.comments, "slide {i}");
    }
    assert_eq!(back.slides[0].notes, "발표자 노트");
    let rels = part(&bytes, "ppt/slides/_rels/slide1.xml.rels").expect("rels");
    let ids: Vec<&str> = rels
        .split("Id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect();
    assert_eq!(
        ids.len(),
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        "{rels}"
    );
}

#[test]
fn the_package_carries_the_standard_parts_and_numbers_each_authors_comments() {
    let bytes = OoxmlCodec::pack_pptx_rich(&sample(), false).expect("pack");
    let authors = part(&bytes, "ppt/commentAuthors.xml").expect("authors");
    assert!(
        authors.contains("name=\"김하나\"") && authors.contains("lastIdx=\"2\""),
        "{authors}"
    );
    assert!(
        authors.contains("name=\"이둘\"") && authors.contains("lastIdx=\"2\""),
        "{authors}"
    );
    let first = part(&bytes, "ppt/comments/comment1.xml").expect("comment1");
    assert!(
        first.contains("authorId=\"0\"")
            && first.contains("idx=\"1\"")
            && first.contains("idx=\"2\""),
        "{first}"
    );
    assert!(part(&bytes, "ppt/comments/comment2.xml").is_none());
    let third = part(&bytes, "ppt/comments/comment3.xml").expect("comment3");
    assert!(
        third.contains("authorId=\"1\"") && third.contains("idx=\"2\""),
        "{third}"
    );
    let types = part(&bytes, "[Content_Types].xml").expect("types");
    assert!(
        types.contains("/ppt/commentAuthors.xml") && types.contains("/ppt/comments/comment3.xml"),
        "{types}"
    );
    let pres_rels = part(&bytes, "ppt/_rels/presentation.xml.rels").expect("pres rels");
    assert!(pres_rels.contains("commentAuthors.xml"), "{pres_rels}");
    let none =
        OoxmlCodec::pack_pptx_rich(&deck(vec![slide("a", "", vec![])]), false).expect("pack");
    assert!(part(&none, "ppt/commentAuthors.xml").is_none());
}

#[test]
fn markup_in_names_and_texts_is_kept_as_text() {
    let d = deck(vec![slide(
        "a",
        "",
        vec![comment("<b>&\"x\"", "</p:text><p:cm>&amp; <script>", "")],
    )]);
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let back = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    assert_eq!(back.slides[0].ext.comments, d.slides[0].ext.comments);
}

#[test]
fn the_validator_refuses_hostile_comments() {
    let long_text = "가".repeat(MAX_COMMENT_TEXT_BYTES / 3 + 1);
    let bad = [
        comment("", "x", ""),
        comment("김", "", ""),
        comment("김", "   ", ""),
        comment("김", &long_text, ""),
        comment("김", "a\u{0}b", ""),
        comment("김\n하나", "x", ""),
        comment(&"김".repeat(65), "x", ""),
        comment("김", "x", "2026-12-04"),
        comment("김", "x", "2026-12-04T10:30:00.1234"),
        comment("김", "x", "2026-12-04T10:30:00Z"),
        comment("김", "x", "가나다라마바사아자차카타파하가나다라마바사"),
    ];
    for c in bad {
        let err = OoxmlCodec::pack_pptx_rich(&deck(vec![slide("a", "", vec![c.clone()])]), false)
            .expect_err(&format!("{c:?}"));
        assert!(
            matches!(err, EasyOfficeError::InvalidArgument(_)),
            "{c:?} {err:?}"
        );
    }
    let many: Vec<SlideComment> = (0..=MAX_SLIDE_COMMENTS)
        .map(|i| comment("김", &format!("{i}"), ""))
        .collect();
    assert!(matches!(
        OoxmlCodec::pack_pptx_rich(&deck(vec![slide("a", "", many)]), false),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    let per_slide = MAX_SLIDE_COMMENTS;
    let slides = (0..=MAX_DECK_COMMENTS / per_slide)
        .map(|_| {
            slide(
                "a",
                "",
                (0..per_slide)
                    .map(|i| comment("김", &format!("{i}"), ""))
                    .collect(),
            )
        })
        .collect();
    assert!(matches!(
        OoxmlCodec::pack_pptx_rich(&deck(slides), false),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}

#[test]
fn the_reader_leaves_out_what_it_cannot_hold_and_refuses_oversized_lists() {
    let bytes = OoxmlCodec::pack_pptx_rich(&sample(), false).expect("pack");
    // An unknown author, an empty text, a text over the limit and a date of no shape: the first three are left out, the last
    // comment keeps its text without the date.
    let evil = repacked(&bytes, "ppt/comments/comment1.xml", |x| {
        let long = "x".repeat(MAX_COMMENT_TEXT_BYTES + 1);
        x.replace(
            "authorId=\"0\" dt=\"2026-12-04T10:30:00\"",
            "authorId=\"9\" dt=\"2026-12-04T10:30:00\"",
        )
        .replace("다른 사람 메모", "   ")
        .replace("또 한 장", &long)
        .replace("dt=\"2026-12-04T11:00:00.123\"", "dt=\"nope\"")
    });
    let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("still opens");
    assert!(
        read.slides[0].ext.comments.is_empty(),
        "{:?}",
        read.slides[0].ext.comments
    );
    let evil = repacked(&bytes, "ppt/comments/comment1.xml", |x| {
        x.replace("dt=\"2026-12-04T11:00:00.123\"", "dt=\"nope\"")
    });
    let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("still opens");
    assert_eq!(
        read.slides[0].ext.comments[1],
        comment("이둘", "다른 사람 메모", "")
    );
    let one = "<p:cm authorId=\"0\" idx=\"1\"><p:pos x=\"1\" y=\"1\"/><p:text>x</p:text></p:cm>";
    let flood = repacked(&bytes, "ppt/comments/comment1.xml", |x| {
        x.replace(
            "</p:cmLst>",
            &format!("{}</p:cmLst>", one.repeat(MAX_SLIDE_COMMENTS)),
        )
    });
    // A list over the limit does not refuse the file: the first comments are kept and the rest is counted.
    let read = OoxmlCodec::unpack_pptx_rich(&flood).expect("opens");
    assert_eq!(read.slides[0].ext.comments.len(), MAX_SLIDE_COMMENTS);
    let loss = &read.settings.comment_loss;
    assert_eq!(
        loss.over_limit, 3,
        "the slide had 3 comments and 64 were added"
    );
    assert!(loss
        .warnings()
        .iter()
        .any(|w| w.contains("한도") && w.contains("저장하면 사라집니다")));
}

#[test]
fn tens_of_thousands_of_comments_open_with_the_limit_kept_and_the_rest_counted() {
    let bytes = OoxmlCodec::pack_pptx_rich(&sample(), false).expect("pack");
    let valid = "<p:cm authorId=\"0\" idx=\"1\"><p:text>x</p:text></p:cm>";
    for (what, one) in [("empty elements", "<p:cm/>"), ("valid comments", valid)] {
        let flood = repacked(&bytes, "ppt/comments/comment1.xml", |x| {
            x.replace("</p:cmLst>", &format!("{}</p:cmLst>", one.repeat(50_000)))
        });
        let read = OoxmlCodec::unpack_pptx_rich(&flood).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(
            read.slides[0].ext.comments.len() <= MAX_SLIDE_COMMENTS,
            "{what}"
        );
        let loss = &read.settings.comment_loss;
        assert!(
            loss.over_limit + loss.unreadable >= 50_000 - MAX_SLIDE_COMMENTS as u32,
            "{what}: {loss:?}"
        );
        assert!(
            read.slides[2].ext.comments.len() <= MAX_SLIDE_COMMENTS,
            "{what}"
        );
    }
}

#[test]
fn the_deck_limit_stops_the_kept_comments_and_counts_the_rest() {
    let mut deck = deck(Vec::new());
    for i in 0..(MAX_DECK_COMMENTS / MAX_SLIDE_COMMENTS) {
        deck.slides.push(slide(
            &format!("s{i}"),
            "",
            (0..MAX_SLIDE_COMMENTS)
                .map(|n| comment("김", &format!("{n}"), ""))
                .collect(),
        ));
    }
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack at the limit");
    let evil = repacked(&bytes, "ppt/comments/comment1.xml", |x| {
        x.replace(
            "</p:cmLst>",
            "<p:cm authorId=\"0\" idx=\"1\"><p:text>y</p:text></p:cm></p:cmLst>",
        )
    });
    let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("opens");
    let kept: usize = read.slides.iter().map(|s| s.ext.comments.len()).sum();
    assert_eq!(kept, MAX_DECK_COMMENTS);
    assert_eq!(read.settings.comment_loss.over_limit, 1);
}

#[test]
fn comments_that_cannot_be_shown_whole_and_modern_comments_are_warned_about() {
    let bytes = OoxmlCodec::pack_pptx_rich(&sample(), false).expect("pack");
    let evil = repacked(&bytes, "ppt/comments/comment1.xml", |x| {
        x.replace(
            "authorId=\"0\" dt=\"2026-12-04T10:30:00\"",
            "authorId=\"9\" dt=\"2026-12-04T10:30:00\"",
        )
        .replace("또 한 장", &"x".repeat(MAX_COMMENT_TEXT_BYTES + 1))
    });
    let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("opens");
    assert_eq!(read.settings.comment_loss.unreadable, 2);
    let warnings = read.settings.comment_loss.warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("메모 2개") && warnings[0].contains("저장하면 사라집니다"),
        "{warnings:?}"
    );

    let pairs: Vec<(String, Vec<u8>)> = ZipArchiveCodec::unpack(
        &bytes,
        &ZipSecurityPolicy::default(),
    )
    .expect("unpack")
    .into_iter()
    .map(|e| (e.path, e.data))
    .chain([(
        "ppt/comments/modernComment_100_0.xml".to_string(),
        b"<p188:cmLst xmlns:p188=\"http://schemas.microsoft.com/office/powerpoint/2018/8/main\"/>"
            .to_vec(),
    )])
    .collect();
    let modern = ZipArchiveCodec::pack(&pairs).expect("repack");
    let read = OoxmlCodec::unpack_pptx_rich(&modern).expect("opens");
    assert_eq!(read.settings.comment_loss.modern_slides, 1);
    assert!(read
        .settings
        .comment_loss
        .warnings()
        .iter()
        .any(|w| w.contains("스레드 메모") && w.contains("저장하면 사라집니다")));
    assert!(OoxmlCodec::unpack_pptx_rich(&bytes)
        .expect("opens")
        .settings
        .comment_loss
        .warnings()
        .is_empty());
}

#[test]
fn an_author_name_cut_at_the_limit_keeps_its_comment_through_open_and_save() {
    // 63 letters, a space and six more: the cut at 64 ends in the space, which the cleaned name does not keep.
    let raw = format!("{} {}", "A".repeat(63), "B".repeat(6));
    let cleaned = easyoffice_formats::clean_comment_author(&raw).expect("a name");
    assert_eq!(cleaned, "A".repeat(63));
    assert_eq!(
        easyoffice_formats::clean_comment_author(&cleaned).as_deref(),
        Some(cleaned.as_str()),
        "a fixed point"
    );
    let first = OoxmlCodec::pack_pptx_rich(
        &deck(vec![slide("a", "", vec![comment(&cleaned, "내용", "")])]),
        false,
    )
    .expect("pack");
    let authors = part(&first, "ppt/commentAuthors.xml")
        .expect("authors")
        .replace(&cleaned, &raw);
    let long_named = repacked(&first, "ppt/commentAuthors.xml", |_| authors.clone());
    let opened = OoxmlCodec::unpack_pptx_rich(&long_named).expect("opens");
    assert_eq!(opened.slides[0].ext.comments[0].author, cleaned);
    let saved = OoxmlCodec::pack_pptx_rich(&opened, false).expect("the opened deck saves again");
    assert_eq!(
        OoxmlCodec::unpack_pptx_rich(&saved).expect("opens").slides[0]
            .ext
            .comments,
        opened.slides[0].ext.comments
    );
}

#[test]
fn control_characters_of_a_read_comment_are_dropped() {
    let bytes = OoxmlCodec::pack_pptx_rich(&sample(), false).expect("pack");
    let evil = repacked(&bytes, "ppt/comments/comment3.xml", |x| {
        x.replace("셋째 장 메모", "셋째&#x7;&#x1B; 메모")
    });
    let read = OoxmlCodec::unpack_pptx_rich(&evil);
    // Either the XML guard refuses the character reference or the text comes back without it.
    if let Ok(read) = read {
        assert!(read.slides[2]
            .ext
            .comments
            .iter()
            .all(|c| !c.text.chars().any(|ch| ch.is_control())));
    }
}
