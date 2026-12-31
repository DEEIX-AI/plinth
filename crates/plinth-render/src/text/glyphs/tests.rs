//! `glyphs` 的测试辅助：读取字形缓存中的字形个数，供检查缓存复用的测试使用。
//!
//! 只在测试构建下编译。

use super::*;

impl GlyphCache {
    /// 返回缓存中的字形个数。
    pub(crate) fn cached(&self) -> usize {
        self.glyphs.len()
    }
}

#[test]
fn emoji_sequences_are_composed_by_the_emoji_font() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    // 系统中没有彩色 emoji 字体时不做比较。
    if cache.fonts.emoji_face().is_none() || cache.shaped("😀\u{fe0f}").is_none() {
        return;
    }
    let size = 20.0;
    let single = cache.lookup(FontKind::Ui, size, '😀').advance;
    assert!(single > 0.0);
    for unit in [
        "❤\u{fe0f}",
        "👍\u{1f3fd}",
        "👨\u{200d}👩\u{200d}👧",
        "🇨🇳",
        "1\u{fe0f}\u{20e3}",
    ] {
        let Some(shaped) = cache.shaped(unit) else {
            continue;
        };
        // 这两种序列在各平台的 emoji 字体中都有合成的字形。国旗、家庭组合和键帽依字体而定：
        // 字体没有合成的字形时结果是几个字形，键帽可以由数字与边框两个字形叠成。
        if matches!(unit, "❤\u{fe0f}" | "👍\u{1f3fd}") {
            assert_eq!(shaped.glyphs.len(), 1, "{unit:?}");
        }
        assert!(shaped.advance() > 0.0, "{unit:?}");
        let width = cache.measure(FontKind::Ui, Faux::default(), size, unit);
        assert!((width - shaped.advance() * size).abs() < 0.01);
        // 前后有文字时宽度是各部分之和：测量和绘制用同一种切分。
        let around = cache.measure(FontKind::Ui, Faux::default(), size, &format!("a{unit}b"));
        let ends = cache.measure(FontKind::Ui, Faux::default(), size, "ab");
        assert!((around - ends - width).abs() < 0.01, "{unit:?}");
    }
    // 由两层叠成的图形（第二层向左退回）只占一层的宽度。
    let layered = Shaped {
        slot: 0,
        glyphs: vec![(1, 0.0, 0.0, 1.0), (2, -1.0, 0.0, 1.0)],
    };
    assert!((layered.advance() - 1.0).abs() < 1e-6);
    // 按文字显示的序列不由 emoji 字体合成，宽度是其中可见字符的宽度。
    assert!(cache.shaped("a\u{fe0f}").is_none());
    let plain = cache.measure(FontKind::Ui, Faux::default(), size, "a");
    let marked = cache.measure(FontKind::Ui, Faux::default(), size, "a\u{fe0f}");
    assert!((plain - marked).abs() < 0.01);
}

#[test]
fn oversized_color_glyph_is_capped_to_four_times_font_size() {
    let (w, h) = (160u32, 80u32);
    let data = vec![200u8; (w * h * 4) as usize];
    let capped = cap_color_glyph(w, h, 20, 60, data, 12.0);
    assert_eq!(capped.format, GlyphFormat::Color);
    assert_eq!(capped.width, 48);
    assert_eq!(capped.height, 24);
    assert_eq!(capped.left, 6);
    assert_eq!(capped.top, 18);
    assert_eq!(capped.data.len(), 48 * 24 * 4);
}

#[test]
fn cell_painter_matches_cell_char_pixel_for_pixel() {
    let bg = Color::hex(0x1e1e1e);
    let mut renderer =
        Renderer::offscreen(320.0, 48.0, 2.0, bg, None, None).expect("系统里有等宽字体");
    let cell = renderer.metrics(FontKind::Mono, 14.0).cell;
    let clip = Rect::new(0.0, 0.0, 320.0, 48.0);
    let fg = Color::hex(0xd4d4d4);
    let accent = Color::hex(0x569cd6).alpha(0.75);
    let sample: Vec<char> = "0123abc 中文测试，标点！XYZ".chars().collect();

    let mut expected = Vec::new();
    renderer.draw(|frame| {
        let mut x = 8.0;
        for (i, &c) in sample.iter().enumerate() {
            let kind = if i % 5 == 0 {
                FontKind::MonoItalic
            } else {
                FontKind::Mono
            };
            let color = if i % 3 == 0 { accent } else { fg };
            let cells = if c.is_ascii() { 1 } else { 2 };
            frame.cell_char(kind, 14.0, x, 28.0, cell, cells, c, color, clip);
            x += cells as f32 * cell;
        }
        expected = frame.snapshot(clip).px;
    });

    let mut actual = Vec::new();
    renderer.draw(|frame| {
        let mut painter = frame.cell_painter(14.0, 28.0, cell, clip);
        let mut x = 8.0;
        for (i, &c) in sample.iter().enumerate() {
            let kind = if i % 5 == 0 {
                FontKind::MonoItalic
            } else {
                FontKind::Mono
            };
            let color = if i % 3 == 0 { accent } else { fg };
            let cells = if c.is_ascii() { 1 } else { 2 };
            painter.draw_char(kind, x, cells, c, color);
            x += cells as f32 * cell;
        }
        actual = frame.snapshot(clip).px;
    });

    assert_eq!(actual, expected);
}

