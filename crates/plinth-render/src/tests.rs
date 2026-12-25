//! `Renderer` 的测试：整帧绘制的透明度与裁剪、模拟粗体和斜体、多个窗口共用的字形缓存，
//! 以及由系统提供的字形轮廓。

use std::path::PathBuf;

use super::*;

#[cfg(target_os = "macos")]
#[test]
fn multilingual_text_shapes_with_system_fallbacks() {
    let mut renderer = Renderer::offscreen(40.0, 40.0, 1.0, Color::hex(0), None, None).unwrap();
    renderer.draw(|frame| {
        let mut glyphs = |text: &str| {
            frame
                .glyphs
                .visual_clusters(FontKind::Body, Faux::default(), 16.0, text)
                .iter()
                .flat_map(|cluster| cluster.glyphs.iter())
                .map(|glyph| (glyph.resolved.slot, glyph.resolved.glyph))
                .collect::<Vec<_>>()
        };
        for sample in [
            "العربية 09:30",
            "עִבְרִית",
            "पुस्तकालय",
            "গ্রন্থাগার",
            "ห้องสมุด",
            "បណ្ណាល័យ",
            "မြန်မာ",
            "አማርኛ",
        ] {
            let selected = glyphs(sample);
            assert!(!selected.is_empty(), "{sample}");
            assert!(
                selected.iter().all(|&(_, id)| id != 0),
                "{sample}: {selected:?}"
            );
        }
        assert_eq!(glyphs("한글"), glyphs("한글"));
        let isolated = glyphs("ب");
        assert_ne!(glyphs("بب"), isolated.repeat(2));
        let thai_base = frame.measure(FontKind::Body, 16.0, "ห");
        let thai_with_mark = frame.measure(FontKind::Body, 16.0, "ห้");
        assert!((thai_base - thai_with_mark).abs() < 0.1);
        let breaks: Vec<_> = line_breaks("ห้องสมุดเปิด").collect();
        assert!(
            breaks[8],
            "Thai permits a line break between ห้องสมุด and เปิด"
        );
    });
}

/// 用字体 `font` 的 `kind` 字形画字符 `c`，返回字形上半部分与下半部分墨迹的平均横坐标
/// （物理像素）。
#[cfg(target_os = "macos")]
fn lean(font: &str, kind: FontKind, c: char) -> (f32, f32) {
    let spec = FontSpec::Path(font.into());
    let mut renderer =
        Renderer::offscreen(40.0, 40.0, 1.0, Color::hex(0x000000), Some(&spec), None).unwrap();
    renderer.draw(|frame| {
        let all = frame.bounds();
        frame.cell_char(kind, 30.0, 5.0, 32.0, 30.0, 1, c, Color::hex(0xffffff), all);
    });
    let image = renderer.image().unwrap();
    let w = image.width as usize;
    let mean_x = |rows: std::ops::Range<usize>| {
        let (mut sum, mut n) = (0.0, 0.0);
        for y in rows {
            for x in 0..w {
                let ink = (image.pixels[y * w + x] & 0xff) as f32;
                sum += ink * x as f32;
                n += ink;
            }
        }
        sum / n
    };
    (mean_x(6..18), mean_x(18..30))
}

#[test]
fn opacity_fades_everything_drawn_inside_it() {
    let mut renderer =
        Renderer::offscreen(20.0, 10.0, 1.0, Color::hex(0x000000), None, None).unwrap();
    renderer.draw(|frame| {
        frame.with_opacity(0.5, |frame| {
            frame.rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::hex(0xffffff));
            // 嵌套时相乘：0.5 × 0.5。
            frame.with_opacity(0.5, |frame| {
                frame.rect(Rect::new(10.0, 0.0, 10.0, 10.0), Color::hex(0xffffff));
            });
        });
    });
    let image = renderer.image().unwrap();
    let red = |x: usize| image.pixels[5 * 20 + x] & 0xff;
    assert!((126..=129).contains(&red(5)), "{}", red(5));
    assert!((62..=66).contains(&red(15)), "{}", red(15));
}

#[test]
fn zoom_scales_drawing_without_resizing_the_image() {
    let mut renderer =
        Renderer::offscreen(40.0, 20.0, 2.0, Color::hex(0x000000), None, None).unwrap();
    // 物理尺寸不变，逻辑尺寸按倍数变小；反复设置不累积误差。
    renderer.set_zoom(1.25);
    assert_eq!(renderer.scale_factor(), 2.5);
    assert_eq!(renderer.logical_size(), (32.0, 16.0));
    renderer.set_zoom(2.0);
    renderer.set_zoom(1.0);
    assert_eq!(renderer.logical_size(), (40.0, 20.0));

    // 1 逻辑像素宽的竖线在 2 倍缩放下占 4 个物理像素。
    renderer.set_zoom(2.0);
    renderer.draw(|frame| frame.rect(Rect::new(1.0, 0.0, 1.0, 10.0), Color::hex(0xffffff)));
    let image = renderer.image().unwrap();
    let lit = (0..image.width as usize)
        .filter(|&x| image.pixels[x] & 0xff > 0)
        .count();
    assert_eq!((image.width, lit), (80, 4));
}

