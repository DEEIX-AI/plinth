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
fn the_sequence_cache_keeps_entries_in_use_across_generations() {
    let fonts = Fonts::load(&[], &[], &[], &[], 400).expect("系统里有等宽字体");
    let mut cache = GlyphCache::new(fonts);
    let kept = "a\u{fe0f}";
    cache.shaped(kept);
    // 写入两代容量的不同序列，其间一直使用 `kept`：它随每次换代搬回新一代，总项数不超过两代。
    for code in 0..2 * SEQUENCE_ENTRIES as u32 {
        let c = char::from_u32(0x4e00 + code).unwrap();
        cache.shaped(&format!("{c}\u{fe0f}"));
        cache.shaped(kept);
        assert!(cache.sequences[0].contains_key(kept));
    }
    assert!(cache.sequences[0].len() <= SEQUENCE_ENTRIES);
    assert!(cache.sequences[1].len() <= SEQUENCE_ENTRIES);
}

#[test]
fn glyph_key_equality_and_hash_distinguish_every_field() {
    use std::hash::{Hash, Hasher};

    let hash_of = |key: GlyphKey| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut h);
        h.finish()
    };
    let base = GlyphKey {
        slot: 0xab,
        glyph: 0x1234,
        size: 0x5678_9abc,
        subpixel: 2,
        oblique: false,
        bold: false,
        dark: false,
        squeeze: 0,
        raster: Raster::Grayscale,
        hinted: false,
    };
    let variants = [
        GlyphKey { slot: 0xac, ..base },
        GlyphKey {
            glyph: 0x1235,
            ..base
        },
        GlyphKey {
            size: 0x5678_9abd,
            ..base
        },
        GlyphKey {
            subpixel: 3,
            ..base
        },
        GlyphKey {
            oblique: true,
            ..base
        },
        GlyphKey { bold: true, ..base },
        GlyphKey { dark: true, ..base },
        GlyphKey { squeeze: 1, ..base },
        GlyphKey {
            squeeze: MAX_SQUEEZE,
            ..base
        },
        GlyphKey {
            raster: Raster::Monochrome,
            ..base
        },
        GlyphKey {
            raster: Raster::Subpixel(SubpixelOrder::Rgb, LcdFilter::Default),
            ..base
        },
        GlyphKey {
            hinted: true,
            ..base
        },
    ];
    let base_hash = hash_of(base);
    for v in variants {
        assert_ne!(v, base, "{v:?}");
        assert_ne!(hash_of(v), base_hash, "{v:?}");
    }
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