#[test]
fn shape_lang_maps_cjk_tags_to_harfrust_languages() {
    use crate::text::shaper::ShapeLang;

    assert_eq!(ShapeLang::from_tag("zh-CN"), ShapeLang::ZhHans);
    assert_eq!(ShapeLang::from_tag("zh-TW"), ShapeLang::ZhHant);
    assert_eq!(ShapeLang::from_tag("zh_HK"), ShapeLang::ZhHant);
    assert_eq!(ShapeLang::from_tag("ja-JP"), ShapeLang::Ja);
    assert_eq!(ShapeLang::from_tag("ko-KR"), ShapeLang::Ko);
    assert_eq!(ShapeLang::from_tag("en-US"), ShapeLang::Default);

    for lang in [
        ShapeLang::ZhHans,
        ShapeLang::ZhHant,
        ShapeLang::Ja,
        ShapeLang::Ko,
    ] {
        assert!(lang.to_harfrust().is_some(), "{lang:?}");
    }
    assert!(ShapeLang::Default.to_harfrust().is_none());
}

#[test]
fn opsz_uses_logical_size_and_zero_for_non_opsz_faces() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    cache.fonts.prepare(FontKind::Mono);
    let mono = cache.fonts.primary_face(FontKind::Mono).expect("mono face");
    assert_eq!(mono.optical_quantized(14.0), 0);

    cache.fonts.prepare(FontKind::Ui);
    let ui = cache.fonts.primary_face(FontKind::Ui).expect("ui face");
    let small = ui.optical_quantized(14.0);
    let large = ui.optical_quantized(32.0);
    if small != 0 || large != 0 {
        assert_ne!(small, large);
        let _ = ui.font_at_optical(small);
        let _ = ui.font_at_optical(large);
        let s1 =
            cache.shape_proportional_in(FontKind::Ui, Faux::default(), 14.0, "Hello", 0..5, true);
        let s2 =
            cache.shape_proportional_in(FontKind::Ui, Faux::default(), 32.0, "Hello", 0..5, true);
        assert_eq!(s1.advances.len(), 5);
        assert_eq!(s2.advances.len(), 5);
        assert!(s2.advances.iter().sum::<f32>() > s1.advances.iter().sum::<f32>());
    }
}

#[test]
fn cluster_char_spans_match_byte_search_even_when_the_cursor_skips() {
    let text = "字office，a\u{301}𠮷";
    let bytes: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    for (i, &start) in bytes.iter().enumerate() {
        for (j, &end) in bytes.iter().enumerate().skip(i + 1) {
            for cursor in 0..=bytes.len() {
                assert_eq!(cluster_chars(&bytes, cursor, start, end), (i, j));
            }
        }
    }
}

#[test]
fn proportional_run_shaper_caches_and_respects_ligatures_flag() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    let text = "office workflow AV To";
    let first = cache.shape_proportional_in(
        FontKind::Ui,
        Faux::default(),
        16.0,
        text,
        0..text.len(),
        true,
    );
    let second = cache.shape_proportional_in(
        FontKind::Ui,
        Faux::default(),
        16.0,
        text,
        0..text.len(),
        true,
    );
    assert_eq!(first.advances.len(), text.chars().count());
    assert_eq!(first.advances, second.advances);
    assert_eq!(first.glyphs.len(), second.glyphs.len());
    for (a, b) in first.glyphs.iter().zip(&second.glyphs) {
        assert_eq!(a.glyph, b.glyph);
        assert_eq!(a.x, b.x);
        assert_eq!(a.y, b.y);
        assert_eq!(a.char_index, b.char_index);
    }

    let no_lig = cache.shape_proportional_in(
        FontKind::Ui,
        Faux::default(),
        16.0,
        text,
        0..text.len(),
        false,
    );
    assert_eq!(no_lig.advances.len(), text.chars().count());
    assert!(no_lig.ligature_continuations.is_empty());
}