#[test]
fn faux_bold_is_heavier_and_wider() {
    // 西文取自界面字体，中文落到后备字体（macOS 15 起苹方的轮廓由系统提供）：两种字形都加粗。
    for c in ['H', '中'] {
        let ink = |bold: bool| {
            let mut renderer =
                Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0x000000), None, None).unwrap();
            let mut advance = 0.0;
            renderer.draw(|frame| {
                let all = frame.bounds();
                let faux = Faux {
                    bold,
                    italic: false,
                    weight: None,
                };
                advance = frame.advance_faux(FontKind::Ui, faux, 30.0, c);
                let text = c.to_string();
                frame.text_faux(
                    FontKind::Ui,
                    faux,
                    30.0,
                    5.0,
                    32.0,
                    &text,
                    Color::hex(0xffffff),
                    all,
                );
            });
            let image = renderer.image().unwrap();
            let sum: u32 = image.pixels.iter().map(|p| p & 0xff).sum();
            (sum, advance)
        };
        let (regular, regular_advance) = ink(false);
        let (bold, bold_advance) = ink(true);
        assert!(
            bold as f32 > regular as f32 * 1.15,
            "{c}：{regular} → {bold}"
        );
        // 比例西文真粗体与模拟粗体前进宽度增大；全角汉字真粗体（如苹方 Semibold）保持方块 1em 等宽。
        if c.is_ascii() {
            assert!(bold_advance > regular_advance, "{c}");
        } else {
            assert!(bold_advance >= regular_advance, "{c}");
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn fonts_without_italics_are_slanted_to_the_right() {
    // Monaco 没有斜体：正体竖直，斜体由正体斜切而成，上半部分比下半部分靠右。
    let monaco = "/System/Library/Fonts/Monaco.ttf";
    let (top, bottom) = lean(monaco, FontKind::Mono, '|');
    assert!((top - bottom).abs() < 0.5, "正体是竖直的：{top} {bottom}");
    let (top, bottom) = lean(monaco, FontKind::MonoItalic, '|');
    assert!(top > bottom + 1.0, "斜体向右倾：{top} {bottom}");
    // 注释里的中文落到后备字体（苹方，由系统提供轮廓）上，同样斜切。
    let (upright_top, upright_bottom) = lean(monaco, FontKind::Mono, '中');
    let (top, bottom) = lean(monaco, FontKind::MonoItalic, '中');
    assert!(
        top - bottom > upright_top - upright_bottom + 1.0,
        "中文也向右倾：{top} {bottom}"
    );
}

#[test]
fn cached_strokes_look_the_same_as_direct_ones() {
    use std::f32::consts::PI;
    // 同一个图标画在相差整数个物理像素的两处：第二次使用第一次存下的蒙版。结果与直接逐像素
    // 描边完全相同，半透明的颜色也相同（蒙版不经过文字的覆盖率映射）。
    let icon = |x: f32| {
        [
            Stroke::Circle(x + 6.0, 7.3, 4.5),
            Stroke::Arc(x + 6.0, 7.3, 2.0, 0.0, 1.75 * PI),
            Stroke::Line(x + 1.0, 13.3, x + 11.0, 13.3),
        ]
    };
    let color = Color::hex(0xffcc00).alpha(0.8);
    let background = Color::hex(0x202020);
    let mut renderer = Renderer::offscreen(40.0, 20.0, 2.0, background, None, None).unwrap();
    for _ in 0..2 {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.stroke(&icon(2.25), 1.25, color, all);
            frame.stroke(&icon(22.25), 1.25, color, all);
        });
    }
    let image = renderer.image().unwrap();

    let (w, h) = (image.width as usize, image.height as usize);
    let mut px = vec![0; w * h];
    let mut canvas = Canvas::new(&mut px, w, h, w);
    canvas.fill(background.argb());
    let all = IRect::new(0, 0, w as i32, h as i32);
    for x in [2.25, 22.25] {
        canvas.stroke(&icon(x), 1.25, 2.0, color.argb(), all);
    }
    assert!(image.pixels == px);
}

#[test]
fn nothing_is_drawn_outside_within() {
    let mut renderer = Renderer::offscreen(40.0, 40.0, 1.0, Color::hex(0x000000), None, None)
        .expect("测试机上有系统字体");
    let clip = Rect::new(10.0, 10.0, 20.0, 20.0);
    renderer.draw(|frame| {
        frame.within(clip, |frame| {
            // 每种绘制调用都传入一个比 `within` 范围更大的裁剪框。
            let all = frame.bounds();
            frame.rect_clipped(all, Color::hex(0xffffff), 0.0, all);
            frame.rect_clipped(all, Color::hex(0xffffff), 4.0, all);
            let line = [Stroke::Line(0.0, 20.0, 40.0, 20.0)];
            frame.stroke(&line, 2.0, Color::hex(0xffffff), all);
            frame.text(
                FontKind::Ui,
                30.0,
                0.0,
                35.0,
                "WWW",
                Color::hex(0xffffff),
                all,
            );
            // 嵌套的 `within` 不会比外层更大。
            frame.within(all, |frame| frame.rect(all, Color::hex(0xffffff)));
        });
        // 离开 `within` 后恢复不受限制的绘制。
        frame.rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::hex(0xff0000));
    });

    let image = renderer.image().unwrap();
    let at = |x: u32, y: u32| image.pixels[(y * image.width + x) as usize] & 0xff_ffff;
    assert_eq!(at(0, 0), 0xff0000);
    for (x, y) in [(5, 20), (35, 20), (20, 5), (20, 35), (9, 9), (30, 30)] {
        assert_eq!(at(x, y), 0, "({x}, {y}) 在限制外面");
    }
    assert_eq!(at(20, 20), 0xffffff);
}

#[test]
fn windows_sharing_glyphs_draw_the_same_and_rasterize_once() {
    let draw = |renderer: &mut Renderer| {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.text(
                FontKind::Ui,
                20.0,
                2.0,
                24.0,
                "Wg中",
                Color::hex(0xffffff),
                all,
            );
        });
        renderer.image().unwrap().pixels.clone()
    };
    let new = || Renderer::offscreen(60.0, 30.0, 2.0, Color::hex(0), None, None).unwrap();
    let mut first = new();
    let alone = draw(&mut first);
    let mut second = new();
    second.use_glyphs(first.shared_glyphs());
    assert!(Rc::ptr_eq(&first.glyphs, &second.glyphs));

    // 第二个窗口绘制同样的字：缓存里已经有了，不再多出字形，绘制结果相同。
    let before = first.glyphs.borrow().cached();
    assert_eq!(draw(&mut second), alone);
    assert_eq!(first.glyphs.borrow().cached(), before);
}

#[test]
fn base_rects_look_the_same_declared_or_not() {
    let new = || Renderer::offscreen(20.0, 10.0, 2.0, Color::hex(0x101010), None, None).unwrap();
    // 声明 `declared`（`None` 时不声明）后绘制底色矩形 `base` 和其上的一个矩形。
    let draw = |declared: Option<&[(Rect, Color)]>, base: &[(Rect, Color)]| {
        let mut renderer = new();
        if let Some(rects) = declared {
            renderer.base_next_frame(rects);
        }
        renderer.draw(|frame| {
            frame.base(base);
            frame.rect(Rect::new(4.0, 4.0, 8.0, 2.0), Color::hex(0xffffff));
        });
        renderer.image().unwrap().pixels.clone()
    };
    let base = [
        (Rect::new(0.0, 0.0, 6.5, 10.0), Color::hex(0x112233)),
        (Rect::new(5.0, 2.0, 15.0, 6.0), Color::hex(0x445566)),
    ];
    let plain = draw(None, &base);
    assert_eq!(plain[0] & 0xff_ffff, 0x112233);
    assert_eq!(plain[2 * 40 + 39] & 0xff_ffff, 0x101010);
    assert_eq!(plain[5 * 40 + 39] & 0xff_ffff, 0x445566);
    // 声明的与绘制的一致。
    assert_eq!(draw(Some(&base), &base), plain);
    // 不一致：画面上不留下声明的矩形。
    let other = [(Rect::new(0.0, 0.0, 20.0, 10.0), Color::hex(0xff0000))];
    assert_eq!(draw(Some(&other), &base), plain);
    // 存在非不透明的颜色：不声明，逐个混合。
    let sheer = [base[0], (base[1].0, base[1].1.alpha(0.5))];
    assert_eq!(draw(Some(&sheer), &sheer), draw(None, &sheer));
}

