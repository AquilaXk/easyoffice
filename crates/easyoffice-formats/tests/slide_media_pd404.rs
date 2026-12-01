//! PD-404: audio and video of a slide survive PPTX and ODP round trips, and a hostile file (a link outside the file, a wrong
//! format, an over-limit clip, a script part posing as media) never puts a clip in the model.

use easyoffice_formats::{
    ElementFx, MediaClip, MediaFormat, MediaKind, OdfCodec, OoxmlCodec, RichSlide, RichSlideDeck,
    SlideBox, SlideElement, SlideExt, SlideMasterLayout, ZipArchiveCodec, ZipSecurityPolicy,
    MAX_MEDIA_CLIP_BYTES, MAX_SLIDE_TOTAL_MEDIA_BYTES,
};

fn mp4(len: usize, tag: u8) -> Vec<u8> {
    let mut b = vec![0, 0, 0, 20];
    b.extend_from_slice(b"ftypisom");
    b.extend_from_slice(&[0, 0, 0, 0, b'i', b's', b'o', b'm']);
    b.resize(len.max(20), tag);
    b
}

fn wav() -> Vec<u8> {
    [b"RIFF".as_slice(), &[36, 0, 0, 0], b"WAVEfmt ", &[0; 24]].concat()
}

fn picture(id: &str, clip: Option<MediaClip>) -> (SlideElement, ElementFx) {
    let kind = clip.as_ref().map_or(MediaKind::Video, MediaClip::kind);
    let mut fx = ElementFx::new(id);
    fx.media = clip;
    let el = SlideElement::Image {
        id: id.into(),
        rect: SlideBox {
            x: 60.0,
            y: 50.0,
            w: 320.0,
            h: 180.0,
        },
        image: easyoffice_formats::media_poster(kind),
        alt: "동영상".into(),
    };
    (el, fx)
}

fn deck_of(items: Vec<(SlideElement, ElementFx)>) -> RichSlideDeck {
    let (elements, fx): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    RichSlideDeck {
        slides: vec![RichSlide {
            layout: SlideMasterLayout::Blank,
            elements,
            ext: SlideExt {
                fx,
                ..SlideExt::default()
            },
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    }
}

fn clip_of(deck: &RichSlideDeck, id: &str) -> Option<MediaClip> {
    deck.slides[0].ext.fx_of(id).and_then(|f| f.media.clone())
}

fn part(pptx: &[u8], path: &str) -> Option<String> {
    let entries = ZipArchiveCodec::unpack(pptx, &ZipSecurityPolicy::default()).unwrap();
    let e = entries.iter().find(|e| e.path == path)?;
    Some(String::from_utf8_lossy(&e.data).into_owned())
}

fn edited(pptx: &[u8], path: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let entries = ZipArchiveCodec::unpack(pptx, &ZipSecurityPolicy::default()).unwrap();
    let out: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| {
            if e.path == path {
                (e.path, f(String::from_utf8(e.data).unwrap()).into_bytes())
            } else {
                (e.path, e.data)
            }
        })
        .collect();
    ZipArchiveCodec::pack(&out).unwrap()
}

#[test]
fn a_video_and_an_audio_clip_round_trip_through_pptx_with_the_media_markup() {
    let video = MediaClip::new(mp4(512, 1), MediaFormat::Mp4).unwrap();
    let audio = MediaClip::new(wav(), MediaFormat::Wav).unwrap();
    let deck = deck_of(vec![
        picture("v", Some(video.clone())),
        picture("a", Some(audio.clone())),
        picture("plain", None),
    ]);
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    let xml = part(&bytes, "ppt/slides/slide1.xml").unwrap();
    assert!(xml.contains("<a:videoFile r:link=\"rId"));
    assert!(xml.contains("<a:audioFile r:link=\"rId"));
    assert!(xml.contains("<a:hlinkClick r:id=\"\" action=\"ppaction://media\"/>"));
    assert!(xml.contains("<p14:media xmlns:p14=\"http://schemas.micro"));
    assert!(xml.contains("soft.com/office/power"));
    assert!(xml.contains("point/2010/main\" r:embed=\"rId"));
    assert!(xml.contains("uri=\"{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}\""));
    assert!(xml.contains("<p:video><p:cMediaNode") && xml.contains("<p:audio><p:cMediaNode"));
    let rels = part(&bytes, "ppt/slides/_rels/slide1.xml.rels").unwrap();
    for rel in [
        "relationships/video\"",
        "relationships/audio\"",
        "2007/relationships/media\"",
    ] {
        assert!(rels.contains(rel), "{rel}");
    }
    let types = part(&bytes, "[Content_Types].xml").unwrap();
    assert!(types.contains("Extension=\"mp4\" ContentType=\"video/mp4\""));
    assert!(types.contains("Extension=\"wav\" ContentType=\"audio/wav\""));

    let back = OoxmlCodec::unpack_pptx_rich(&bytes).unwrap();
    assert_eq!(clip_of(&back, "v"), Some(video));
    assert_eq!(clip_of(&back, "a"), Some(audio));
    assert_eq!(clip_of(&back, "plain"), None);
    assert_eq!(back.settings.media_dropped, 0);
}

#[test]
fn one_clip_used_twice_is_one_part() {
    let clip = MediaClip::new(mp4(2048, 7), MediaFormat::Mp4).unwrap();
    let deck = deck_of(vec![
        picture("one", Some(clip.clone())),
        picture("two", Some(clip)),
    ]);
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    let parts = ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()).unwrap();
    assert_eq!(
        parts
            .iter()
            .filter(|e| e.path.starts_with("ppt/media/media"))
            .count(),
        1
    );
}