#[test]
fn proportional_run_shaper_applies_punctuation_context() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    let text = "中文“测试”";
    let shaped = cache.shape_proportional_in(
        FontKind::Ui,
        Faux::default(),
        16.0,
        text,
        0..text.len(),
        true,
    );
    assert_eq!(shaped.advances.len(), text.chars().count());

    let mut ctx = PunctuationContext::new(text);
    for (byte, c) in text.char_indices() {
        if matches!(c, '“' | '”')
            && let Some((expected_slot, _, _)) =
                ctx.glyph(&mut cache.fonts, FontKind::Ui, Faux::default(), byte, c)
        {
            let char_idx = text[..byte].chars().count() as u32;
            let glyph = shaped
                .glyphs
                .iter()
                .find(|g| g.char_index == char_idx)
                .expect("quote glyph present");
            assert_eq!(glyph.slot, expected_slot);
        }
    }
    let measured = cache.measure_in(FontKind::Ui, Faux::default(), 16.0, text, 0..text.len());
    assert!(measured > 0.0);
    assert!(shaped.advances.iter().sum::<f32>() > 0.0);
}

#[test]
fn paint_shaped_span_supports_dimming_and_rejects_stale_revision() {
    let bg = Color::hex(0xffffff);
    let mut renderer =
        Renderer::offscreen(240.0, 48.0, 2.0, bg, None, None).expect("系统里有等宽字体");
    let clip = Rect::new(0.0, 0.0, 240.0, 48.0);
    let text = "Hello AV World";

    let mut full_px = Vec::new();
    let mut dimmed_px = Vec::new();
    renderer.draw(|frame| {
        let rev = frame.font_revision();
        let shaped = frame.shape_proportional_in(
            FontKind::Ui,
            Faux::default(),
            16.0,
            text,
            0..text.len(),
            true,
        );
        let span = ShapedSpan {
            revision: rev,
            glyphs: shaped.glyphs.into_boxed_slice(),
        };
        assert!(frame.paint_shaped_span(
            16.0,
            (8.0, 28.0),
            &shaped.advances,
            0.0,
            &span,
            Color::hex(0x111111),
            &[],
            clip,
        ));
        full_px = frame.snapshot(clip).px;

        let stale = ShapedSpan {
            revision: rev.wrapping_add(1),
            glyphs: span.glyphs.clone(),
        };
        assert!(!frame.paint_shaped_span(
            16.0,
            (8.0, 28.0),
            &shaped.advances,
            0.0,
            &stale,
            Color::hex(0x111111),
            &[],
            clip,
        ));
    });

    renderer.draw(|frame| {
        let rev = frame.font_revision();
        let shaped = frame.shape_proportional_in(
            FontKind::Ui,
            Faux::default(),
            16.0,
            text,
            0..text.len(),
            true,
        );
        let span = ShapedSpan {
            revision: rev,
            glyphs: shaped.glyphs.into_boxed_slice(),
        };
        assert!(frame.paint_shaped_span(
            16.0,
            (8.0, 28.0),
            &shaped.advances,
            0.0,
            &span,
            Color::hex(0x111111),
            &[(0, 5, 0.25)],
            clip,
        ));
        dimmed_px = frame.snapshot(clip).px;
    });

    assert_ne!(full_px, dimmed_px);
    assert!(full_px.iter().any(|&p| p != 0xffffffff));
}

#[test]
fn advance_key_preserves_u16_slot_ids_above_255() {
    let k1 = advance_key(256, 42, 64);
    let k2 = advance_key(257, 42, 64);
    let k3 = advance_key(0, 42, 64);
    let k4 = advance_key(u16::MAX, 42, 64);
    assert_ne!(k1, k2);
    assert_ne!(k1, k3);
    assert_ne!(k1, k4);
    assert_eq!((k1 >> 48) as u16, 256);
    assert_eq!((k2 >> 48) as u16, 257);
    assert_eq!((k4 >> 48) as u16, u16::MAX);
}