/// 字重对有字重轴的字体、没有字重轴的字体和轮廓由系统提供的字体都生效，字宽不变。
#[cfg(target_os = "macos")]
#[test]
fn font_weight_changes_the_ink_of_every_kind_of_font() {
    let sf = FontSpec::Path("/System/Library/Fonts/SFNSMono.ttf".into());
    let monaco = FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into());
    let ink = |spec: &FontSpec, weight: u16, c: char| {
        let mut renderer =
            Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0x000000), None, None).unwrap();
        renderer
            .set_fonts(
                FontSet {
                    mono: std::slice::from_ref(spec),
                    ..FontSet::default()
                },
                weight,
            )
            .unwrap();
        let mut advance = 0.0;
        renderer.draw(|frame| {
            let all = frame.bounds();
            let text = c.to_string();
            advance = frame.text(
                FontKind::Mono,
                30.0,
                5.0,
                32.0,
                &text,
                Color::hex(0xffffff),
                all,
            );
        });
        let image = renderer.image().unwrap();
        let sum: u32 = image.pixels.iter().map(|p| p & 0xff).sum();
        (sum, advance)
    };
    for (spec, c, has_axis) in [(&sf, 'H', true), (&monaco, 'H', false), (&sf, '中', false)] {
        let (regular, width) = ink(spec, FONT_WEIGHT_NORMAL, c);
        let (bold, bold_width) = ink(spec, 700, c);
        let (light, light_width) = ink(spec, 300, c);
        assert!(
            bold as f32 > regular as f32 * 1.15,
            "{c}：{regular} → {bold}"
        );
        assert_eq!((bold_width, light_width), (width, width), "{c}");
        if has_axis {
            assert!(
                (light as f32) < regular as f32 * 0.95,
                "{c}：{regular} → {light}"
            );
        } else {
            assert_eq!(light, regular, "{c}");
        }
    }
}

/// 缩放绘制位图：每个目标像素取最近的源像素，超出裁剪范围的部分不绘制。
#[test]
fn scaled_pixels_take_the_nearest_source_pixel() {
    // 2 × 2 的位图：红、绿、蓝、白，放大到 8 × 8。
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let mut renderer =
        Renderer::offscreen(12.0, 12.0, 1.0, Color::hex(0x000000), None, None).unwrap();
    renderer.draw(|frame| {
        let clip = Rect::new(0.0, 0.0, 12.0, 9.0);
        frame.pixels_scaled(Rect::new(2.0, 2.0, 8.0, 8.0), 2, 2, &rgba, clip);
    });
    let image = renderer.image().unwrap();
    let at = |x: usize, y: usize| image.pixels[y * image.width as usize + x] & 0xff_ffff;
    assert_eq!((at(2, 2), at(5, 5)), (0xff0000, 0xff0000));
    assert_eq!((at(6, 2), at(9, 5)), (0x00ff00, 0x00ff00));
    assert_eq!((at(2, 6), at(5, 8)), (0x0000ff, 0x0000ff));
    assert_eq!(at(9, 8), 0xffffff);
    // 位图之外和裁剪范围之外保持底色。
    assert_eq!((at(1, 2), at(10, 2), at(5, 9)), (0, 0, 0));
}

/// 半透明的棋盘格只绘制裁剪范围内的方格：方格的颜色按其在整个矩形中的行列决定，与矩形超出
/// 裁剪范围的部分无关。
#[test]
fn translucent_checkers_draw_only_the_visible_cells() {
    let (first, second) = (Color::hex(0xff0000), Color::hex(0x0000ff));
    let draw = |rect: Rect| {
        let mut renderer =
            Renderer::offscreen(8.0, 8.0, 1.0, Color::hex(0x000000), None, None).unwrap();
        renderer.draw(|frame| {
            let clip = Rect::new(2.0, 2.0, 4.0, 4.0);
            frame.with_opacity(0.5, |frame| frame.checker(rect, 2.0, (first, second), clip));
        });
        renderer.image().unwrap().pixels.clone()
    };
    // 矩形的左上角在裁剪范围之外 2 格（4 像素）处：(2, 2) 位于第 3 行第 3 列，为 `first`。
    let pixels = draw(Rect::new(-2.0, -2.0, 12.0, 12.0));
    let at = |x: usize, y: usize| pixels[y * 8 + x] & 0xff_ffff;
    // `second` 先铺满整个矩形，`first` 再叠在自己的方格上：只有 `first` 的方格带红色。
    let (red, blue) = (at(2, 2), at(4, 2));
    assert!(red >> 16 > 0, "{red:06x}");
    assert!(blue & 0xff > 0 && blue >> 16 == 0, "{blue:06x}");
    assert_eq!((at(4, 4), at(2, 4)), (red, blue));
    // 裁剪范围之外保持底色。
    assert_eq!((at(1, 2), at(6, 2), at(2, 6)), (0, 0, 0));
    // 矩形向四周延伸到约一亿个方格时画面不变，且立即完成。
    assert_eq!(
        draw(Rect::new(-20_002.0, -20_002.0, 40_012.0, 40_012.0)),
        pixels
    );
}

/// 背景图在窗口背景、声明的底色和之后以这些颜色填充的矩形之下透出，颜色为「图片 × 不透明度 +
/// 当前平台上带微调指令的等宽字体：macOS 与 Linux 取随系统或 CI 安装的字体，Windows 取系统字体；
/// 文件不存在时返回 `None`。
fn hinted_font() -> Option<FontSpec> {
    let path = if cfg!(target_os = "macos") {
        PathBuf::from("/System/Library/Fonts/Supplemental/Andale Mono.ttf")
    } else if cfg!(windows) {
        text::font_path::windows_fonts().join("consola.ttf")
    } else {
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf")
    };
    path.is_file().then_some(FontSpec::Path(path))
}

/// 微调把横画对齐到像素行：部分覆盖的像素减少，文字的宽度不变。
#[test]
fn hinting_sharpens_horizontal_stems_and_keeps_advances() {
    let Some(font) = hinted_font() else {
        return;
    };
    // 返回（文字末尾的横坐标，各像素距全覆盖或无覆盖的差之和）；后者越小，边缘越清晰。
    let draw = |hinting: bool| {
        let black = Color::hex(0x000000);
        let mut renderer = Renderer::offscreen(120.0, 24.0, 1.0, black, Some(&font), None).unwrap();
        // 使用灰度抗锯齿避免 Linux fontconfig 覆盖微调开关或启用亚像素滤波影响边缘统计。
        renderer.set_text_antialias(TextAntialias::Grayscale);
        renderer.set_hinting(hinting);
        let mut end = 0.0;
        renderer.draw(|frame| {
            let (all, white) = (frame.bounds(), Color::hex(0xffffff));
            end = frame.text(FontKind::Mono, 13.0, 4.0, 17.0, "EFHLTZ=_-+", white, all);
        });
        let image = renderer.image().unwrap();
        let ink = |p: &u32| (p & 0xff).min(255 - (p & 0xff));
        (end, image.pixels.iter().map(ink).sum::<u32>())
    };
    let (plain_end, plain) = draw(false);
    let (hinted_end, hinted) = draw(true);
    assert_eq!(hinted_end, plain_end);
    assert!(
        (hinted as f32) < plain as f32 * 0.9,
        "未微调 {plain}，微调 {hinted}"
    );
}