#[test]
fn a_link_that_leaves_the_file_is_dropped_and_the_poster_stays() {
    let deck = deck_of(vec![picture(
        "v",
        Some(MediaClip::new(mp4(256, 3), MediaFormat::Mp4).unwrap()),
    )]);
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    let external = edited(&bytes, "ppt/slides/_rels/slide1.xml.rels", |rels| {
        rels.replace(
            "Target=\"../media/media1.mp4\"",
            "Target=\"https://example.invalid/clip.mp4\" TargetMode=\"External\"",
        )
    });
    let back = OoxmlCodec::unpack_pptx_rich(&external).unwrap();
    assert_eq!(clip_of(&back, "v"), None);
    assert!(matches!(
        back.slides[0].elements[0],
        SlideElement::Image { .. }
    ));
    assert_eq!(back.settings.media_dropped, 1);
}

#[test]
fn a_part_that_is_not_its_format_or_not_allowed_is_dropped() {
    let deck = deck_of(vec![picture(
        "v",
        Some(MediaClip::new(mp4(256, 3), MediaFormat::Mp4).unwrap()),
    )]);
    let bytes = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    let entries = ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()).unwrap();
    let swap = |from: &str, to: &str, data: &[u8]| -> Vec<u8> {
        let out: Vec<(String, Vec<u8>)> = entries
            .iter()
            .map(|e| match e.path.as_str() {
                p if p == from => (to.to_string(), data.to_vec()),
                "ppt/slides/_rels/slide1.xml.rels" | "[Content_Types].xml" => (
                    e.path.clone(),
                    String::from_utf8_lossy(&e.data)
                        .replace(
                            from.trim_start_matches("ppt/"),
                            to.trim_start_matches("ppt/"),
                        )
                        .replace(
                            "Extension=\"mp4\"",
                            &format!("Extension=\"{}\"", to.rsplit('.').next().unwrap()),
                        )
                        .into_bytes(),
                ),
                _ => (e.path.clone(), e.data.clone()),
            })
            .collect();
        ZipArchiveCodec::pack(&out).unwrap()
    };
    // HTML posing as a movie, a script with a media name, an executable extension: none becomes a clip.
    for (to, data) in [
        (
            "ppt/media/media1.mp4",
            b"<html><script>alert(1)</script></html>".to_vec(),
        ),
        ("ppt/media/media1.exe", mp4(256, 3)),
        (
            "ppt/media/media1.svg",
            b"<svg onload=\"alert(1)\"/>".to_vec(),
        ),
        ("ppt/media/media1.wav", mp4(256, 3)),
    ] {
        let hostile = swap("ppt/media/media1.mp4", to, &data);
        let back = OoxmlCodec::unpack_pptx_rich(&hostile).unwrap();
        assert_eq!(clip_of(&back, "v"), None, "{to}");
        assert_eq!(back.settings.media_dropped, 1, "{to}");
    }
}