#[test]
fn shape_proportional_clears_oblique_flag_for_true_italic() {
    let candidates = [
        FontSpec::Name("Georgia".into()),
        FontSpec::Name("Times New Roman".into()),
        FontSpec::Name("DejaVu Serif".into()),
    ];
    let Some(family) = candidates.into_iter().find(|s| s.resolve().is_some()) else {
        return;
    };
    let body = [family];
    let fonts = Fonts::load_set(
        crate::FontSet {
            body: &body,
            ..crate::FontSet::default()
        },
        400,
    )
    .unwrap();
    let mut cache = GlyphCache::new(fonts);
    let italic = Faux {
        italic: true,
        ..Default::default()
    };
    let shaped = cache.shape_proportional_in(FontKind::Body, italic, 16.0, "Italic", 0..6, true);
    assert_eq!(shaped.advances.len(), 6);
    assert!(!shaped.glyphs.is_empty());
    assert!(
        shaped.glyphs.iter().all(|g| g.flags & SHAPED_OBLIQUE == 0),
        "true italic glyphs should not be synthetically sheared"
    );
}

#[test]
fn horizontal_ink_em_returns_valid_bounds_for_cjk_punctuation() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    for ch in ['，', '「'] {
        if let Some((left, right)) = cache.glyph_ink_x_em(FontKind::Body, Faux::default(), ch) {
            assert!(
                (0.0..1.2).contains(&left) && left < right && right <= 1.2,
                "{ch:?}: ({left}, {right})"
            );
        }
    }
}

#[test]
fn slot_scale_preserves_unity_for_primary_mono_and_dead_zone() {
    assert_eq!(std::mem::size_of::<ShapedRunGlyph>(), 20);
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    let mono_primary = cache.fonts.primary(FontKind::Mono);
    let ui_primary = cache.fonts.primary(FontKind::Ui);
    assert_eq!(cache.slot_scale(FontKind::Mono, mono_primary), 1.0);
    assert_eq!(cache.slot_scale(FontKind::Ui, ui_primary), 1.0);
    let (cjk_slot, _) = cache.fonts.resolve(FontKind::Body, '中');
    let cjk_scale = cache.slot_scale(FontKind::Body, cjk_slot);
    assert!((0.85..=1.15).contains(&cjk_scale), "cjk_scale={cjk_scale}");
    let (ui_cjk_slot, _) = cache.fonts.resolve(FontKind::Ui, '中');
    let ui_cjk_scale = cache.slot_scale(FontKind::Ui, ui_cjk_slot);
    assert!(
        (0.85..=1.15).contains(&ui_cjk_scale),
        "ui_cjk_scale={ui_cjk_scale}"
    );
    #[cfg(target_os = "macos")]
    {
        assert!(
            (cjk_scale - 1.0).abs() < 1e-4,
            "macOS Body CJK fallback should not be shrunk: cjk_scale={cjk_scale}"
        );
        assert!(
            (ui_cjk_scale - 1.0).abs() < 1e-4,
            "macOS Ui CJK fallback should not be shrunk: ui_cjk_scale={ui_cjk_scale}"
        );
    }
    assert_eq!(cache.slot_scale(FontKind::Mono, cjk_slot), 1.0);
    assert_eq!(cache.slot_scale(FontKind::Math, cjk_slot), 1.0);
}

#[test]
fn bold_italic_cell_never_silently_drops_bold() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    let regular_italic = cache.lookup_cell_styled(FontKind::MonoItalic, false, 14.0, 'A');
    let bold_italic = cache.lookup_cell_styled(FontKind::MonoItalic, true, 14.0, 'A');
    assert!(
        bold_italic.slot != regular_italic.slot || bold_italic.faux_bold,
        "bold-italic cell must either resolve a distinct bold-italic face or set faux_bold"
    );
}

#[test]
fn cell_painter_styled_bold_differs_from_regular() {
    let bg = Color::hex(0x1e1e1e);
    let fg = Color::hex(0xd4d4d4);
    let clip = Rect::new(0.0, 0.0, 120.0, 40.0);
    let mut renderer = Renderer::offscreen(120.0, 40.0, 2.0, bg, None, None).expect("mono font");
    let cell = renderer.metrics(FontKind::Mono, 14.0).cell;

    let mut regular = Vec::new();
    renderer.draw(|frame| {
        let mut painter = frame.cell_painter(14.0, 26.0, cell, clip);
        painter.draw_char_styled(FontKind::Mono, false, 8.0, 1, 'A', fg);
        painter.draw_char_styled(FontKind::Mono, false, 8.0 + cell * 2.0, 2, '中', fg);
        regular = frame.snapshot(clip).px;
    });

    let mut bold = Vec::new();
    renderer.draw(|frame| {
        let mut painter = frame.cell_painter(14.0, 26.0, cell, clip);
        painter.draw_char_styled(FontKind::Mono, true, 8.0, 1, 'A', fg);
        painter.draw_char_styled(FontKind::Mono, true, 8.0 + cell * 2.0, 2, '中', fg);
        bold = frame.snapshot(clip).px;
    });

    assert_ne!(regular, bold);
}