#[test]
fn emoji_are_rasterized_once_whatever_the_pen_position() {
    let mut renderer =
        Renderer::offscreen(200.0, 60.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    // 系统中没有彩色 emoji 字体时不做比较。
    if !renderer.glyphs.borrow_mut().has_emoji_font() {
        return;
    }
    let draw = |renderer: &mut Renderer, text: &str| {
        let before = renderer.glyphs.borrow().cached();
        renderer.draw(|frame| {
            let all = frame.bounds();
            for step in 0..4 {
                let x = 10.0 + 40.0 * step as f32 + 0.25 * step as f32;
                frame.text(FontKind::Ui, 20.0, x, 30.0, text, Color::hex(0x000000), all);
            }
        });
        renderer.glyphs.borrow().cached() - before
    };
    // 字母按 ¼ 像素的档位各有一份位图；emoji 和 emoji 序列按整像素定位，只有一份。
    assert_eq!(draw(&mut renderer, "a"), 4);
    assert_eq!(draw(&mut renderer, "😀"), 1);
    assert_eq!(draw(&mut renderer, "👍\u{1f3fd}"), 1);
}

#[test]
fn fading_and_scaling_snapshots_preserve_glass_alpha() {
    let white = Color::hex(0xffffff);
    let mut renderer = Renderer::offscreen(40.0, 40.0, 1.0, white, None, None).unwrap();
    let card = Rect::new(4.0, 4.0, 32.0, 32.0);
    for scale in [1.0, 0.98] {
        for (fade, alpha) in [(0.0, 194), (0.5, 224), (1.0, 255)] {
            for transformed in [false, true] {
                renderer.draw(|frame| {
                    let shot = frame.snapshot(card);
                    frame.clear_rect(frame.bounds(), white.alpha(0.76));
                    if transformed {
                        frame.blend_snapshot_transformed(
                            &shot,
                            (20.0, 20.0),
                            (1.0, 0.0),
                            scale,
                            4.0,
                            fade,
                            frame.bounds(),
                        );
                    } else {
                        frame.blend_snapshot(&shot, 4.0, fade, scale);
                    }
                });
                let pixels = &renderer.image().unwrap().pixels;
                assert_eq!(pixels[0], 0xc2c2_c2c2);
                assert_eq!(pixels[20 * 40 + 20], alpha * 0x0101_0101);
            }
        }
    }
}

#[test]
fn blend_snapshot_transformed_anchors_pivot_and_respects_clip() {
    let bg = Color::hex(0x101010);
    let accent = Color::hex(0xee3322);
    let outside = Color::hex(0x224488);
    let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, bg, None, None).unwrap();
    let clip = Rect::new(10.0, 5.0, 40.0, 30.0);

    // 在 clip 内以 (24, 18) 为中心画一个 6×6 红色色块并截取快照，随后放大 1.5 倍绕 (24, 18) 叠加。
    renderer.draw(|frame| {
        frame.rect(frame.bounds(), bg);
        frame.rect(Rect::new(21.0, 15.0, 6.0, 6.0), accent);
        let snap = frame.snapshot(clip);
        frame.rect(frame.bounds(), outside);
        frame.rect(clip, bg);
        frame.blend_snapshot_transformed(&snap, (24.0, 18.0), (0.0, 0.0), 1.5, 0.0, 1.0, clip);
    });
    let img = renderer.image().unwrap();
    let at = |x: usize, y: usize| img.pixels[y * img.width as usize + x] & 0x00ff_ffff;
    // 锚点正中心仍为红色，且红块半径按 1.5× 放大到 4.5 像素（24 ± 4 均为红）。
    assert_eq!(at(24, 18), 0xee3322);
    assert_eq!(at(20, 18), 0xee3322);
    assert_eq!(at(27, 18), 0xee3322);
    // clip 之外的像素保持蓝底，绝不溢出。
    assert_eq!(at(4, 18), 0x224488);
    assert_eq!(at(55, 18), 0x224488);
    assert_eq!(at(24, 2), 0x224488);
}

#[test]
fn visual_clusters_cache_hits_promotes_and_invalidates_on_set_fonts() {
    use std::rc::Rc;

    let mut cache = GlyphCache::new(Fonts::load(&[], &[], &[], &[], 400).unwrap());
    let sample = "العربية 09:30";

    // Identical style + text hits cache and shares the same Rc<[Cluster]>.
    let a = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, sample);
    let b = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, sample);
    assert!(Rc::ptr_eq(&a, &b));

    // -0.0 and 0.0 normalize to the same style key.
    let zero_pos = cache.visual_clusters(FontKind::Body, Faux::default(), 0.0, sample);
    let zero_neg = cache.visual_clusters(FontKind::Body, Faux::default(), -0.0, sample);
    assert!(Rc::ptr_eq(&zero_pos, &zero_neg));

    // Distinct size / faux / kind produce separate cached entries.
    let diff_size = cache.visual_clusters(FontKind::Body, Faux::default(), 18.0, sample);
    let diff_bold = cache.visual_clusters(
        FontKind::Body,
        Faux {
            bold: true,
            ..Faux::default()
        },
        16.0,
        sample,
    );
    let diff_kind = cache.visual_clusters(FontKind::Ui, Faux::default(), 16.0, sample);
    assert!(!Rc::ptr_eq(&a, &diff_size));
    assert!(!Rc::ptr_eq(&a, &diff_bold));
    assert!(!Rc::ptr_eq(&a, &diff_kind));

    // Over-limit text bypasses cache without panicking or allocating permanently.
    let long_sample = "ب".repeat(crate::text::glyphs::VISUAL_CLUSTER_MAX_TEXT + 16);
    let long_a = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, &long_sample);
    let long_b = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, &long_sample);
    assert!(!Rc::ptr_eq(&long_a, &long_b));

    // Filling gen0 triggers swap into gen1; querying `a` promotes it back into gen0.
    for i in 0..crate::text::glyphs::VISUAL_CLUSTER_ENTRIES {
        let s = format!("ب{i}");
        let _ = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, &s);
    }
    let promoted = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, sample);
    assert!(Rc::ptr_eq(&a, &promoted));

    // Another full generation evicts unpromoted items from gen1 while keeping `promoted`.
    for i in 0..crate::text::glyphs::VISUAL_CLUSTER_ENTRIES {
        let s = format!("ت{i}");
        let _ = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, &s);
    }
    let still_cached = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, sample);
    assert!(Rc::ptr_eq(&promoted, &still_cached));

    // Replacing fonts invalidates cached visual clusters.
    cache.set_fonts(Fonts::load(&[], &[], &[], &[], 400).unwrap());
    let after_reset = cache.visual_clusters(FontKind::Body, Faux::default(), 16.0, sample);
    assert!(!Rc::ptr_eq(&still_cached, &after_reset));
}