#[test]
fn a_clip_over_the_limits_is_refused_in_the_model_and_dropped_from_a_file() {
    assert!(MediaClip::new(mp4(MAX_MEDIA_CLIP_BYTES + 1, 0), MediaFormat::Mp4).is_err());
    let clips: Vec<MediaClip> = (0u8..3)
        .map(|i| MediaClip::new(mp4(MAX_MEDIA_CLIP_BYTES, i), MediaFormat::Mp4).unwrap())
        .collect();
    assert!(clips.len() * MAX_MEDIA_CLIP_BYTES > MAX_SLIDE_TOTAL_MEDIA_BYTES);
    let items = clips
        .iter()
        .enumerate()
        .map(|(i, c)| picture(&format!("c{i}"), Some(c.clone())))
        .collect();
    assert!(
        deck_of(items).validate().is_err(),
        "the deck total is refused"
    );

    let two: Vec<_> = (0u8..2)
        .map(|i| {
            let size = MAX_SLIDE_TOTAL_MEDIA_BYTES / 2;
            let clip = MediaClip::new(mp4(size, i), MediaFormat::Mp4).unwrap();
            picture(&format!("c{i}"), Some(clip))
        })
        .collect();
    let bytes = OoxmlCodec::pack_pptx_rich(&deck_of(two), false).unwrap();
    let back = OoxmlCodec::unpack_pptx_rich(&bytes).unwrap();
    assert!(clip_of(&back, "c0").is_some() && clip_of(&back, "c1").is_some());
}

#[test]
fn a_clip_on_a_text_box_or_with_a_wrong_header_is_refused() {
    let mut deck = deck_of(vec![picture("v", None)]);
    deck.slides[0].elements[0] = SlideElement::TextBox {
        id: "v".into(),
        rect: SlideBox {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 50.0,
        },
        text: "글".into(),
        font_size_pt: 18.0,
        bold: false,
        italic: false,
        underline: false,
        align: easyoffice_formats::SlideTextAlign::Left,
        color: None,
        fill: None,
        role: None,
    };
    deck.slides[0].ext.fx_mut("v").media =
        Some(MediaClip::new(mp4(64, 1), MediaFormat::Mp4).unwrap());
    assert!(deck.validate().is_err());
    assert!(MediaClip::new(b"<svg/>".repeat(8), MediaFormat::Mp4).is_err());
    assert!(MediaClip::new(mp4(64, 1), MediaFormat::Wav).is_err());
}

#[test]
fn a_video_and_an_audio_clip_round_trip_through_odp_as_plugins() {
    let video = MediaClip::new(mp4(512, 1), MediaFormat::M4v).unwrap();
    let audio = MediaClip::new(wav(), MediaFormat::Wav).unwrap();
    let deck = deck_of(vec![
        picture("v", Some(video.clone())),
        picture("a", Some(audio.clone())),
    ]);
    let bytes = OdfCodec::pack_odp_rich(&deck).unwrap();
    let content = part(&bytes, "content.xml").unwrap();
    assert!(content.contains("<draw:plugin xlink:href=\"Media/media1.m4v\""));
    assert!(content.contains("draw:mime-type=\"video/x-m4v\""));
    assert!(content.contains("draw:mime-type=\"audio/wav\""));
    let manifest = part(&bytes, "META-INF/manifest.xml").unwrap();
    assert!(manifest.contains("Media/media2.wav"));
    let back = OdfCodec::unpack_odp_rich(&bytes).unwrap();
    assert_eq!(clip_of(&back, "v"), Some(video));
    assert_eq!(clip_of(&back, "a"), Some(audio));
}