#[test]
fn mono_face_reports_gsub_ligature_table_and_shaper_handles_ligature_runs() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("mono font");
    let mut cache = GlyphCache::new(fonts);
    cache.fonts.prepare(FontKind::Mono);
    let mono_slot = cache.fonts.primary(FontKind::Mono);
    let has_lig = cache.fonts.slot_has_ligatures(mono_slot);
    let face_lig = cache
        .fonts
        .face(mono_slot)
        .is_some_and(crate::text::face::Face::has_ligatures);
    assert_eq!(has_lig, face_lig);

    // Calling shape_mono_ligatures repeatedly must stay deterministic and respect guards.
    assert!(
        cache
            .shape_mono_ligatures(FontKind::Mono, false, "=")
            .is_none()
    );
    assert!(
        cache
            .shape_mono_ligatures(FontKind::Ui, false, "=>")
            .is_none()
    );
    assert!(
        cache
            .shape_mono_ligatures(FontKind::Mono, false, "中文")
            .is_none()
    );
    let first = cache.shape_mono_ligatures(FontKind::Mono, false, "=>");
    let second = cache.shape_mono_ligatures(FontKind::Mono, false, "=>");
    assert_eq!(first.is_some(), second.is_some());
    if let (Some((s1, b1, o1, r1)), Some((s2, b2, o2, r2))) = (first, second) {
        assert_eq!((s1, b1, o1), (s2, b2, o2));
        assert_eq!(r1.glyphs.len(), r2.glyphs.len());
    }

    // Verify CellPainter::draw_ligature_run falls back cleanly when no ligature is shaped.
    let bg = Color::hex(0x1e1e1e);
    let fg = Color::hex(0xd4d4d4);
    let clip = Rect::new(0.0, 0.0, 120.0, 40.0);
    let mut renderer = Renderer::offscreen(120.0, 40.0, 2.0, bg, None, None).expect("mono font");
    let cell = renderer.metrics(FontKind::Mono, 14.0).cell;
    let mut drawn_lig = false;
    let mut lig_px = Vec::new();
    renderer.draw(|frame| {
        let mut painter = frame.cell_painter(14.0, 26.0, cell, clip);
        drawn_lig = painter.draw_ligature_run(FontKind::Mono, false, 8.0, "=>", fg);
        if !drawn_lig {
            painter.draw_char_styled(FontKind::Mono, false, 8.0, 1, '=', fg);
            painter.draw_char_styled(FontKind::Mono, false, 8.0 + cell, 1, '>', fg);
        }
        lig_px = frame.snapshot(clip).px;
    });
    if !drawn_lig {
        let mut fallback_px = Vec::new();
        renderer.draw(|frame| {
            let mut painter = frame.cell_painter(14.0, 26.0, cell, clip);
            painter.draw_char_styled(FontKind::Mono, false, 8.0, 1, '=', fg);
            painter.draw_char_styled(FontKind::Mono, false, 8.0 + cell, 1, '>', fg);
            fallback_px = frame.snapshot(clip).px;
        });
        assert_eq!(lig_px, fallback_px);
    }
}

#[test]
fn windows_font_smoothing_maps_to_desktop_text_settings() {
    use crate::text::antialias::{DesktopAntialias, DesktopTextSettings, SubpixelOrder};

    let rgb = DesktopTextSettings::from_windows_font_smoothing(true, 2, 1);
    assert_eq!(
        rgb.antialias,
        Some(DesktopAntialias::Subpixel(SubpixelOrder::Rgb))
    );
    assert_eq!(rgb.hinting, Some(true));

    let bgr = DesktopTextSettings::from_windows_font_smoothing(true, 2, 0);
    assert_eq!(
        bgr.antialias,
        Some(DesktopAntialias::Subpixel(SubpixelOrder::Bgr))
    );
    assert_eq!(bgr.hinting, Some(true));

    let gray = DesktopTextSettings::from_windows_font_smoothing(true, 1, 1);
    assert_eq!(gray.antialias, Some(DesktopAntialias::Grayscale));
    assert_eq!(gray.hinting, Some(true));

    let off = DesktopTextSettings::from_windows_font_smoothing(false, 2, 1);
    assert_eq!(off.antialias, Some(DesktopAntialias::None));
    assert_eq!(off.hinting, Some(true));
}