#[cfg(target_os = "macos")]
#[test]
fn text_family_renders_requested_family_and_falls_back_cleanly() {
    let mut r1 = Renderer::offscreen(240.0, 48.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    let mut r2 = Renderer::offscreen(240.0, 48.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    let mut w_mono = 0.0;
    let mut w_prop = 0.0;
    r1.draw(|frame| {
        let clip = frame.bounds();
        w_mono = frame.text_family(
            "Menlo",
            14.0,
            10.0,
            28.0,
            "iiii WWWW 永字",
            Color::hex(0x111111),
            clip,
        );
    });
    r2.draw(|frame| {
        let clip = frame.bounds();
        w_prop = frame.text_family(
            "Helvetica",
            14.0,
            10.0,
            28.0,
            "iiii WWWW 永字",
            Color::hex(0x111111),
            clip,
        );
    });
    assert_ne!(
        r1.image().unwrap().pixels,
        r2.image().unwrap().pixels,
        "Menlo and Helvetica specimens must render distinctly"
    );
    assert!(
        w_mono > w_prop,
        "Menlo fixed advance should exceed Helvetica 'iiii'"
    );

    // Same renderer drawing multiple families at the exact same size must never collide on scaler slots.
    let mut mixed_a =
        Renderer::offscreen(240.0, 48.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    let mut mixed_b =
        Renderer::offscreen(240.0, 48.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    mixed_a.draw(|frame| {
        let clip = frame.bounds();
        frame.text_family(
            "Menlo",
            14.0,
            10.0,
            20.0,
            "Abc 123",
            Color::hex(0x111111),
            clip,
        );
        frame.text_family(
            "Helvetica",
            14.0,
            10.0,
            40.0,
            "Abc 123",
            Color::hex(0x111111),
            clip,
        );
    });
    mixed_b.draw(|frame| {
        let clip = frame.bounds();
        frame.text_family(
            "Helvetica",
            14.0,
            10.0,
            40.0,
            "Abc 123",
            Color::hex(0x111111),
            clip,
        );
    });
    let row_y = 26..48;
    let slice_a = &mixed_a.image().unwrap().pixels[row_y.start * 240..row_y.end * 240];
    let slice_b = &mixed_b.image().unwrap().pixels[row_y.start * 240..row_y.end * 240];
    assert_eq!(
        slice_a, slice_b,
        "previewing Menlo before Helvetica at the same size must not corrupt Helvetica glyphs"
    );
}

#[test]
fn set_zoom_round_trips_without_floating_point_drift() {
    let mut renderer =
        Renderer::offscreen(120.0, 60.0, 1.5, Color::hex(0xffffff), None, None).unwrap();
    let initial = renderer.scale_factor();
    for zoom in [1.1, 1.25, 1.5, 0.85, 1.33, 1.1, 1.0] {
        renderer.set_zoom(zoom);
    }
    assert_eq!(renderer.scale_factor(), initial);
    renderer.set_zoom(f32::NAN);
    assert_eq!(renderer.scale_factor(), initial);
    renderer.set_zoom(-2.0);
    assert_eq!(renderer.scale_factor(), initial);
}

#[test]
fn metrics_on_pixel_grid_aligns_cell_to_whole_physical_pixels() {
    let renderer = Renderer::offscreen(120.0, 60.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    let base = renderer.metrics(FontKind::Mono, 13.0);
    for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let aligned = base.on_pixel_grid(scale);
        let px = aligned.cell * scale;
        assert!(
            (px - px.round()).abs() < 1e-4,
            "scale={scale}: cell*scale={px}"
        );
        assert_eq!(aligned.ascent, base.ascent);
        assert_eq!(aligned.descent, base.descent);
    }
}

#[test]
fn cell_painter_keeps_wide_glyphs_inside_cell_and_preserves_box_drawing() {
    let bg = Color::hex(0xffffff);
    let fg = Color::hex(0x111111);
    let mut renderer = Renderer::offscreen(120.0, 40.0, 1.0, bg, None, None).unwrap();
    let clip = Rect::new(0.0, 0.0, 120.0, 40.0);
    // 用很窄的格子绘制大字号宽字母，确认不会向左/向右溢出相邻单元格。
    let cell = 6.0;
    let x = 24.0;
    renderer.draw(|frame| {
        let mut p = frame.cell_painter(16.0, 26.0, cell, clip);
        p.draw_char(FontKind::Ui, x, 1, 'W', fg);
    });
    let img = renderer.image().unwrap();
    let bg_px = bg.argb();
    for row in 0..img.height as usize {
        for col in 0..24 {
            assert_eq!(
                img.pixels[row * img.width as usize + col],
                bg_px,
                "left overflow at ({col}, {row})"
            );
        }
        for col in 30..img.width as usize {
            assert_eq!(
                img.pixels[row * img.width as usize + col],
                bg_px,
                "right overflow at ({col}, {row})"
            );
        }
    }

    // 制表符即使窄格也不应被缩小，左右边界仍触及相邻格。
    let mut box_r = Renderer::offscreen(120.0, 40.0, 1.0, bg, None, None).unwrap();
    box_r.draw(|frame| {
        let mut p = frame.cell_painter(16.0, 26.0, cell, clip);
        p.draw_char(FontKind::Mono, x, 1, '─', fg);
    });
    let box_img = box_r.image().unwrap();
    let has_ink = (0..box_img.height as usize)
        .any(|row| (24..30).any(|col| box_img.pixels[row * box_img.width as usize + col] != bg_px));
    assert!(has_ink, "box drawing glyph should still draw");
}

#[test]
fn snap_strokes_and_width_align_to_physical_pixels() {
    assert_eq!(snap_stroke_width(1.0, 1.0), 1.0);
    assert_eq!(snap_stroke_width(1.0, 1.5), 1.0 / 1.5);
    assert_eq!(snap_stroke_width(1.0, 1.75), 1.0 / 1.75);
    assert_eq!(snap_stroke_width(1.0, 2.0), 1.0);

    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let width = 1.25;
        let shapes = [
            Stroke::Line(10.3, 12.15, 20.3, 12.15),
            Stroke::Line(15.3, 8.15, 15.3, 18.15),
        ];
        let mut snapped = Vec::new();
        draw::snap::snap_strokes(&shapes, width, scale, &mut snapped);
        assert_eq!(snapped.len(), 2);
        if let Stroke::Line(_, y0, _, y1) = snapped[0] {
            assert!((y0 - y1).abs() < 1e-4);
            let half = width * scale * 0.5;
            let cy = y0 * scale;
            let whole = |v: f32| (v - v.round()).abs() < 1e-3;
            assert!(
                whole(cy - half) || whole(cy + half),
                "scale={scale}: horizontal stem y={cy}, half={half}"
            );
        }
    }
}

#[test]
fn parallel_pending_glyphs_match_single_threaded_output_bit_for_bit() {
    let bg = Color::hex(0x1e1e1e);
    let paint_scene = |frame: &mut Frame<'_>| {
        let clip = frame.bounds();
        frame.rounded(
            Rect::new(20.0, 20.0, 760.0, 560.0),
            Color::hex(0x252526),
            10.0,
        );
        frame.shadow(
            Rect::new(80.0, 80.0, 320.0, 200.0),
            8.0,
            12.0,
            4.0,
            Color::hex(0x000000).alpha(0.35),
            None,
        );
        frame.rounded(
            Rect::new(80.0, 80.0, 320.0, 200.0),
            Color::hex(0x2d2d30),
            8.0,
        );
        for row in 0..18 {
            let y = 105.0 + row as f32 * 22.0;
            frame.text(
                FontKind::Ui,
                14.0,
                96.0,
                y,
                "Plinth render batch 1 并行字形混色验证 ABCabc 123",
                Color::hex(0xe4e4e7),
                clip,
            );
        }
        // 在已入队文字之上叠加矩形和半透明快照恢复，验证 settle/flush 严格保持绘制顺序。
        frame.rect_clipped(
            Rect::new(140.0, 130.0, 180.0, 70.0),
            Color::hex(0x3574f0).alpha(0.65),
            6.0,
            clip,
        );
        let snap = frame.snapshot(Rect::new(80.0, 80.0, 240.0, 140.0));
        frame.restore_tinted(&snap, Color::hex(0x000000).alpha(0.2));
        let cell = frame.metrics(FontKind::Mono, 13.0).cell;
        let mut p = frame.cell_painter(13.0, 520.0, cell, clip);
        for (i, ch) in "fn main() { let 中文 = 42; }".chars().enumerate() {
            let cells = if ch as u32 > 0x2e80 { 2 } else { 1 };
            p.draw_char(
                FontKind::Mono,
                40.0 + i as f32 * cell,
                cells,
                ch,
                Color::hex(0x9cdcfe),
            );
        }
    };

    let mut serial = Renderer::offscreen(800.0, 600.0, 1.5, bg, None, None)
        .unwrap()
        .with_threads(1);
    let mut parallel = Renderer::offscreen(800.0, 600.0, 1.5, bg, None, None)
        .unwrap()
        .with_threads(4);
    serial.draw(paint_scene);
    parallel.draw(paint_scene);
    assert_eq!(
        serial.image().unwrap().pixels,
        parallel.image().unwrap().pixels,
        "parallel glyph queue must produce identical pixels to serial drawing"
    );
}

#[test]
fn partial_damage_matches_full_redraw_across_triple_buffers() {
    let bg = Color::hex(0x1e1e1e);
    let paint_state = |frame: &mut Frame<'_>, step: usize| {
        let clip = frame.bounds();
        frame.rounded(
            Rect::new(10.0, 10.0, 100.0, 50.0),
            Color::hex(0x252526),
            4.0,
        );
        frame.text(
            FontKind::Ui,
            13.0,
            18.0,
            38.0,
            if step.is_multiple_of(2) {
                "Alpha"
            } else {
                "Beta!"
            },
            Color::hex(0xe4e4e7),
            clip,
        );

        let badge = Rect::new(150.0, 20.0, 90.0, 40.0);
        let badge_color = match step {
            1 => Color::hex(0x3574f0),
            2 | 3 => Color::hex(0x2ea043),
            _ => Color::hex(0xd29922),
        };
        frame.rounded(badge, badge_color, 6.0);

        let footer = Rect::new(20.0, 110.0, 220.0, 40.0);
        frame.rect(footer, Color::hex(0x2d2d30));
        if step >= 3 {
            frame.rect(
                Rect::new(30.0, 120.0, 20.0 * step as f32, 16.0),
                Color::hex(0xffffff),
            );
        }
    };

    let mut partial = Renderer::offscreen(280.0, 180.0, 1.0, bg, None, None)
        .unwrap()
        .with_buffers(3);
    let mut reference = Renderer::offscreen(280.0, 180.0, 1.0, bg, None, None).unwrap();

    partial.draw(|frame| paint_state(frame, 0));
    reference.draw(|frame| paint_state(frame, 0));
    assert_eq!(
        partial.image().unwrap().pixels,
        reference.image().unwrap().pixels,
    );

    let damages: [&[Rect]; 5] = [
        &[
            Rect::new(148.0, 18.0, 94.0, 44.0),
            Rect::new(8.0, 8.0, 104.0, 54.0),
        ],
        &[Rect::new(148.0, 18.0, 94.0, 44.0)],
        &[
            Rect::new(18.0, 108.0, 224.0, 44.0),
            Rect::new(8.0, 8.0, 104.0, 54.0),
        ],
        &[
            Rect::new(148.0, 18.0, 94.0, 44.0),
            Rect::new(18.0, 108.0, 224.0, 44.0),
        ],
        &[
            Rect::new(8.0, 8.0, 104.0, 54.0),
            Rect::new(148.0, 18.0, 94.0, 44.0),
        ],
    ];

    for (i, rects) in damages.iter().enumerate() {
        let step = i + 1;
        for &r in *rects {
            partial.damage_next_frame(r);
        }
        partial.draw(|frame| paint_state(frame, step));
        reference.draw(|frame| paint_state(frame, step));
        assert_eq!(
            partial.image().unwrap().pixels,
            reference.image().unwrap().pixels,
            "partial damage mismatch on step {step}"
        );
    }
}

#[test]
fn scroll_next_frame_matches_full_redraw_across_triple_buffers() {
    let bg = Color::hex(0x18181b);
    let scroll_area = Rect::new(20.0, 20.0, 260.0, 220.0);
    let layers = [
        (Rect::new(0.0, 0.0, 320.0, 260.0), bg),
        (scroll_area, Color::hex(0x1e1e1e)),
    ];
    let paint_scrolled = |frame: &mut Frame<'_>, scroll_y: f32| {
        frame.base(&layers);
        let clip = frame.bounds();
        // 滚动区外框线与固定徽章保持不动。
        frame.rect(Rect::new(0.0, 0.0, 320.0, 18.0), Color::hex(0x27272a));
        frame.rect(Rect::new(0.0, 0.0, 18.0, 260.0), Color::hex(0x27272a));
        frame.rect(Rect::new(284.0, 20.0, 20.0, 220.0), Color::hex(0x3f3f46));

        let cell = frame.metrics(FontKind::Mono, 13.0).cell;
        frame.within(scroll_area, |frame| {
            for row in 0..40usize {
                let y = scroll_area.y + 8.0 + row as f32 * 20.0 - scroll_y;
                if y + 20.0 <= scroll_area.y || y >= scroll_area.bottom() {
                    continue;
                }
                let tag = Rect::new(scroll_area.x + 8.0, y + 3.0, 12.0, 14.0);
                let color = if row.is_multiple_of(2) {
                    Color::hex(0x3574f0)
                } else {
                    Color::hex(0xd97706)
                };
                frame.rect_clipped(tag, color, 2.0, scroll_area);
                let mut p = frame.cell_painter(13.0, y + 15.0, cell, scroll_area);
                for (i, ch) in "line_0123456789_abcd".chars().enumerate() {
                    p.draw_char(
                        FontKind::Mono,
                        scroll_area.x + 28.0 + i as f32 * cell,
                        1,
                        ch,
                        Color::hex(0xe4e4e7),
                    );
                }
            }
        });
        let _ = clip;
    };

    let mut blitted = Renderer::offscreen(320.0, 260.0, 1.0, bg, None, None)
        .unwrap()
        .with_buffers(3);
    let mut reference = Renderer::offscreen(320.0, 260.0, 1.0, bg, None, None).unwrap();

    let mut scroll_y = 60.0f32;
    blitted.base_next_frame(&layers);
    blitted.draw(|frame| paint_scrolled(frame, scroll_y));
    reference.draw(|frame| paint_scrolled(frame, scroll_y));
    assert_eq!(
        blitted.image().unwrap().pixels,
        reference.image().unwrap().pixels
    );

    // 涵盖向下、向上，以及非整数物理像素滚动自动回退全区标脏。
    for delta_y in [-24.0f32, -12.0, 16.0, -7.3, 20.0] {
        scroll_y -= delta_y;
        blitted.base_next_frame(&layers);
        blitted.scroll_next_frame(scroll_area, 0.0, delta_y);
        blitted.damage_next_frame(Rect::new(284.0, 20.0, 20.0, 220.0));
        blitted.draw(|frame| paint_scrolled(frame, scroll_y));
        reference.draw(|frame| paint_scrolled(frame, scroll_y));
        assert_eq!(
            blitted.image().unwrap().pixels,
            reference.image().unwrap().pixels,
            "scroll blit mismatch after delta_y={delta_y}"
        );
    }
}