#[test]
fn an_odp_plugin_that_leaves_the_package_is_never_followed() {
    let deck = deck_of(vec![picture(
        "v",
        Some(MediaClip::new(mp4(256, 3), MediaFormat::Mp4).unwrap()),
    )]);
    let bytes = OdfCodec::pack_odp_rich(&deck).unwrap();
    for href in [
        "https://example.invalid/a.mp4",
        "file:///etc/passwd",
        "../../a.mp4",
        "/etc/a.mp4",
    ] {
        let hostile = edited(&bytes, "content.xml", |c| {
            c.replace("Media/media1.mp4", href)
        });
        let back = OdfCodec::unpack_odp_rich(&hostile).unwrap();
        assert_eq!(clip_of(&back, "v"), None, "{href}");
        assert_eq!(back.settings.media_dropped, 1, "{href}");
        // The frame still has its poster picture.
        assert_eq!(back.slides[0].elements.len(), 1);
    }
}

#[test]
fn an_odp_plugin_without_a_poster_gets_the_generated_one() {
    let deck = deck_of(vec![picture(
        "v",
        Some(MediaClip::new(wav(), MediaFormat::Wav).unwrap()),
    )]);
    let bytes = OdfCodec::pack_odp_rich(&deck).unwrap();
    let no_poster = edited(&bytes, "content.xml", |c| {
        let start = c.find("<draw:image ").unwrap();
        let end = start + c[start..].find("/>").unwrap() + 2;
        format!("{}{}", &c[..start], &c[end..])
    });
    let back = OdfCodec::unpack_odp_rich(&no_poster).unwrap();
    assert!(clip_of(&back, "v").is_some());
    let SlideElement::Image { image, .. } = &back.slides[0].elements[0] else {
        panic!("a picture");
    };
    assert_eq!(
        image.bytes(),
        easyoffice_formats::media_poster(MediaKind::Audio).bytes()
    );
}

#[test]
fn an_empty_legacy_link_falls_back_to_embed_on_the_same_tag() {
    let video = MediaClip::new(mp4(256, 3), MediaFormat::Mp4).unwrap();
    let bytes =
        OoxmlCodec::pack_pptx_rich(&deck_of(vec![picture("v", Some(video.clone()))]), false)
            .unwrap();
    let edited_pkg = edited(&bytes, "ppt/slides/slide1.xml", |xml| {
        let link_start = xml.find("r:link=\"").unwrap();
        let link_end = link_start + 8 + xml[link_start + 8..].find('"').unwrap() + 1;
        let embed_start = xml.find("r:embed=\"").unwrap();
        let embed_end = embed_start + 9 + xml[embed_start + 9..].find('"').unwrap() + 1;
        let embed_attr = &xml[embed_start..embed_end];
        let ext_start = xml.find("<p:extLst><p:ext uri=\"{DAA4B4D4").unwrap();
        let ext_end = xml[ext_start..].find("</p:extLst>").unwrap() + ext_start + 11;
        format!(
            "{}r:link=\"\" {}{}{}",
            &xml[..link_start],
            embed_attr,
            &xml[link_end..ext_start],
            &xml[ext_end..]
        )
    });
    let back = OoxmlCodec::unpack_pptx_rich(&edited_pkg).unwrap();
    assert_eq!(clip_of(&back, "v"), Some(video));
}