#[test]
fn unchanged_frame_with_empty_damage_is_skipped() {
    let mut renderer = Renderer::offscreen(120.0, 80.0, 1.0, Color::hex(0xffffff), None, None)
        .unwrap()
        .with_buffers(2);
    renderer.draw(|frame| frame.rect(Rect::new(10.0, 10.0, 30.0, 20.0), Color::hex(0x2563eb)));
    let before = renderer.image().unwrap().pixels.clone();

    renderer.damage_next_frame(Rect::new(0.0, 0.0, 0.0, 0.0));
    let mut called = false;
    assert!(renderer.draw(|_| called = true));
    assert!(!called);
    assert_eq!(renderer.image().unwrap().pixels, before);
}

#[test]
fn within_damage_and_cell_painter_skip_off_damage_content() {
    let bg = Color::hex(0x111827);
    let paint_scene =
        |frame: &mut Frame<'_>, off_called: &mut bool, on_called: &mut bool, bounds: Rect| {
            frame.within_damage(Rect::new(100.0, 80.0, 50.0, 20.0), |_| *off_called = true);
            frame.within_damage(Rect::new(10.0, 10.0, 50.0, 20.0), |frame| {
                *on_called = true;
                assert!(frame.intersects_damage(Rect::new(12.0, 12.0, 20.0, 10.0)));
                assert!(!frame.intersects_damage(Rect::new(120.0, 85.0, 10.0, 10.0)));
                assert!(frame.damage_rect().w > 0.0);
            });
            let cell = frame.metrics(FontKind::Mono, 13.0).cell;
            let mut inside = frame.cell_painter(13.0, 24.0, cell, bounds);
            inside.draw_char(FontKind::Mono, 14.0, 1, 'A', Color::hex(0xf9fafb));
            let mut outside = frame.cell_painter(13.0, 96.0, cell, bounds);
            outside.draw_char(FontKind::Mono, 14.0, 1, 'Z', Color::hex(0xf9fafb));
        };

    let mut r = Renderer::offscreen(200.0, 120.0, 1.0, bg, None, None).unwrap();
    r.draw(|_| {});

    r.damage_next_frame(Rect::new(10.0, 10.0, 60.0, 30.0));
    let (mut off_called, mut on_called) = (false, false);
    r.draw(|frame| {
        let bounds = frame.bounds();
        paint_scene(frame, &mut off_called, &mut on_called, bounds);
    });
    assert!(!off_called);
    assert!(on_called);

    // 脏区内的文字像素与整帧绘制完全一致；脏区外（y=96 行）未被修改。
    let mut full = Renderer::offscreen(200.0, 120.0, 1.0, bg, None, None).unwrap();
    let (mut dummy_off, mut dummy_on) = (false, false);
    full.draw(|frame| {
        let bounds = frame.bounds();
        paint_scene(frame, &mut dummy_off, &mut dummy_on, bounds);
    });
    let partial_px = &r.image().unwrap().pixels;
    let full_px = &full.image().unwrap().pixels;
    assert_eq!(
        &partial_px[10 * 200..40 * 200],
        &full_px[10 * 200..40 * 200]
    );
    assert!(partial_px[70 * 200..].iter().all(|&p| p == bg.argb()));
}

#[test]
fn subpixel_antialias_renders_rgb_fringes_and_falls_back_on_transparent() {
    let mut renderer = Renderer::offscreen(200.0, 48.0, 1.0, Color::hex(0xffffff), None, None)
        .expect("系统里有界面字体");
    renderer.set_text_antialias(TextAntialias::Subpixel(SubpixelOrder::Rgb));
    assert_eq!(
        renderer.text_antialias(),
        TextAntialias::Subpixel(SubpixelOrder::Rgb)
    );
    renderer.draw(|frame| {
        let all = frame.bounds();
        frame.text(
            FontKind::Ui,
            14.0,
            10.0,
            28.0,
            "Sharp",
            Color::hex(0x000000),
            all,
        );
    });
    let subpixel = &renderer.image().unwrap().pixels;
    assert!(
        subpixel.iter().any(|&p| ((p >> 16) & 0xff) != (p & 0xff)),
        "LCD subpixel rendering should differ between R and B channels on glyph edges"
    );

    renderer.set_text_antialias(TextAntialias::Grayscale);
    renderer.draw(|frame| {
        let all = frame.bounds();
        frame.text(
            FontKind::Ui,
            14.0,
            10.0,
            28.0,
            "Sharp",
            Color::hex(0x000000),
            all,
        );
    });
    let gray = &renderer.image().unwrap().pixels;
    assert!(
        gray.iter()
            .all(|&p| ((p >> 16) & 0xff) == ((p >> 8) & 0xff) && ((p >> 8) & 0xff) == (p & 0xff))
    );

    renderer.set_text_antialias(TextAntialias::Subpixel(SubpixelOrder::Rgb));
    let transparent = renderer.draw_transparent(200.0, 48.0, |frame| {
        let all = frame.bounds();
        frame.text(
            FontKind::Ui,
            14.0,
            10.0,
            28.0,
            "Sharp",
            Color::hex(0x000000),
            all,
        );
    });
    assert!(transparent.pixels.iter().any(|&p| (p >> 24) > 0));
    assert!(
        transparent
            .pixels
            .iter()
            .all(|&p| ((p >> 16) & 0xff) == ((p >> 8) & 0xff) && ((p >> 8) & 0xff) == (p & 0xff))
    );
}

#[test]
fn desktop_monochrome_antialias_thresholds_coverage() {
    let mut renderer = Renderer::offscreen(200.0, 48.0, 1.0, Color::hex(0xffffff), None, None)
        .expect("系统里有界面字体");
    renderer.set_text_antialias(TextAntialias::System);
    assert!(renderer.set_desktop_text_settings(DesktopTextSettings {
        antialias: Some(DesktopAntialias::None),
        hinting: Some(true),
    }));
    assert!(!renderer.set_desktop_text_settings(DesktopTextSettings {
        antialias: Some(DesktopAntialias::None),
        hinting: Some(true),
    }));
    renderer.draw(|frame| {
        let all = frame.bounds();
        frame.text(
            FontKind::Ui,
            14.0,
            10.0,
            28.0,
            "Sharp",
            Color::hex(0x000000),
            all,
        );
    });
    let px = &renderer.image().unwrap().pixels;
    assert!(px.contains(&0xff00_0000));
    assert!(px.iter().all(|&p| p == 0xffff_ffff || p == 0xff00_0000));
}

#[test]
fn context_sliced_text_in_keeps_consistency_across_split_ranges() {
    let text = "中文“引用”Hello";
    let split = "中文".len();
    let bg = Color::hex(0x1e1e1e);
    let fg = Color::hex(0xe5e7eb);

    let mut whole_r = Renderer::offscreen(300.0, 48.0, 2.0, bg, None, None).unwrap();
    let mut whole_w = 0.0;
    whole_r.draw(|frame| {
        let all = frame.bounds();
        whole_w = frame.text_in(
            FontKind::Ui,
            Faux::default(),
            16.0,
            (8.0, 30.0),
            text,
            0..text.len(),
            fg,
            all,
        );
    });

    let mut split_r = Renderer::offscreen(300.0, 48.0, 2.0, bg, None, None).unwrap();
    split_r.draw(|frame| {
        let all = frame.bounds();
        let m_all = frame.measure_in(FontKind::Ui, Faux::default(), 16.0, text, 0..text.len());
        let m_1 = frame.measure_in(FontKind::Ui, Faux::default(), 16.0, text, 0..split);
        let m_2 = frame.measure_in(FontKind::Ui, Faux::default(), 16.0, text, split..text.len());
        let adv_2: f32 = frame
            .advances_in(FontKind::Ui, Faux::default(), 16.0, text, split..text.len())
            .iter()
            .sum();
        assert!((m_all - (m_1 + m_2)).abs() < 1e-4);
        assert!((m_2 - adv_2).abs() < 1e-4);

        let mid = frame.text_in(
            FontKind::Ui,
            Faux::default(),
            16.0,
            (8.0, 30.0),
            text,
            0..split,
            fg,
            all,
        );
        let end = frame.text_in(
            FontKind::Ui,
            Faux::default(),
            16.0,
            (mid, 30.0),
            text,
            split..text.len(),
            fg,
            all,
        );
        assert!((mid - 8.0 - m_1).abs() < 1e-4);
        assert!((end - whole_w).abs() < 1e-4);
    });

    assert_eq!(
        whole_r.image().unwrap().pixels,
        split_r.image().unwrap().pixels
    );
}

#[test]
fn clear_rect_and_with_translucent_render_grayscale_text_with_premultiplied_alpha() {
    let bg = Color::hex(0x181818);
    let mut renderer = Renderer::offscreen(160.0, 48.0, 1.0, bg, None, None).unwrap();
    renderer.set_text_antialias(TextAntialias::Subpixel(SubpixelOrder::Rgb));
    let tint = Color::hex(0x202020).alpha(0.15);
    renderer.draw(|frame| {
        let half = Rect::new(0.0, 0.0, 80.0, 48.0);
        frame.clear_rect(half, tint);
        frame.with_translucent(|frame| {
            frame.text(
                FontKind::Ui,
                16.0,
                8.0,
                30.0,
                "Sidebar",
                Color::hex(0xffffff),
                half,
            );
        });
        // Opaque subpixel rendering resumes outside `with_translucent`.
        frame.text(
            FontKind::Ui,
            16.0,
            88.0,
            30.0,
            "Editor",
            Color::hex(0xffffff),
            Rect::new(80.0, 0.0, 80.0, 48.0),
        );
    });
    let image = renderer.image().unwrap();
    let (w, h) = (image.width as usize, image.height as usize);
    let mut saw_translucent = false;
    let mut saw_text_alpha_rise = false;
    let base_alpha = (tint.a * 255.0).round() as u32;
    for y in 0..h {
        for x in 0..80 {
            let p = image.pixels[y * w + x];
            let (a, r, g, b) = (
                (p >> 24) & 0xff,
                (p >> 16) & 0xff,
                (p >> 8) & 0xff,
                p & 0xff,
            );
            assert!(
                r <= a && g <= a && b <= a,
                "non-premultiplied pixel {p:08x}"
            );
            assert_eq!(r, g, "subpixel fringe on translucent background {p:08x}");
            assert_eq!(g, b, "subpixel fringe on translucent background {p:08x}");
            if a < 0xff {
                saw_translucent = true;
            }
            if a > base_alpha + 20 {
                saw_text_alpha_rise = true;
            }
        }
        for x in 80..w {
            let p = image.pixels[y * w + x];
            assert_eq!(p >> 24, 0xff);
        }
    }
    assert!(saw_translucent);
    assert!(saw_text_alpha_rise);
}

#[test]
fn scaled_region_respects_parent_clip_and_restores_frame_coordinates() {
    let bg = Color::hex(0xffffff);
    let ink = Color::hex(0x123456);
    let mut renderer = Renderer::offscreen(80., 60., 2., bg, None, None).unwrap();
    renderer.draw(|frame| {
        let bounds = frame.bounds();
        frame.within(Rect::new(30., 0., 50., 60.), |frame| {
            frame.within_scaled(Rect::new(20., 10., 40., 20.), 0.5, |frame, area| {
                assert_eq!(frame.scale(), 1.);
                assert_eq!(area, Rect::new(40., 20., 80., 40.));
                frame.rect(frame.bounds(), ink);
            });
            assert_eq!(frame.scale(), 2.);
            assert_eq!(frame.bounds(), bounds);
            frame.rect(Rect::new(58., 40., 10., 10.), ink);
        });
    });
    let result = renderer.image().unwrap().pixels.clone();
    renderer.draw(|frame| {
        frame.rect(Rect::new(30., 10., 30., 20.), ink);
        frame.rect(Rect::new(58., 40., 10., 10.), ink);
    });
    assert_eq!(result, renderer.image().unwrap().pixels);
}

#[test]
fn gamma_for_dark_background_lifts_midtone_and_preserves_endpoints() {
    let light = gamma_for(Color::hex(0xffffff));
    for (i, &v) in light.iter().enumerate() {
        assert_eq!(v, i as u8);
    }

    let dark = gamma_for(Color::hex(0x1e1e1e));
    assert_eq!(dark[0], 0);
    assert_eq!(dark[255], 255);
    assert!((160..=175).contains(&dark[128]), "dark[128]={}", dark[128]);
    for w in dark.windows(2) {
        assert!(w[0] <= w[1], "non-monotonic gamma LUT: {} > {}", w[0], w[1]);
    }
}
