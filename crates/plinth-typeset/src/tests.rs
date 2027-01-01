//! 排版的测试：折行、标题、表格、任务列表、代码块和链接排出的项。

use super::*;

/// 正文颜色。
const TEXT: Color = Color::hex(0x202020);
/// 语法标记的颜色：与正文不同，用于确认代码已着色。
const TOKEN: Color = Color::hex(0x0000ff);

/// 以宽 `width`（逻辑像素）、正文字号 16 排版 `markdown`，返回各顶层块排出的内容和高度。
pub(super) fn lay(markdown: &str, width: f32) -> Vec<(Out, f32)> {
    let parsed = plinth_markdown::parse(markdown);
    let mut laid = Vec::new();
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for block in &parsed.blocks {
            let mut out = Out::default();
            let flow = cx.block(block, 0.0, 0.0, width, env, &mut out);
            laid.push((out, flow.height));
        }
    });
    laid
}

#[test]
fn shed_prose_matches_full_layout_after_wrapping() {
    draw_typeset(&(), 0.5, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        cx.first_line_indent = 2.;
        for source in [
            "一二三四五六七八九十，汉字与office组合123".repeat(13),
            "（正文）「问答」！？段末标点。".repeat(12),
            "office AV To   横排 test".repeat(9),
            "正文排版，office 123（中英文）   混排。".repeat(15),
            "中文，混排（test） 123 👩‍💻。".repeat(12),
            "abc   xyz\tמילים 123 café".repeat(5),
        ] {
            let parsed = plinth_markdown::parse(&source);
            let [Block::Paragraph(inline)] = parsed.blocks.as_slice() else {
                panic!("expected prose")
            };
            for (width, spacing) in [(58., 0.), (250., 0.5), (1000., 0.)] {
                cx.letter_spacing = spacing;
                let shed = cx.layout_shed_paragraph(inline, width, env).unwrap();
                let full = cx.layout_block_with_options(
                    &parsed.blocks[0],
                    width,
                    env,
                    None,
                    BlockLayoutOptions::default(),
                );
                assert!(shed.is_shed());
                assert_eq!(shed.height, full.height);
                assert_eq!(shed.chars, full.chars);
                assert_eq!(shed.text(), full.text());
            }
        }
        for source in [
            "a **bold** word",
            "see [link](page.md)",
            "![image](a.png)",
            "first  \nnext",
        ] {
            let parsed = plinth_markdown::parse(source);
            let [Block::Paragraph(inline)] = parsed.blocks.as_slice() else {
                panic!("expected paragraph")
            };
            assert!(cx.layout_shed_paragraph(inline, 80., env).is_none());
        }
    });
}

#[test]
fn mixed_direction_spans_keep_logical_text_and_use_visual_coordinates() {
    let text = "עברית 09:30 (AB-204) פתוח";
    let out = lay(text, 500.0);
    let spans: Vec<_> = out[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                x,
                text,
                span: Some(span),
                ..
            } => Some((*x, text, span)),
            _ => None,
        })
        .collect();
    assert_eq!(
        spans
            .iter()
            .map(|(_, text, _)| text.as_ref())
            .collect::<String>(),
        text
    );
    let (first_x, _, first) = spans[0];
    let (latin_x, _, latin) = spans
        .iter()
        .find(|(_, text, _)| text.contains("AB-204"))
        .unwrap();
    assert!(first.rtl && !latin.rtl);
    assert!(first.x_at(0) > first.x_at(first.advances.len()));
    assert!(latin.x_at(0) < latin.x_at(latin.advances.len()));
    assert!(*latin_x < first_x);
}

#[test]
fn narrow_lines_keep_nonbreaking_spaces_and_combining_sequences_together() {
    let out = lay("9 h 30 é!", 15.0);
    let text: Vec<_> = out[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                text,
                span: Some(_),
                ..
            } => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    assert!(text.first().is_some_and(|text| text.starts_with("9 h 3")));
    assert!(text.iter().any(|text| text.contains("é")));
}

pub(super) fn draw_typeset(
    images: &dyn ImageMetrics,
    letter_spacing: f32,
    style: &plinth_theme::TypesetStyle,
    draw: impl FnOnce(&mut Cx<'_, '_>, Env),
) {
    let font_system = plinth_render::FontSystem::new(plinth_render::FontSet::default(), 0).unwrap();
    let mut fonts = font_system.measurer();
    let toggled = HashSet::new();
    let mut memo = Memo::default();
    let image_path = |url: &str| Some(PathBuf::from(url));
    let accent = Color::hex(0x3574f0);
    let mut cx = Cx {
        style,
        fonts: &mut fonts,
        base: 16.0,
        line_height: BODY_LINE,
        paragraph_gap: PARAGRAPH_GAP,
        first_line_indent: 0.0,
        text_direction: TextDirection::Auto,
        letter_spacing,
        body_weight: None,
        token: &|_| TOKEN,
        token_style: None,
        surface: Color::hex(0xffffff),
        accent,
        colors: Colors::new(TEXT, Color::hex(0x808080), accent, false),
        dark: false,
        images,
        image_path: &image_path,
        missing_image: None,
        wanted: Vec::new(),
        memo: &mut memo,
        toggled: &toggled,
        text: String::new(),
        chars: 0,
        raw: None,
        drawer: None,
        in_property_panel: false,
        cell: None,
        preedit: false,
        line_numbers: false,
        code_tab_width: 4,
        tall: f32::INFINITY,
        horizontal_scroll: true,
        repeat: 0,
        table_widths: None,
        base_embeds: None,
        toggles: HashMap::new(),
        mermaid_toggle_override: None,
    };
    draw(
        &mut cx,
        Env {
            color: TEXT,
            depth: 0,
            strike: false,
            allow_first_line_indent: true,
            in_list: false,
        },
    );
}

/// 返回 `out` 中文字项的（基线，字号，颜色，文字）。
fn texts(out: &Out) -> Vec<(f32, f32, Color, String)> {
    out.items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                baseline,
                size,
                color,
                text,
                ..
            } => Some((*baseline, *size, *color, text.to_string())),
            _ => None,
        })
        .collect()
}

#[test]
fn emoji_sequences_are_laid_out_as_one_piece() {
    let spans = |out: &Out| -> Vec<(String, Vec<f32>)> {
        out.items
            .iter()
            .filter_map(|item| match item {
                Item::Text { text, span, .. } => {
                    Some((text.to_string(), span.as_ref()?.advances.to_vec()))
                }
                _ => None,
            })
            .collect()
    };
    let family = "👨\u{200d}👩\u{200d}👧";
    for (markdown, unit) in [
        (format!("a {family} b"), family),
        ("a 👍\u{1f3fd} b".to_owned(), "👍\u{1f3fd}"),
        ("a ⚠\u{fe0f} b".to_owned(), "⚠\u{fe0f}"),
        (format!("```\na {family} b\n```"), family),
    ] {
        let laid = lay(&markdown, 600.0);
        let found = spans(&laid[0].0);
        let (text, advances) = found.iter().find(|(text, _)| text.contains(unit)).unwrap();
        assert_eq!(advances.len(), text.chars().count(), "{markdown:?}");
        // 序列的宽度记在第一个字符上，其余字符为 0；没有 emoji 字体时各字符仍有自己的宽度，
        // 不做比较。
        let at = text[..text.find(unit).unwrap()].chars().count();
        let members = &advances[at + 1..at + unit.chars().count()];
        if members.iter().all(|&w| w == 0.0) {
            assert!(advances[at] > 0.0, "{markdown:?}");
        }
    }
    // 很窄时在序列前后折行，序列中间不折：每一行的文字要么含整个序列，要么不含其中的字符。
    let laid = lay(&format!("word {family} word {family} word"), 40.0);
    for (_, _, _, text) in texts(&laid[0].0) {
        let inside = text.chars().filter(|c| family.contains(*c)).count();
        assert!(inside % family.chars().count() == 0, "{text:?}");
    }
}

fn ready_image(width: u32, height: u32) -> ImageStatus {
    ImageStatus::Ready {
        width,
        height,
        density: 1,
    }
}

#[test]
fn large_image_table_can_patch_an_edited_text_cell() {
    let mut markdown =
        "| Note | Image |\n|---|---|\n| A much wider note | ![icon](icon.png) |\n".to_owned();
    markdown.push_str(&"| old | |\n".repeat(100));
    let parsed = plinth_markdown::parse(&markdown);
    let block = &parsed.blocks[0];
    let images = HashMap::from([(PathBuf::from("icon.png"), ready_image(32, 32))]);
    let word_start = markdown.find("| old |").unwrap() + 2;
    let original_len = markdown.len();
    let original = Raw::new(
        Arc::from(markdown.as_str()),
        0..original_len,
        original_len,
        word_start + 2,
        false,
        None,
    );
    markdown.replace_range(word_start..word_start + 3, "new");
    let reparsed = plinth_markdown::parse(&markdown);
    let changed_image = markdown.replacen("icon.png", "mark.png", 1);
    let reparsed_image = plinth_markdown::parse(&changed_image);
    let edited = Raw::new(
        markdown.into(),
        0..original_len,
        original_len,
        word_start + 2,
        false,
        None,
    );
    draw_typeset(
        &images,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        |cx, env| {
            let mut laid = cx.layout_block(block, 340.0, env, Some(&original));
            assert!(cx.patch_block(&mut laid, block, true, 340.0, env, Some(&edited)));
            assert!(laid.text.contains("new"));
            assert!(cx.patch_block(
                &mut laid,
                &reparsed.blocks[0],
                false,
                340.0,
                env,
                Some(&edited),
            ));
            let changed_image = Raw::new(
                changed_image.into(),
                0..original_len,
                original_len,
                word_start + 2,
                false,
                None,
            );
            assert!(!cx.patch_block(
                &mut laid,
                &reparsed_image.blocks[0],
                false,
                340.0,
                env,
                Some(&changed_image),
            ));
        },
    );
}

#[test]
fn yaml_frontmatter_does_not_panic_across_font_sizes_and_widths() {
    let markdown = concat!(
        "---\n",
        "title: Note\n",
        "meta:\n",
        "  author: Alice\n",
        "  draft: true\n",
        "items:\n",
        "  - name: a\n",
        "    count: 1\n",
        "---\n\n",
        "Body paragraph.\n",
    );
    let parsed = plinth_markdown::parse(markdown);
    for base in [10.0_f32, 12.0, 14.0, 16.0, 24.0, 36.0] {
        let style = plinth_theme::TypesetStyle {
            font_size: Some(base),
            ..Default::default()
        };
        for width in [260.0_f32, 640.0, 1280.0] {
            let mut total_h = 0.0_f32;
            draw_typeset(&(), 0.0, &style, |cx, env| {
                for block in &parsed.blocks {
                    let mut out = Out::default();
                    let flow = cx.block(block, 0.0, total_h, width, env, &mut out);
                    total_h += flow.height;
                }
            });
            assert!(
                total_h > 0.0,
                "expected positive height for base={base}, width={width}"
            );
        }
    }
}

#[test]
fn heading_top_margins_graduate_by_level_and_respect_theme_override() {
    let base = 16.0;
    let gap = 0.75;
    let defaults = [
        (1, 2.35_f32),
        (2, 2.10),
        (3, 1.75),
        (4, 1.40),
        (5, 1.25),
        (6, 1.25),
    ];
    for (level, mult) in defaults {
        let block = Block::Heading(level, Inline::default());
        let (top, bottom) = margins_with(&block, base, gap, false);
        assert!((top - base * mult).abs() < 0.01, "level={level}");
        assert!((bottom - base * gap).abs() < 0.01, "level={level}");
    }

    let mut custom = plinth_theme::TypesetStyle::BUILTIN;
    custom.headings[0].margin_top = Some(2.6);
    let h1 = Block::Heading(1, Inline::default());
    let (top, _) = themed_margins(&h1, base, gap, false, &custom);
    assert!((top - base * 2.6).abs() < 0.01);
}

#[test]
fn first_line_indent_applies_only_to_top_level_prose_paragraphs() {
    let markdown = concat!(
        "# 标题文本\n\n",
        "第一行正文内容应当缩进两个字符宽度并在折行后回到左边界。\n\n",
        "> 引用段落不应当首行缩进。\n\n",
        "- 列表段落不应当首行缩进。\n\n",
        "| 列一 | 列二 |\n| --- | --- |\n| 单元格 | 内容 |\n\n",
        "```rust\nlet code = 1;\n```\n\n",
        "$$\na + b\n$$\n\n",
        "![图片](pic.png)\n\n",
        "脚注正文引用[^1]\n\n",
        "[^1]: 脚注说明段落不应当缩进。\n",
    );
    let parsed = plinth_markdown::parse(markdown);
    let mut images = HashMap::new();
    images.insert(
        PathBuf::from("pic.png"),
        ImageStatus::Ready {
            width: 120,
            height: 60,
            density: 1,
        },
    );
    let mut para_text_xs = Vec::new();
    let mut non_para_xs = Vec::new();
    draw_typeset(
        &images,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        |cx, env| {
            cx.first_line_indent = 2.0;
            let base_indent = cx.base * 2.0;
            for (idx, block) in parsed.blocks.iter().enumerate() {
                let mut out = Out::default();
                let _ = cx.block(block, 0.0, 0.0, 220.0, env, &mut out);
                let xs: Vec<f32> = out
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Text { x, text, .. } if !text.is_empty() => Some(*x),
                        _ => None,
                    })
                    .collect();
                match block {
                    Block::Paragraph(inline) if !inline.text.contains('\u{FFFC}') => {
                        para_text_xs.push((idx, xs));
                    }
                    _ => non_para_xs.push((idx, xs)),
                }
            }
            let live_line = "实时编辑正文段落首行也应当保持缩进并在折行后对齐左边。";
            let live_doc = plinth_markdown::parse(live_line);
            let live_raw = Raw::new(
                Arc::from(live_line),
                0..live_line.len(),
                live_line.len(),
                0,
                true,
                None,
            );
            let laid_live = cx.layout_block(&live_doc.blocks[0], 220.0, env, Some(&live_raw));
            let live_xs: Vec<f32> = laid_live
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Text { x, text, .. } if !text.is_empty() => Some(*x),
                    _ => None,
                })
                .collect();
            assert!(live_xs.len() >= 2, "{live_xs:?}");
            assert!((live_xs[0] - base_indent).abs() < 0.01, "{live_xs:?}");
            assert!(live_xs[1].abs() < 0.01, "{live_xs:?}");
        },
    );

    assert_eq!(para_text_xs.len(), 2, "{para_text_xs:?}");
    let first_para_xs = &para_text_xs[0].1;
    assert!(first_para_xs.len() >= 2, "{first_para_xs:?}");
    assert!((first_para_xs[0] - 32.0).abs() < 0.01, "{first_para_xs:?}");
    assert!(first_para_xs[1].abs() < 0.01, "{first_para_xs:?}");
    assert!((para_text_xs[1].1[0] - 32.0).abs() < 0.01);

    for (idx, xs) in non_para_xs {
        if let Some(&min_x) = xs.first() {
            assert!(
                (min_x - 32.0).abs() > 1.0,
                "block {idx} unexpectedly indented to 32px: {xs:?}"
            );
        }
    }
}

#[test]
fn text_direction_rtl_and_ltr_control_alignment_indent_and_block_mirroring() {
    let md = concat!(
        "# Heading\n\n",
        "Latin text inside RTL document.\n\n",
        "> Quoted text.\n\n",
        "- Bullet item\n\n",
        "Separator paragraph.\n\n",
        "- [x] Task item\n",
    );
    let parsed = plinth_markdown::parse(md);
    let images = HashMap::new();
    let width = 480.0_f32;
    draw_typeset(
        &images,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        |cx, env| {
            cx.text_direction = TextDirection::Rtl;
            cx.first_line_indent = 0.0;

            let first_text_x = |out: &Out| {
                out.items
                    .iter()
                    .find_map(|i| match i {
                        Item::Text { x, text, .. } if text.contains("Latin") => Some(*x),
                        _ => None,
                    })
                    .unwrap()
            };

            let mut p_plain = Out::default();
            let _ = cx.block(&parsed.blocks[1], 0.0, 0.0, width, env, &mut p_plain);
            let p_x_plain = first_text_x(&p_plain);

            cx.first_line_indent = 2.0;
            let mut p_out = Out::default();
            let _ = cx.block(&parsed.blocks[1], 0.0, 0.0, width, env, &mut p_out);
            let p_x_indented = first_text_x(&p_out);

            assert!(
                p_x_plain > 100.0,
                "RTL paragraph should align near right edge: p_x_plain={p_x_plain}"
            );
            assert!(
                ((p_x_plain - p_x_indented) - cx.base * 2.0).abs() < 1.0,
                "RTL first-line indent should shift 2em left from right edge: plain={p_x_plain}, indented={p_x_indented}, base={}",
                cx.base
            );
            assert!(
                p_x_indented > 0.0 && p_x_indented < width - cx.base * 2.0,
                "RTL indented paragraph should stay in bounds: p_x_indented={p_x_indented}"
            );

            let mut q_out = Out::default();
            let _ = cx.block(&parsed.blocks[2], 0.0, 0.0, width, env, &mut q_out);
            let q_bar_x = q_out
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Fill { rect, .. } if rect.w <= 10.0 => Some(rect.x + rect.w),
                    _ => None,
                })
                .unwrap();
            assert!(
                (q_bar_x - width).abs() < 0.5,
                "RTL quote bar should sit on right edge: q_bar_x={q_bar_x}"
            );

            let mut l_out = Out::default();
            let _ = cx.block(&parsed.blocks[3], 0.0, 0.0, width, env, &mut l_out);
            let bullet_x = l_out
                .items
                .iter()
                .find_map(|i| match i.unwrapped() {
                    Item::Fill { rect, .. } => Some(rect.x),
                    _ => None,
                })
                .unwrap();
            assert!(
                bullet_x > width - cx.base * 2.0,
                "RTL list bullet should mirror into right gutter: bullet_x={bullet_x}"
            );

            let mut t_out = Out::default();
            let _ = cx.block(&parsed.blocks[5], 0.0, 0.0, width, env, &mut t_out);
            let check_x = t_out
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Check { rect, .. } => Some(rect.x),
                    _ => None,
                })
                .unwrap();
            assert!(
                check_x > width - cx.base * 2.0,
                "RTL task checkbox should mirror into right gutter: check_x={check_x}"
            );

            // Forced LTR overrides Arabic-leading paragraph to align on the left edge.
            cx.text_direction = TextDirection::Ltr;
            cx.first_line_indent = 0.0;
            let arabic = plinth_markdown::parse("مرحبا بالعالم");
            let mut ar_out = Out::default();
            let _ = cx.block(&arabic.blocks[0], 0.0, 0.0, width, env, &mut ar_out);
            let ar_x = ar_out
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Text { x, text, .. } if !text.is_empty() => Some(*x),
                    _ => None,
                })
                .unwrap();
            assert!(
                ar_x < 1.0,
                "LTR override should keep Arabic-leading text left-aligned: ar_x={ar_x}"
            );
        },
    );
}

#[test]
fn table_inline_code_wrap_does_not_leave_orphan_background_strip() {
    let md = "\
| 语法 | 示例 | 说明 |
| :--- | :--- | :--- |
| 折叠块（Details） | `<details><summary>点击展开</summary>内容</details>` | 支持折叠详情 |
| 行前带字 | 示例 `<details><summary>折叠块标题</summary></details>` | 不留孤立灰条 |
| 前导空格 | 示例 `  <details><summary>前导空格折行</summary></details>` | 不切出空白行 |
";
    let code_bg = Colors::new(TEXT, Color::hex(0x808080), Color::hex(0x3574f0), false).code_inline;

    for width in (220..=720).step_by(20) {
        let blocks = lay(md, width as f32);
        let out = &blocks[0].0;
        let code_fills: Vec<_> = out
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Fill {
                    rect,
                    color,
                    radius,
                } if *color == code_bg && *radius > 0.0 && rect.h > 4.0 => Some(*rect),
                _ => None,
            })
            .collect();
        assert!(
            !code_fills.is_empty(),
            "expected inline code backgrounds at width={width}"
        );

        let text_items: Vec<_> = out
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text {
                    x,
                    baseline,
                    text,
                    size,
                    ..
                } if !text.trim().is_empty() => Some((*x, *baseline, *size, text.as_ref())),
                _ => None,
            })
            .collect();

        for fill in code_fills {
            let has_code_text = text_items.iter().any(|&(tx, baseline, size, _)| {
                let vertically_inside = baseline >= fill.y && baseline - size <= fill.bottom();
                let horizontally_inside = tx >= fill.x - 1.0 && tx < fill.right() - 1.0;
                vertically_inside && horizontally_inside
            });
            assert!(
                has_code_text,
                "orphan inline code background strip without text at width={width}: fill={fill:?}"
            );
        }
    }

    // 带前导空格的行内代码在窄容器折行时，不应在正文与代码之间切出一条空白行。
    let blocks = lay("示例 `  super_long_identifier_without_spaces`", 140.0);
    let mut baselines: Vec<f32> = blocks[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text { baseline, text, .. } if !text.trim().is_empty() => Some(*baseline),
            _ => None,
        })
        .collect();
    baselines.sort_by(f32::total_cmp);
    baselines.dedup_by(|a, b| (*a - *b).abs() <= 1.0);
    assert!(
        baselines.len() >= 2,
        "expected wrapped lines for narrow leading-space code"
    );
    let step = baselines[1] - baselines[0];
    for pair in baselines.windows(2) {
        let gap = pair[1] - pair[0];
        assert!(
            gap <= step * 1.5,
            "unexpected blank line gap={gap} (step={step}) in baselines={baselines:?}"
        );
    }
}

#[test]
fn cjk_punctuation_after_inline_code_and_math_never_starts_a_line() {
    let samples = [
        (
            "Windows 安装包支持 `.msi`、便携版（`.zip`）。另外支持 $x$、以及 $\\alpha + \\beta + \\gamma$、和参考（`.msi`）说明。",
            false,
        ),
        (
            "| 平台 | 产物 |\n| :--- | :--- |\n| Windows | `.msi`、便携版（`.zip`）。 |\n",
            true,
        ),
    ];
    let forbidden_start = ['、', '。', '，', '）', '」', '；', '：', '！', '？'];
    let forbidden_end = ['（', '「', '【', '《'];

    for (md, is_table) in samples {
        for width in (96..=440).step_by(8) {
            let blocks = lay(md, width as f32);
            let out = &blocks[0].0;
            type TextSpan<'a> = (f32, f32, &'a str);
            let mut by_line: Vec<(i32, Vec<TextSpan<'_>>)> = Vec::new();
            for item in &out.items {
                if let Item::Text {
                    x,
                    baseline,
                    text,
                    span,
                    ..
                } = item
                    && !text.is_empty()
                {
                    let advance = span
                        .as_ref()
                        .map_or(0.0, |s| s.advances.iter().sum::<f32>());
                    let key = (baseline * 2.0).round() as i32;
                    if let Some((_, spans)) =
                        by_line.iter_mut().find(|(k, _)| (*k - key).abs() <= 2)
                    {
                        spans.push((*x, *x + advance, text.as_ref()));
                    } else {
                        by_line.push((key, vec![(*x, *x + advance, text.as_ref())]));
                    }
                }
            }
            for (_, mut spans) in by_line {
                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut chunks: Vec<String> = Vec::new();
                let mut prev_right: Option<f32> = None;
                for (x, right, s) in spans {
                    // 仅表格按单元格间距拆分同行多列；段落整行拼为一条，避免宽公式无 span 宽度时误拆。
                    let new_chunk = chunks.is_empty()
                        || (is_table && prev_right.is_some_and(|pr| x - pr > 20.0));
                    if new_chunk {
                        chunks.push(s.to_owned());
                    } else if let Some(last) = chunks.last_mut() {
                        last.push_str(s);
                    }
                    prev_right = Some(right);
                }
                for line in chunks {
                    let trimmed = line.trim();
                    if let Some(first) = trimmed.chars().next() {
                        assert!(
                            !forbidden_start.contains(&first),
                            "line starts with forbidden CJK punctuation '{first}' at width={width}: line={trimmed:?} (md={md:?})"
                        );
                    }
                    if let Some(last) = trimmed.chars().last() {
                        assert!(
                            !forbidden_end.contains(&last),
                            "line ends with forbidden CJK opening punctuation '{last}' at width={width}: line={trimmed:?} (md={md:?})"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn mixed_title_and_body_keep_the_last_caret_inside_the_column() {
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for md in [
            "# 数字花园 · FLO.W × Plinth 人机共驾规范（AGENTS.md）",
            "请查看编辑规范（AGENTS.md）",
        ] {
            let doc = plinth_markdown::parse(md);
            let block = &doc.blocks[0];
            let wide = cx.layout_block(block, 1600.0, env, None);
            let full = wide.lines()[0].right - wide.lines()[0].left;
            let width = full - 1.0;
            let tight = cx.layout_block(block, width, env, None);
            assert_eq!(tight.text(), wide.text());
            assert!(cx.layout_block(block, full - 12.0, env, None).lines().len() > 1);
            fn last_span(laid: &LaidBlock) -> (&str, &Span, FontKind, Faux, f32) {
                laid.items()
                    .iter()
                    .find_map(|item| match item {
                        Item::Text {
                            text,
                            span: Some(span),
                            font,
                            faux,
                            size,
                            ..
                        } if text.ends_with('）') => {
                            Some((text.as_ref(), span, *font, *faux, *size))
                        }
                        _ => None,
                    })
                    .unwrap()
            }
            let (_, original, font, faux, size) = last_span(&wide);
            // 有全角字形且右空白充足时必须放得下。无对应字体的平台仍验证换行后的落点。
            if let Some((_, right)) = cx.fonts.glyph_ink_x_em(font, faux, '）')
                && right < 0.65
                && *original.advances.last().unwrap() >= 0.9 * size
            {
                assert_eq!(tight.lines().len(), 1);
            }
            let (text, span, ..) = last_span(&tight);
            let end = text.chars().count();
            assert_eq!(span.source_of(text, end), Some(md.len()));
            let caret = span.cluster_x_at(text, end);
            assert_eq!(span.cluster_at_x(text, caret), end);
            assert_eq!(span.visual_range(end - 1, end).1, caret);
            assert!(caret <= width + 0.01);
            if tight.lines().len() == 1 {
                assert!((caret - width).abs() < 0.01);
                assert_eq!(&original.advances[..end - 1], &span.advances[..end - 1]);
            }
        }
    });
}

#[test]
fn natural_wrapping_preserves_source_positions_and_wraps_the_same_when_focused() {
    let text = "aaaaaaa aa aaaa aaaaaa";
    let doc = plinth_markdown::parse(text);
    let raw = Raw::new(Arc::from(text), 0..text.len(), 4, 0, true, None);
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let measure = plinth_markdown::parse("aaaaaaa aa");
        let Block::Paragraph(line) = &measure.blocks[0] else {
            unreachable!()
        };
        let width = cx.measure(line, cx.body_para(env)).1;
        for live in [None, Some(&raw)] {
            let laid = cx.layout_block(&doc.blocks[0], width, env, live);
            // 每段末尾有一个段落分隔符，软折行不应添加分隔符。
            assert_eq!(laid.text(), format!("{text}\n"));
            let rows: Vec<_> = laid
                .items()
                .iter()
                .filter_map(|item| match item {
                    Item::Text {
                        text,
                        span: Some(span),
                        ..
                    } => Some((text.as_ref(), span.source)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                rows,
                [
                    ("aaaaaaa aa ", Some(0)),
                    ("aaaa ", Some(11)),
                    ("aaaaaa", Some(16))
                ]
            );
        }
    });
}

#[test]
fn mermaid_preview_matrix_renders_all_examples() {
    let mut n = 0;
    for text in [
        include_str!("../testdata/mermaid-all-diagrams.md"),
        include_str!("../testdata/mermaid-variants.md"),
    ] {
        for block in text.split("```mermaid\n").skip(1) {
            let src = block.split_once("```").unwrap().0;
            assert!(is_supported_mermaid(src), "{src}");
            let laid = lay(&format!("```mermaid\n{src}```\n"), 720.);
            let (out, h) = &laid[0];
            assert!(
                h.is_finite()
                    && *h > 0.
                    && out
                        .source_targets
                        .iter()
                        .any(|t| t.kind == SourceBlockKind::Mermaid),
                "{src}"
            );
            n += 1;
        }
    }
    assert_eq!(n, 54);
}

#[test]
fn markdown_interaction_diagrams_render_at_two_widths() {
    use plinth_markdown::mermaid::{self, Diagram};
    let source = include_str!("../../../docs/zh-CN/markdown-interactions.md").replace("\r\n", "\n");
    let mut count = 0;
    for block in source.split("```mermaid\n").skip(1) {
        let body = block.split_once("```").unwrap().0;
        let Some(Diagram::Flow(flow)) = mermaid::parse(body) else {
            panic!("Unrecognized interaction diagram\n{body}");
        };
        assert_eq!(flow.edges.len(), body.matches("-->").count(), "{body}");
        assert!(flow.nodes.len() >= 2 && !flow.edges.is_empty(), "{body}");
        for width in [420., 720.] {
            let laid = lay(&format!("```mermaid\n{body}```\n"), width);
            let (out, h) = &laid[0];
            assert!(h.is_finite() && *h > 0., "{body}");
            assert!(
                out.source_targets
                    .iter()
                    .any(|t| t.kind == SourceBlockKind::Mermaid),
                "{body}"
            );
            let labels: String = text_rects(&out.items).iter().map(|(s, _)| *s).collect();
            for node in &flow.nodes {
                assert!(
                    labels.contains(&node.label),
                    "missing {} at {width} in {body}\n{labels}",
                    node.label
                );
            }
        }
        count += 1;
    }
    assert!(count > 0);
}

#[test]
fn mermaid_edges_to_subgraphs_never_produce_duplicate_nodes() {
    let source = "```mermaid\nflowchart LR\nStart --> Cache\nsubgraph Cache[缓存]\ndirection TB\nA --> B\nend\nB --> End\n```\n";
    let laid = lay(source, 800.);
    let labels = laid[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                text, x, baseline, ..
            } => Some((text.as_ref(), (*x, *baseline))),
            _ => None,
        })
        .collect::<std::collections::HashMap<_, _>>();
    assert!(!labels.contains_key("Cache"));
    assert!(
        labels["Start"].0 < labels["A"].0
            && labels["A"].1 < labels["B"].1
            && labels["B"].0 < labels["End"].0
    );
}

const SIX_NODE_FONT_FLOW: &str = concat!(
    "```mermaid\n",
    "flowchart LR\n",
    "    A[\"1. 字体文件 (.ttf / .otf / .ttc)\"] --> B[\"2. 找字体 & 读数据 (font.rs / face.rs + skrifa)\"]\n",
    "    B --> C[\"3. 排字形 & 算间距 (shaper.rs / complex.rs + harfrust)\"]\n",
    "    C --> D[\"4. 断行 & 排版几何 (plinth-typeset)\"]\n",
    "    D --> E[\"5. 矢量涂成像素图 (glyphs.rs + zeno / CoreText)\"]\n",
    "    E --> F[\"6. 叠到屏幕画布 (canvas.rs)\"]\n",
    "```\n",
);

#[test]
fn mermaid_zoom_scales_cached_glyph_positions_with_text() {
    let laid = lay(
        "~~~mermaid\nflowchart TD\nA[计划 2026] --> B[Schedule 17]\n~~~\n",
        500.0,
    );
    let mut has_offset = false;
    for item in &laid[0].0.items {
        let Item::Text {
            span: Some(base), ..
        } = item
        else {
            continue;
        };
        let Some(run) = &base.shaped else { continue };
        for factor in [2.0, 1.25, 0.75, 1.0] {
            let Item::Text {
                span: Some(span), ..
            } = item.scaled(factor)
            else {
                panic!("lost text span")
            };
            let scaled = span.shaped.unwrap();
            assert_eq!(scaled.revision, run.revision);
            assert_eq!(scaled.glyphs.len(), run.glyphs.len());
            for (g, original) in scaled.glyphs.iter().zip(run.glyphs.iter()) {
                assert_eq!(g.char_index, original.char_index);
                assert_eq!(g.x, original.x * factor, "zoom {factor}");
                assert_eq!(g.y, original.y * factor);
                has_offset |= original.x > 0.0;
            }
        }
    }
    assert!(has_offset, "expected a shaped label with multiple glyphs");
}

#[test]
fn mermaid_zoom_keeps_text_wrapping_and_relative_layout_invariant() {
    let raw_src = SIX_NODE_FONT_FLOW
        .strip_prefix("```mermaid\n")
        .unwrap()
        .strip_suffix("```\n")
        .unwrap();
    let collect = |zoom: f32| {
        let mut out = None;
        draw_typeset(&(), 0., &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
            out = cx.diagram_alone(raw_src, zoom, false, env);
        });
        let (items, w, h) = out.unwrap();
        let lines: Vec<(String, f32, f32, f32)> = items
            .into_iter()
            .filter_map(|item| match item {
                Item::Text {
                    text,
                    x,
                    baseline,
                    size,
                    ..
                } => Some((text.to_string(), x / zoom, baseline / zoom, size / zoom)),
                _ => None,
            })
            .collect();
        (lines, w / zoom, h / zoom)
    };
    let (base_lines, base_w, base_h) = collect(1.0);
    assert!(!base_lines.is_empty());
    let mut zooms = vec![0.25, 0.5, 0.65, 1.5, 2.0, 3.0, 4.0];
    for step in 0..=30 {
        zooms.push(0.70 + step as f32 * 0.02);
    }
    for zoom in zooms {
        let (lines, w, h) = collect(zoom);
        assert_eq!(lines.len(), base_lines.len(), "zoom={zoom}");
        assert!((w - base_w).abs() < 0.05, "zoom={zoom}: {w} vs {base_w}");
        assert!((h - base_h).abs() < 0.05, "zoom={zoom}: {h} vs {base_h}");
        for (got, exp) in lines.iter().zip(&base_lines) {
            assert_eq!(got.0, exp.0, "zoom={zoom}");
            assert!((got.1 - exp.1).abs() < 0.05, "zoom={zoom}: x mismatch");
            assert!((got.2 - exp.2).abs() < 0.05, "zoom={zoom}: y mismatch");
            assert!((got.3 - exp.3).abs() < 0.05, "zoom={zoom}: size mismatch");
        }
    }
}

#[test]
fn wide_lr_flowchart_reflows_vertically_and_overflow_scrollers_clip() {
    let style = plinth_theme::TypesetStyle::BUILTIN;
    let initial_size = 16.0 * style.mermaid.font_scale;
    for width in [720.0, 350.0] {
        let laid = lay(SIX_NODE_FONT_FLOW, width);
        let (out, _) = &laid[0];
        assert!(
            out.scrolls.is_empty(),
            "width={width}: expected vertical reflow to fit without horizontal scroll"
        );
        let node_y = |prefix: &str| {
            out.items
                .iter()
                .find_map(|item| match item {
                    Item::Text { text, baseline, .. } if text.starts_with(prefix) => {
                        Some(*baseline)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let ys: Vec<f32> = ["1.", "2.", "3.", "4.", "5.", "6."]
            .into_iter()
            .map(node_y)
            .collect();
        for w in ys.windows(2) {
            assert!(
                w[0] < w[1],
                "width={width}: expected top-to-bottom order, got {ys:?}"
            );
        }
        let min_font = out
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { size, .. } => Some(*size),
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        assert!(
            min_font >= initial_size * 0.80 - 0.1,
            "width={width}: font shrunk too much ({min_font} vs {})",
            initial_size * 0.80
        );
    }

    // Compact LR flowchart should stay horizontal at body width.
    let compact = lay("```mermaid\nflowchart LR\nA --> B --> C\n```\n", 720.0);
    let node_x = |label: &str| {
        compact[0]
            .0
            .items
            .iter()
            .find_map(|item| match item {
                Item::Text { text, x, .. } if text.as_ref() == label => Some(*x),
                _ => None,
            })
            .unwrap()
    };
    assert!(node_x("A") < node_x("B") && node_x("B") < node_x("C"));

    // Ultra-wide sequence diagram that still overflows must clip inside its container rect.
    let mut seq = String::from("```mermaid\nsequenceDiagram\n");
    for i in 1..=12 {
        seq.push_str(&format!(
            "    participant P{i} as VeryLongServiceParticipantName{i}\n"
        ));
    }
    for i in 1..12 {
        seq.push_str(&format!("    P{i}->>P{}: message {i}\n", i + 1));
    }
    seq.push_str("```\n");
    let wide = lay(&seq, 320.0);
    assert!(!wide[0].0.scrolls.is_empty(), "expected overflow scroller");
    assert!(
        wide[0].0.scrolls.iter().all(|s| s.clip_to_rect),
        "Mermaid overflow scrollers must set clip_to_rect = true"
    );
}

#[test]
fn unsupported_mermaid_preserves_the_editable_and_copyable_source() {
    for code in [
        "C4Context\nPerson(p, \"作者\")\nRel(p, missing, \"保存\")",
        "C4Container\nContainer(app, \"App\")",
        "journey\n  title Example",
    ] {
        let source = format!("```mermaid\n{code}\n```");
        let parsed = plinth_markdown::parse(&source);
        let leaf = parsed.leaves.iter().find(|l| !l.kind.is_prose()).unwrap();
        let raw = Raw::new(
            source.clone().into(),
            leaf.range.clone(),
            leaf.range.end,
            source.find(code).unwrap(),
            false,
            None,
        );
        draw_typeset(&(), 0., &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
            for active in [None, Some(&raw)] {
                let laid = cx.layout_block_with_options(
                    &parsed.blocks[0],
                    640.,
                    env,
                    active,
                    BlockLayoutOptions {
                        code_toolbar: true,
                        ..Default::default()
                    },
                );
                if active.is_some() {
                    // 编辑时使用带围栏的原文，复制工具栏只在预览态绘制。
                    assert_eq!(laid.text().trim_end_matches('\n'), source);
                } else {
                    let copy = laid.items.iter().find_map(|item| match item {
                        Item::Code {
                            text,
                            diagram: false,
                            ..
                        } => Some(text.as_ref()),
                        _ => None,
                    });
                    assert_eq!(copy, Some(code));
                    assert_eq!(laid.text().trim_end_matches('\n'), code);
                }
            }
        });
    }
}

#[test]
fn body_rhythm_follows_the_same_metrics_in_lists_quotes_and_paragraphs() {
    for item_gap in [None, Some(0.25)] {
        let style = plinth_theme::TypesetStyle {
            list_gap: item_gap,
            ..plinth_theme::TypesetStyle::BUILTIN
        };
        draw_typeset(&(), 0.0, &style, |cx, env| {
            cx.base = 15.0;
            cx.line_height = 1.65;
            cx.paragraph_gap = 0.75;
            let line = 15.0 * 1.65;
            let gap = 15.0 * 0.75;
            let step = line + 15.0 * item_gap.unwrap_or(0.75);
            for (text, expected) in [
                ("文", line),
                ("- 文", line),
                ("- ", line),
                ("> 文", line),
                ("- 文\n- ", step + line),
                ("- [x] 一\n- [ ] 二", step + line),
                ("- 一\n  - 二", step + line),
                ("- 一\n\n- 二", step + line),
                ("- 一\n\n\n\n- 二", step + line),
                ("- 一\n- \n- 二", step * 2.0 + line),
                ("- 一\n\n  二", line * 2.0 + gap),
                ("- [x] 一\n\n  二", line * 2.0 + gap),
                ("> 一\n>\n> 二", line * 2.0 + gap),
                ("- 一  \n  二", line * 2.0),
            ] {
                let doc = plinth_markdown::parse(text);
                assert_eq!(doc.blocks.len(), 1, "{text:?}");
                let height = cx.layout_block(&doc.blocks[0], 600., env, None).height;
                assert!(
                    (height - expected).abs() < 0.01,
                    "{text:?}: {height} != {expected}"
                );
            }
            // 空项退出时两个项距分别换成段距，保留的空段本身只占一行。
            let doc = plinth_markdown::parse("- 一\n\n\n\n- 二");
            let (_, at, _) = doc.blank_rows.list_gaps().next().unwrap();
            let space = ParagraphGap::between(gap, gap, gap, line).height(1);
            let laid = cx.layout_block_with_gaps(
                &doc.blocks[0],
                600.,
                env,
                None,
                BlockLayoutOptions::default(),
                vec![BlockGap::before_item(at, space)],
            );
            assert!((laid.height - (3. * line + 2. * gap)).abs() < 0.01);
            assert!((laid.blank_slots()[0].origin().unwrap().1 - line).abs() < 0.01);
        });
    }
}

#[test]
fn quote_body_start_stays_aligned_while_the_marker_remains_editable() {
    for prefix in ["> ", "> > "] {
        let text = format!("{prefix}中文");
        let start = prefix.len();
        for at in [0, start - 1, start, text.len()] {
            let raw = Raw::new(
                text.as_str().into(),
                start..text.len(),
                text.len(),
                at,
                true,
                None,
            );
            let shown = raw::reveal(&raw);
            let [Block::Paragraph(inline)] = shown.blocks.as_slice() else {
                panic!("expected quoted paragraph");
            };
            assert_eq!(inline.text, if at < start { text.as_str() } else { "中文" });
            assert_eq!(
                inline.char_source_of(inline.text.find('中').unwrap()),
                Some(start)
            );
        }
    }
}

#[test]
fn active_rule_centers_the_stroke_in_a_text_row_only_while_editing() {
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.hr_height = 2.5;
    draw_typeset(&(), 0., &style, |cx, env| {
        let body = cx.body_line();
        let line = body.height();
        for source in ["---", "***", "___"] {
            let parsed = plinth_markdown::parse(source);
            let rule = &parsed.blocks[0];
            assert!(matches!(rule, Block::Rule(_)));
            let raw = Raw::new(Arc::from(source), 0..3, 3, 3, false, None);
            let typed = raw.clone().with_typing_rule(true);
            for (state, height, typing) in [
                (None, style.hr_height, false),
                (Some(&raw), style.hr_height, false),
                (Some(&typed), line, true),
                (None, style.hr_height, false),
            ] {
                let active = state.is_some();
                let block = cx.layout_block(rule, 420., env, state);
                assert!(
                    (block.height - height).abs() < 0.01,
                    "{source:?} {active} {}",
                    block.height
                );
                let fill = block
                    .items()
                    .iter()
                    .find_map(|item| match item {
                        Item::Fill { rect, .. } if rect.w > 100. => Some(rect),
                        _ => None,
                    })
                    .unwrap();
                assert!((fill.h - style.hr_height).abs() < 0.01);
                assert!((fill.y + fill.h / 2. - height / 2.).abs() < 0.01);
                assert_eq!(
                    block
                        .items()
                        .iter()
                        .any(|item| matches!(item, Item::Text { .. })),
                    active
                );
                if typing {
                    let [row] = block.lines() else {
                        panic!("expected one rule row")
                    };
                    assert!(
                        (row.baseline - body.above).abs() < 0.01,
                        "{source:?} {row:?}"
                    );
                    assert_eq!(row.font_size, cx.base);
                }
            }
        }
    });
}

#[test]
fn trailing_blank_tracks_only_the_active_line_in_the_leaf() {
    for eol in ["\n", "\r\n"] {
        let prefix = "列表🚀 ";
        let text = format!("{prefix}内容 {eol} \t{eol}{eol}  ");
        let first = text.find('\n').unwrap() + 1;
        let last = text.rfind('\n').unwrap() + 1;
        for (caret, expected) in [
            (first - 1, None),
            (first, Some(first)),
            (first + 2, Some(first)),
            (last, Some(last)),
            (text.len(), Some(last)),
        ] {
            let raw = Raw::new(
                Arc::from(text.as_str()),
                prefix.len()..text.len(),
                text.len(),
                caret,
                true,
                None,
            );
            assert_eq!(trailing_blank(&raw), expected, "{eol:?} {caret}");
        }
    }
}

#[test]
fn m1_heading_badge_box_and_letter_spacing_preserve_source_offsets() {
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.headings[0].badge = plinth_theme::HeadingBadge::Prefix;
    style.headings[0].badge_height = Some(1.2);
    style.headings[0].letter_spacing = Some(0.05);
    style.headings[0].padding_x = 0.5;
    style.headings[0].padding_y = 0.25;
    style.headings[0].rule = plinth_theme::HeadingRule::Below;
    style.headings[0].rule_width = Some(2.5);
    style.headings[1].badge = plinth_theme::HeadingBadge::Gutter;

    let md = plinth_markdown::parse("# Title\n\n## Sub\n");
    let mut colors = Colors::new(TEXT, Color::hex(0x666666), Color::hex(0x0969da), false);
    colors.elements.heading_bgs[0] = Some(Color::hex(0xeef2f8));
    colors.elements.heading_borders[0] = Some(Color::hex(0xc8d6ea));
    colors.elements.heading_badge_bgs[0] = Some(Color::hex(0xdbeafe));
    colors.elements.heading_badge_colors[0] = Some(Color::hex(0x0969da));

    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.colors = colors;
        let mut h1 = Out::default();
        let f1 = cx.block(&md.blocks[0], 0.0, 0.0, 400.0, env, &mut h1);
        assert!(f1.height > 0.0);
        // 含背景框 Fill、H1 徽章 Text（span: None），且原文 "Title" 仍完整保留。
        assert!(h1.items.iter().any(|it| matches!(
            it,
            Item::Text { text, span: None, .. } if text.as_ref() == "H1"
        )));
        assert!(h1.items.iter().any(|it| matches!(
            it,
            Item::Text { text, span: Some(_), .. } if text.contains("Title")
        )));
        assert!(h1.items.iter().any(|it| matches!(
            it,
            Item::Fill { color, .. } if *color == Color::hex(0xeef2f8)
        )));

        let mut h2 = Out::default();
        cx.block(&md.blocks[1], 100.0, 0.0, 400.0, env, &mut h2);
        // Gutter 徽章位于正文左缘 x=100 左侧。
        assert!(h2.items.iter().any(|it| matches!(
            it,
            Item::Text { x, text, span: None, .. } if text.as_ref() == "H2" && *x < 100.0
        )));
    });
}

#[test]
fn m1_list_multilevel_bullets_mono_ordered_and_patch_consistency() {
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.list_bullets = Some([
        plinth_theme::ListBullet::Disc,
        plinth_theme::ListBullet::Ring,
        plinth_theme::ListBullet::Diamond,
    ]);
    style.list_ordered_font = plinth_theme::ListNumberFont::Mono;
    style.list_ordered_format = plinth_theme::ListNumberFormat::ZeroPad;
    style.list_ordered_weight = Some(600);
    style.list_ordered_scale = 0.9;
    style.checkbox.size = 0.95;

    let nested = "- a\n  - b\n    - c\n";
    let md_nested = plinth_markdown::parse(nested);
    draw_typeset(&(), 0.0, &style, |cx, env| {
        let mut out = Out::default();
        cx.block(&md_nested.blocks[0], 0.0, 0.0, 400.0, env, &mut out);
        assert!(
            out.items
                .iter()
                .any(|it| matches!(it.unwrapped(), Item::Polygon { .. }))
        );
    });

    // 70 项长有序列表：验证初始排版与 patch_list 原位修补生成一致的等宽零填充序号。
    let src: String = (1..=70).map(|i| format!("{i}. item {i}\n")).collect();
    let md_long = plinth_markdown::parse(&src);
    let mut original = Raw::new(Arc::from(src.as_str()), 3..9, 9, 5, false, None);
    original.hide_syntax = true;
    let edited_src = src.replacen("1. item 1\n", "1. edit 1\n", 1);
    let mut edited = Raw::new(Arc::from(edited_src.as_str()), 3..9, 9, 5, false, None);
    edited.hide_syntax = true;
    draw_typeset(&(), 0.0, &style, |cx, env| {
        let mut laid = cx.layout_block(&md_long.blocks[0], 400.0, env, Some(&original));
        assert!(laid.items().iter().any(|it| matches!(
            it.unwrapped(),
            Item::Text { text, font: FontKind::Mono, span: None, x, .. } if text.as_ref() == "01." && *x >= 0.0
        )));
        assert!(cx.patch_block(
            &mut laid,
            &md_long.blocks[0],
            true,
            400.0,
            env,
            Some(&edited)
        ));
        assert!(laid.items().iter().any(|it| matches!(
            it.unwrapped(),
            Item::Text { text, font: FontKind::Mono, span: None, x, .. } if text.as_ref() == "01." && *x >= 0.0
        )));
        assert!(laid.text.contains("edit 1"));
    });
}

#[test]
fn m1_three_line_table_and_code_mac_dots_with_italic_syntax() {
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.table = plinth_theme::TableStyle::Horizontal;
    style.table_font = plinth_theme::TableFont::Mono;
    style.table_outer_border_width = 2.0;
    style.table_header_border_width = 1.0;
    style.table_inner_border_width = 0.0;
    style.code_header_style = plinth_theme::CodeHeaderStyle::MacDots;
    style.code_border_width = 1.5;

    let doc = plinth_markdown::parse(
        "| A | B |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n\n```rs\n// hi\nlet x = 1;\n```\n",
    );
    fn tok_style(k: plinth_syntax::TokenKind) -> (Color, Faux) {
        match k {
            plinth_syntax::TokenKind::Comment => (
                Color::hex(0x666666),
                Faux {
                    italic: true,
                    ..Faux::default()
                },
            ),
            plinth_syntax::TokenKind::Keyword => (
                Color::hex(0xcf222e),
                Faux {
                    bold: true,
                    ..Faux::default()
                },
            ),
            _ => (TEXT, Faux::default()),
        }
    }
    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.token_style = Some(&tok_style);

        let mut table_out = Out::default();
        cx.block(&doc.blocks[0], 0.0, 0.0, 400.0, env, &mut table_out);
        let fills: Vec<f32> = table_out
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Fill { rect, .. } if rect.w > 10.0 => Some(rect.h),
                _ => None,
            })
            .collect();
        // 顶线/底线 2.0、表头分隔线 1.0，无内部 1.0 数据行线。
        assert_eq!(fills.iter().filter(|&&h| (h - 2.0).abs() < 0.01).count(), 2);
        assert_eq!(fills.iter().filter(|&&h| (h - 1.0).abs() < 0.01).count(), 1);
        assert!(table_out.items.iter().any(|it| matches!(
            it,
            Item::Text { font: FontKind::Mono, text, .. } if text.contains("1")
        )));

        let mut code_out = Out::default();
        code_out.options.code_toolbar = true;
        cx.block(&doc.blocks[1], 0.0, 0.0, 400.0, env, &mut code_out);
        // MacDots 三色圆点 + 注释斜体槽位 + 关键字粗体。
        assert!(code_out.items.iter().any(|it| matches!(
            it,
            Item::Fill { color, .. } if *color == Color::hex(0xff5f56)
        )));
        assert!(code_out.items.iter().any(|it| matches!(
            it,
            Item::Text { font: FontKind::MonoItalic, text, .. } if text.contains("// hi")
        )));
        assert!(code_out.items.iter().any(|it| matches!(
            it,
            Item::Text { faux, text, .. } if faux.bold && text.contains("let")
        )));
    });
}

#[test]
fn m1_mermaid_custom_palette_and_math_box() {
    let custom_a = Color::hex(0x112233);
    let custom_b = Color::hex(0x445566);
    let custom_math_bg = Color::hex(0xf1f5f9);
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.mermaid.node_radius = 11.0;
    style.math.scale = 1.25;

    let doc = plinth_markdown::parse(
        "```mermaid\npie\n\"A\" : 60\n\"B\" : 40\n```\n\n$$\nx^2 + y^2 = z^2\n$$\n",
    );
    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.colors.elements.mermaid.palette[0] = custom_a;
        cx.colors.elements.mermaid.palette[1] = custom_b;
        cx.colors.elements.mermaid.palette_len = 2;
        cx.colors.elements.math.bg = Some(custom_math_bg);
        cx.colors.elements.math.color = Some(Color::hex(0x0969da));

        let mut pie_out = Out::default();
        cx.block(&doc.blocks[0], 0.0, 0.0, 480.0, env, &mut pie_out);
        assert!(pie_out.items.iter().any(|it| match it.unwrapped() {
            Item::Polygon { color, .. } | Item::Fill { color, .. } => *color == custom_a,
            _ => false,
        }));

        let mut math_out = Out::default();
        cx.block(&doc.blocks[1], 0.0, 0.0, 480.0, env, &mut math_out);
        assert!(math_out.items.iter().any(|it| matches!(
            it,
            Item::Fill { color, .. } if *color == custom_math_bg
        )));
        assert!(math_out.items.iter().any(|it| matches!(
            it,
            Item::Text { color, .. } if *color == Color::hex(0x0969da)
        )));
    });
}

#[test]
fn huge_task_list_live_edit_and_patch_keep_checkbox_and_marker_sources_aligned() {
    let src: String = (1..=70).map(|i| format!("- [ ] item {i}\n")).collect();
    let md = plinth_markdown::parse(&src);
    let Block::List(_, items) = &md.blocks[0] else {
        panic!("expected list block");
    };
    let orig_item1_task = items[1].task_source as u32;

    let check_sources = |laid: &LaidBlock| -> Vec<u32> {
        laid.items()
            .iter()
            .filter_map(|it| match it {
                Item::Check { source, .. } => Some(*source),
                _ => None,
            })
            .collect()
    };

    // 1. 初始实时编辑：第 0 项插入 +5 字节（解析尚未追平），第 1 项勾选框立即同步平移 +5。
    let edit5_src = src.replacen("item 1\n", "item 112345\n", 1);
    let mut raw5 = Raw::new(Arc::from(edit5_src.as_str()), 6..17, 12, 17, false, None);
    raw5.hide_syntax = true;
    // 2. 同解析结果上继续增 +3 字节（总 +8）。
    let edit8_src = src.replacen("item 1\n", "item 112345678\n", 1);
    let mut raw8 = Raw::new(Arc::from(edit8_src.as_str()), 6..20, 12, 20, false, None);
    raw8.hide_syntax = true;
    // 3. 后台重解析完成（same_parsed = false，leaf.end == parsed_end）。
    let md8 = plinth_markdown::parse(&edit8_src);
    let mut raw8_synced = Raw::new(Arc::from(edit8_src.as_str()), 6..20, 20, 20, false, None);
    raw8_synced.hide_syntax = true;
    // 4. 再删 -2 字节（总 +6）。
    let edit6_src = src.replacen("item 1\n", "item 1123456\n", 1);
    let mut raw6 = Raw::new(Arc::from(edit6_src.as_str()), 6..18, 20, 18, false, None);
    raw6.hide_syntax = true;

    let style = plinth_theme::TypesetStyle::BUILTIN;
    draw_typeset(&(), 0.0, &style, |cx, env| {
        let mut laid = cx.layout_block(&md.blocks[0], 400.0, env, Some(&raw5));
        assert_eq!(check_sources(&laid)[1], orig_item1_task + 5);

        assert!(cx.patch_block(&mut laid, &md.blocks[0], true, 400.0, env, Some(&raw8)));
        assert_eq!(check_sources(&laid)[1], orig_item1_task + 8);

        assert!(cx.patch_block(
            &mut laid,
            &md8.blocks[0],
            false,
            400.0,
            env,
            Some(&raw8_synced)
        ));
        assert_eq!(check_sources(&laid)[1], orig_item1_task + 8);

        assert!(cx.patch_block(&mut laid, &md8.blocks[0], true, 400.0, env, Some(&raw6)));
        assert_eq!(check_sources(&laid)[1], orig_item1_task + 6);
    });
}

#[test]
fn cached_inline_math_tracks_edits_in_earlier_list_items() {
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for prefix in ["first", "first 加长", "a"] {
            let source = format!("- {prefix}\n- result: $a_1+b_1$");
            let doc = plinth_markdown::parse(&source);
            let block = cx.layout_block(&doc.blocks[0], 400.0, env, None);
            let (_, _, (_, at)) = block.source_spots().next().unwrap();
            assert_eq!(at as usize, source.find("a_1").unwrap(), "{source}");
        }
    });
}

#[test]
fn repeated_inline_math_keeps_distinct_hit_targets() {
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for source in ["| value |\n| --- |\n| $x$ |\n| $x$ |", "- $x$\n- $x$"] {
            let doc = plinth_markdown::parse(source);
            let block = cx.layout_block(&doc.blocks[0], 400.0, env, None);
            let hits: Vec<_> = block
                .source_spots()
                .map(|(_, _, (_, at))| at as usize)
                .collect();
            let expected: Vec<_> = source.match_indices('x').map(|(at, _)| at).collect();
            assert_eq!(hits, expected, "{source}");
        }
    });
}

#[test]
fn list_bullets_and_ordered_markers_carry_source_ownership() {
    let bullet_md = plinth_markdown::parse("- a\n  - b\n    - c\n");
    let ordered_md = plinth_markdown::parse("1. a\n2. b\n");
    let style = plinth_theme::TypesetStyle::BUILTIN;

    draw_typeset(&(), 0.0, &style, |cx, env| {
        let mut b_out = Out::default();
        cx.block(&bullet_md.blocks[0], 0.0, 0.0, 400.0, env, &mut b_out);
        let mut b_sources: Vec<usize> = b_out
            .items
            .iter()
            .filter_map(|it| {
                matches!(it, Item::Marker { .. })
                    .then(|| it.source_offset())
                    .flatten()
            })
            .collect();
        b_sources.sort_unstable();
        b_sources.dedup();
        assert_eq!(b_sources, vec![0, 6, 14]);

        let mut o_out = Out::default();
        cx.block(&ordered_md.blocks[0], 0.0, 0.0, 400.0, env, &mut o_out);
        let o_markers: Vec<_> = o_out
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Marker { source, inner } => Some((*source, inner.as_ref())),
                _ => None,
            })
            .collect();
        assert_eq!(o_markers.len(), 2);
        assert_eq!(o_markers[0].0, 0);
        assert_eq!(o_markers[1].0, 5);

        let mut shifted = o_out
            .items
            .iter()
            .find(|it| matches!(it, Item::Marker { .. }))
            .unwrap()
            .clone();
        shifted.shift_source(4);
        assert_eq!(shifted.source_offset(), Some(4));
        shifted.shift_in_place(0.0, 0, 3);
        assert_eq!(shifted.source_offset(), Some(7));
    });
}

#[test]
fn source_drawer_preview_unwraps_markers_and_patch_list_uses_source_delta() {
    let src = "> [!NOTE]\n> - item\n";
    let md = plinth_markdown::parse(src);
    let style = plinth_theme::TypesetStyle::BUILTIN;
    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.drawer = Some(crate::SourceDrawerInput {
            block_text: Arc::from(src),
            rel_range: 0..src.len(),
            kind: SourceBlockKind::Callout,
            layout: crate::SourceDrawerLayout::Stacked,
            mermaid_toggle_id: None,
            fallback_mermaid: None,
            parse_options: plinth_markdown::ParseOptions::default(),
        });
        let mut out = Out::default();
        cx.layout_with_source_drawer(&md.blocks[0], 400.0, env, &mut out);
        assert!(
            out.items
                .iter()
                .all(|it| !matches!(it, Item::Marker { .. })),
            "source drawer preview must unwrap Item::Marker"
        );
    });

    // patch_list uses raw.source_delta even when different from leaf.end - parsed_end.
    let list_src = (0..crate::block::HUGE_LIST_ITEMS)
        .map(|i| format!("- [ ] item {i}\n"))
        .collect::<String>();
    let list_md = plinth_markdown::parse(&list_src);
    let orig_1 = list_src.find("- [ ] item 1\n").unwrap() + 2;
    let first_end = list_src.find('\n').unwrap();
    let edited = list_src.replacen("item 0\n", "item 0x\n", 1);
    let mut raw = Raw::new(
        Arc::from(edited.as_str()),
        6..(first_end + 1),
        first_end,
        first_end + 1,
        false,
        None,
    );
    raw.hide_syntax = true;
    let mut raw_custom = Raw::new(
        Arc::from(edited.as_str()),
        6..(first_end + 1),
        first_end,
        first_end + 1,
        false,
        None,
    );
    raw_custom.hide_syntax = true;
    raw_custom.source_delta = 5;
    draw_typeset(&(), 0.0, &style, |cx, env| {
        let mut laid = cx.layout_block(&list_md.blocks[0], 400.0, env, Some(&raw));
        assert!(cx.patch_block(
            &mut laid,
            &list_md.blocks[0],
            true,
            400.0,
            env,
            Some(&raw_custom)
        ));
        let item1_src = laid
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Check { source, .. } => Some(*source as usize),
                _ => None,
            })
            .nth(1)
            .unwrap();
        assert_eq!(item1_src, orig_1 + 5);
    });
}

#[test]
fn proportional_markdown_spans_carry_shaped_glyphs_and_kerning() {
    for sample in ["AV To WA", "你好 World"] {
        let laid = lay(sample, 400.0);
        let spans: Vec<_> = laid[0]
            .0
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text {
                    text,
                    span: Some(span),
                    ..
                } => Some((text.as_ref(), span)),
                _ => None,
            })
            .collect();
        assert!(!spans.is_empty(), "{sample:?}");
        for (text, span) in spans {
            assert_eq!(span.advances.len(), text.chars().count(), "{text:?}");
            let shaped = span.shaped.as_ref().expect("proportional span is shaped");
            assert!(!shaped.glyphs.is_empty(), "{text:?}");
        }
    }

    let kern_sample = "AVAVAV";
    let font_system = plinth_render::FontSystem::new(plinth_render::FontSet::default(), 0).unwrap();
    let mut fonts = font_system.measurer();
    let mut unkerned = 0.0f32;
    for c in kern_sample.chars() {
        unkerned += fonts.advance_faux(FontKind::Body, Faux::default(), 16.0, c);
    }
    let laid = lay(kern_sample, 400.0);
    let kerned: f32 = laid[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                span: Some(span), ..
            } => Some(span.advances.iter().sum::<f32>()),
            _ => None,
        })
        .sum();
    assert!(
        kerned > 0.0 && kerned <= unkerned + 0.05,
        "{kerned} vs {unkerned}"
    );
}

#[test]
fn cjk_punctuation_not_double_squeezed_and_lead_shift_aligns_shaped_glyphs() {
    let sample = "「测试」，「继续」";
    let laid = lay(sample, 400.0);
    let (text, span) = laid[0]
        .0
        .items
        .iter()
        .find_map(|item| match item {
            Item::Text {
                text,
                span: Some(span),
                ..
            } => Some((text.as_ref(), span)),
            _ => None,
        })
        .expect("CJK punctuation span");
    assert_eq!(span.advances.len(), text.chars().count());
    let shaped = span.shaped.as_ref().expect("CJK span is shaped");
    assert!(!shaped.glyphs.is_empty());

    // Line-start opening bracket squeeze moves the first glyph left by `lead_shift`
    // while keeping every punctuation advance above a sane floor (no double squeeze).
    for (i, c) in text.chars().enumerate() {
        if matches!(c, '「' | '」' | '，') {
            assert!(
                span.advances[i] >= 16.0 * 0.35,
                "punctuation {c:?} at {i} squeezed too far: {}",
                span.advances[i]
            );
        }
    }
    if span.lead_shift > 0.0 {
        let first_glyph = shaped
            .glyphs
            .iter()
            .find(|g| g.char_index == 0)
            .expect("first glyph present");
        assert!(
            first_glyph.x <= 0.0,
            "expected first glyph shifted left by lead_shift {}, got x={}",
            span.lead_shift,
            first_glyph.x
        );
    }
}

#[test]
fn ink_driven_cjk_punctuation_compression_prevents_overlap() {
    let sample = "「（测试）」，「继续」。";
    let laid = lay(sample, 400.0);
    let (text, span) = laid[0]
        .0
        .items
        .iter()
        .find_map(|item| match item {
            Item::Text {
                text,
                span: Some(span),
                ..
            } => Some((text.as_ref(), span)),
            _ => None,
        })
        .expect("CJK punctuation span");
    assert_eq!(span.advances.len(), text.chars().count());
    assert!(
        (0.0..=16.0 * 0.45 + 0.01).contains(&span.lead_shift),
        "unexpected lead_shift: {}",
        span.lead_shift
    );
    for (i, c) in text.chars().enumerate() {
        if matches!(c, '「' | '」' | '（' | '）' | '，' | '。') {
            assert!(
                span.advances[i] >= 16.0 * 0.40,
                "punctuation {c:?} at {i} over-compressed: {}",
                span.advances[i]
            );
        }
    }
}

#[test]
fn line_boxes_unify_scripts_inline_code_and_isolate_table_cells_and_patches() {
    let prose = "Alpha x^2^ beta H~2~O and `code`.";
    let prose_doc = plinth_markdown::parse(prose);
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let laid = cx.layout_block(&prose_doc.blocks[0], 600.0, env, None);
        assert_eq!(laid.lines().len(), 1);
        let line = &laid.lines()[0];
        assert!(line.has_text);
        assert!((line.font_size - cx.base).abs() < 1e-3);
        let mut text_runs = 0usize;
        for &idx in &line.items {
            if let Item::Text {
                baseline,
                span: Some(span),
                ..
            } = &laid.items()[idx as usize]
            {
                text_runs += 1;
                let (row_base, row_size) = span.row_geometry(*baseline);
                assert!((row_base - line.baseline).abs() < 1e-3);
                assert!((row_size - cx.base).abs() < 1e-3);
            }
        }
        assert!(
            text_runs >= 5,
            "expected multiple mixed runs on one LineBox"
        );

        let table_md = "| Col A | Col B |\n| - | - |\n| a^1^ | b~2~ |\n";
        let table_doc = plinth_markdown::parse(table_md);
        let table_laid = cx.layout_block(&table_doc.blocks[0], 600.0, env, None);
        assert_eq!(table_laid.lines().len(), 4);
        let cells: Vec<_> = table_laid
            .lines()
            .iter()
            .map(|l| l.cell.map(|c| (c.row, c.col)))
            .collect();
        assert_eq!(
            cells,
            [Some((0, 0)), Some((0, 1)), Some((1, 0)), Some((1, 1))]
        );

        let list_src: String = (1..=70).map(|i| format!("- item {i} x^2^\n")).collect();
        let list_doc = plinth_markdown::parse(&list_src);
        let first_end = list_src.find('\n').unwrap() + 1;
        let orig_raw = Raw::new(
            Arc::from(list_src.as_str()),
            2..first_end,
            first_end,
            6,
            true,
            None,
        );
        let edited_src = list_src.replacen("- item 1 x^2^\n", "- edited 1 x^2^ tail\n", 1);
        let edited_end = edited_src.find('\n').unwrap() + 1;
        let edit_raw = Raw::new(
            Arc::from(edited_src.as_str()),
            2..edited_end,
            first_end,
            10,
            true,
            None,
        );
        let mut patched = cx.layout_block(&list_doc.blocks[0], 400.0, env, Some(&orig_raw));
        assert!(cx.patch_block(
            &mut patched,
            &list_doc.blocks[0],
            true,
            400.0,
            env,
            Some(&edit_raw),
        ));
        let fresh = cx.layout_block(&list_doc.blocks[0], 400.0, env, Some(&edit_raw));
        assert_eq!(patched.lines().len(), fresh.lines().len());
        for (a, b) in patched.lines().iter().zip(fresh.lines()) {
            assert!((a.top - b.top).abs() < 1e-3);
            assert!((a.bottom - b.bottom).abs() < 1e-3);
            assert!((a.baseline - b.baseline).abs() < 1e-3);
            assert!((a.font_size - b.font_size).abs() < 1e-3);
            assert_eq!(a.chars, b.chars);
            assert_eq!(a.source, b.source);
        }
    });
}

#[test]
fn span_cluster_helpers_respect_combining_marks_and_zwj_emoji() {
    let sample = "e\u{301} 👨‍👩‍👧‍👦 z";
    let doc = plinth_markdown::parse(sample);
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let laid = cx.layout_block(&doc.blocks[0], 400.0, env, None);
        let (text, span) = laid
            .items()
            .iter()
            .find_map(|it| match it {
                Item::Text {
                    text,
                    span: Some(span),
                    ..
                } => Some((text.as_ref(), span)),
                _ => None,
            })
            .expect("text span");
        let valid = [0usize, 2, 3, 10, 11, 12];
        assert_eq!(span.snap_char_to_cluster(text, 1), 0);
        for intra in 4..10 {
            assert_eq!(span.snap_char_to_cluster(text, intra), 3);
        }
        let mut x = -8.0_f32;
        while x <= 200.0 {
            let idx = span.cluster_at_x(text, x);
            assert!(
                valid.contains(&idx),
                "cluster_at_x landed inside grapheme cluster at char {idx} for x={x}"
            );
            x += 0.5;
        }
    });
}

#[test]
fn revealing_syntax_or_preedit_freezes_upstream_paragraph_and_heading_lines() {
    let para_md = "aaaaaaa aa aaaa [aaaaaa](https://example.com/very/long/documentation/path)";
    let para_doc = plinth_markdown::parse(para_md);
    let plain_md = "aaaaaaa aa aaaa aaaaaa";
    let plain_doc = plinth_markdown::parse(plain_md);

    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let measure = plinth_markdown::parse("aaaaaaa aa");
        let Block::Paragraph(measure_line) = &measure.blocks[0] else {
            unreachable!()
        };
        let width = cx.measure(measure_line, cx.body_para(env)).1;

        let line_texts = |laid: &LaidBlock| -> Vec<String> {
            laid.lines()
                .iter()
                .map(|line| {
                    let mut s = String::new();
                    for &k in &line.items {
                        if let Item::Text { text, .. } = &laid.items()[k as usize] {
                            s.push_str(text);
                        }
                    }
                    s
                })
                .collect()
        };

        let unfocused = cx.layout_block(&para_doc.blocks[0], width, env, None);
        let unfocused_lines = line_texts(&unfocused);
        assert_eq!(&unfocused_lines[..2], &["aaaaaaa aa ", "aaaa "]);

        let caret_in_link = para_md.find("[aaaaaa]").unwrap() + 2;
        let reveal_raw = Raw::new(
            Arc::from(para_md),
            0..para_md.len(),
            para_md.len(),
            caret_in_link,
            true,
            None,
        );
        let revealed = cx.layout_block(&para_doc.blocks[0], width, env, Some(&reveal_raw));
        let revealed_lines = line_texts(&revealed);
        assert!(revealed_lines.len() >= 4);
        assert_eq!(
            &revealed_lines[..2],
            &unfocused_lines[..2],
            "revealing link on line 2 must not shift lines 0..2: {revealed_lines:?}"
        );

        let preedit_raw = Raw::new(
            Arc::from(plain_md),
            0..plain_md.len(),
            plain_md.len(),
            plain_md.len(),
            true,
            Some(Arc::from("verylongimecomposition")),
        );
        let with_preedit = cx.layout_block(&plain_doc.blocks[0], width, env, Some(&preedit_raw));
        let preedit_lines = line_texts(&with_preedit);
        assert_eq!(
            &preedit_lines[..2],
            &unfocused_lines[..2],
            "IME preedit on line 2 must not shift lines 0..2: {preedit_lines:?}"
        );

        let h_md =
            "# Designing Typography That Feels [Effortless](https://example.com/typography/guide)";
        let h_doc = plinth_markdown::parse(h_md);
        let probe_doc = plinth_markdown::parse("# Designing Typography That Feels");
        let probe_laid = cx.layout_block(&probe_doc.blocks[0], 1000.0, env, None);
        let h_width = probe_laid.lines()[0].right - probe_laid.lines()[0].left + 2.0;

        let h_unfocused = cx.layout_block(&h_doc.blocks[0], h_width, env, None);
        let h_unfocused_lines = line_texts(&h_unfocused);
        assert_eq!(
            h_unfocused_lines,
            ["Designing Typography That Feels ", "Effortless"]
        );

        let caret_on_that = h_md.find("That").unwrap() + 1;
        let h_focus_plain = Raw::new(
            Arc::from(h_md),
            0..h_md.len(),
            h_md.len(),
            caret_on_that,
            true,
            None,
        );
        let h_focused = cx.layout_block(&h_doc.blocks[0], h_width, env, Some(&h_focus_plain));
        assert_eq!(
            line_texts(&h_focused),
            h_unfocused_lines,
            "focusing a heading must not cause line breaks to jump"
        );

        let caret_on_link = h_md.find("Effortless").unwrap() + 2;
        let h_focus_link = Raw::new(
            Arc::from(h_md),
            0..h_md.len(),
            h_md.len(),
            caret_on_link,
            true,
            None,
        );
        let h_revealed = cx.layout_block(&h_doc.blocks[0], h_width, env, Some(&h_focus_link));
        let h_revealed_lines = line_texts(&h_revealed);
        assert_eq!(
            h_revealed_lines[0], h_unfocused_lines[0],
            "revealing syntax on line 1 of a heading must keep line 0 frozen"
        );
    });
}

#[test]
fn line_boxes_keep_overlapping_objects_and_out_of_order_spans() {
    let doc = plinth_markdown::parse("word");
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let laid = cx.layout_block(&doc.blocks[0], 400.0, env, None);
        let text = laid
            .items()
            .iter()
            .find(|item| matches!(item, Item::Text { span: Some(_), .. }))
            .unwrap();
        let shifted = |dy| {
            let mut item = text.clone();
            item.shift_in_place(dy, 0, 0);
            item
        };
        let items = vec![
            shifted(0.0),
            shifted(60.0),
            shifted(0.5),
            shifted(61.0),
            Item::Spot {
                rect: Rect::new(0.0, laid.lines()[0].top + 150.0, 8.0, 18.0),
                at: (0, 0),
            },
            shifted(150.0),
        ];
        let (lines, _, _) = line_box::build_line_boxes(&items, &[], None, &[]);
        let grouped: Vec<_> = lines.iter().map(|line| line.items.to_vec()).collect();
        assert_eq!(grouped, [vec![0, 2], vec![1], vec![3], vec![4, 5]]);
        assert!(lines.iter().all(|line| line.has_text));
    });
}

#[test]
fn span_end_respects_multibyte_text_and_source_jumps() {
    let doc = plinth_markdown::parse("word");
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let laid = cx.layout_block(&doc.blocks[0], 400.0, env, None);
        let mut span = laid
            .items()
            .iter()
            .find_map(|item| match item {
                Item::Text { span, .. } => span.clone(),
                _ => None,
            })
            .unwrap();
        span.source = Some(10);
        span.advances = vec![1.0; 4].into();
        span.jumps = None;
        assert_eq!(span.source_of("word", 4), Some(14));
        assert_eq!(span.source_of("一二三四", 4), Some(22));
        assert_eq!(span.source_of("一二三四五", 4), Some(22));
        span.jumps = Some(Arc::new(vec![(0, 2), (2, 12)]));
        assert_eq!(span.source_of("一二三四", 1), Some(15));
        assert_eq!(span.source_of("一二三四", 4), Some(28));
    });
}

#[test]
fn line_boxes_merge_more_than_sixteen_alternating_formatted_runs() {
    let md: String = (0..12).map(|_| "**a**b").collect();
    let doc = plinth_markdown::parse(&md);
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let laid = cx.layout_block(&doc.blocks[0], 1000.0, env, None);
        assert_eq!(
            laid.lines().len(),
            1,
            "24 alternating inline runs on a single wide line should stay in one LineBox"
        );
        assert!(
            laid.lines()[0].items.len() > 16,
            "expected >16 items in the merged LineBox, got {}",
            laid.lines()[0].items.len()
        );
    });
}

#[test]
fn mermaid_node_styles_apply_fill_stroke_and_preserve_dark_mode_contrast() {
    let source = concat!(
        "```mermaid\n",
        "flowchart LR\n",
        "  A[告警]:::warn --> B[正常]\n",
        "  classDef warn fill:#ff0000,stroke:#111111,color:#ee0000\n",
        "  style B fill:#004488,stroke:#22cc88\n",
        "```\n",
    );
    let doc = plinth_markdown::parse(source);
    let style = plinth_theme::TypesetStyle::BUILTIN;

    let render = |dark: bool| {
        let mut out = Out::default();
        draw_typeset(&(), 0.0, &style, |cx, env| {
            if dark {
                cx.dark = true;
                cx.surface = Color::hex(0x18181b);
            }
            cx.block(&doc.blocks[0], 0.0, 0.0, 640.0, env, &mut out);
        });
        out
    };

    let light = render(false);
    let dark = render(true);

    // Light mode: fill of `A` should carry strong red hue (> blue).
    assert!(light.items.iter().any(|it| matches!(
        it,
        Item::Fill { color, .. } if color.r > 0.8 && color.g < 0.2 && color.b < 0.2
    )));
    // Styled stroke on `B` should appear in path strokes.
    assert!(light.items.iter().any(|it| matches!(
        it,
        Item::Path { color, .. } if color.g > 0.7 && color.b > 0.45 && color.r < 0.3
    )));
    // Dark mode: `A`'s fill is blended toward dark surface instead of raw blinding red.
    assert!(dark.items.iter().any(|it| matches!(
        it,
        Item::Fill { color, .. } if color.r > color.b + 0.15 && color.r < 0.85
    )));
    // `A` specified low-contrast red text on red fill; renderer nudges text to high-contrast ink.
    let luma = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let warn_text_color = light
        .items
        .iter()
        .find_map(|it| match it {
            Item::Text { text, color, .. } if text.as_ref() == "告警" => Some(*color),
            _ => None,
        })
        .expect("styled node text");
    assert!(
        luma(warn_text_color) > 0.85 || luma(warn_text_color) < 0.2,
        "expected nudged high-contrast ink, got {warn_text_color:?}"
    );
}

#[test]
fn mermaid_error_message_distinguishes_unknown_unsupported_and_limit() {
    assert!(mermaid_error_message("flowchart LR\n  A --> B\n").is_none());
    let empty = mermaid_error_message("  \n").expect("empty error");
    let unknown = mermaid_error_message("flowchar LR\n  A --> B\n").expect("unknown error");
    let unsupported = mermaid_error_message("journey\n  title x\n").expect("unsupported error");
    let syntax = mermaid_error_message("classDiagram\n").expect("syntax error");
    let mut too_many = String::from("pie\n");
    for i in 0..=500 {
        too_many.push_str(&format!("  \"S{i}\" : 1\n"));
    }
    let limit = mermaid_error_message(&too_many).expect("limit error");

    let msgs = [&empty, &unknown, &unsupported, &syntax, &limit];
    for msg in msgs {
        assert!(!msg.is_empty());
    }
    assert!(unknown.contains("flowchar"), "{unknown}");
    assert!(unsupported.contains("journey"), "{unsupported}");
    let unique: std::collections::HashSet<_> = msgs.into_iter().collect();
    assert_eq!(unique.len(), 5, "expected 5 distinct messages: {msgs:?}");
}

fn text_rects(items: &[Item]) -> Vec<(&str, Rect)> {
    items
        .iter()
        .filter_map(|it| match it {
            Item::Text {
                text,
                x,
                baseline,
                size,
                span,
                ..
            } => {
                let w = span
                    .as_ref()
                    .map_or(text.chars().count() as f32 * size * 0.5, |s| {
                        s.advances.iter().sum()
                    });
                Some((
                    text.as_ref(),
                    Rect::new(*x, baseline - size, w, *size * 1.1),
                ))
            }
            _ => None,
        })
        .collect()
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x + 0.5 < b.right()
        && b.x + 0.5 < a.right()
        && a.y + 0.5 < b.bottom()
        && b.y + 0.5 < a.bottom()
}

#[test]
fn mermaid_frontmatter_title_renders_once_for_all_diagram_types() {
    let cases = [
        "architecture-beta\n  service a(cloud)[服务]\n",
        "flowchart LR\n  A[写作] --> B[导出]\n",
        "stateDiagram-v2\n  A --> B\n",
        "classDiagram\n  class A\n",
        "erDiagram\n  USER\n",
        "mindmap\n  root\n    child\n",
        "gitGraph\n  commit\n",
        "sankey-beta\n  A, B, 5\n",
        "kanban\n  todo[待办]\n    c1[任务]\n",
        "pie\n  \"A\" : 1\n",
        "sequenceDiagram\n  A->>B: hi\n",
    ];
    for body in cases {
        let raw = format!("---\ntitle: '发布标题'\n---\n{body}");
        let laid = lay(&format!("```mermaid\n{raw}```\n"), 720.0);
        let count = laid[0]
            .0
            .items
            .iter()
            .filter(|it| matches!(it, Item::Text { text, .. } if text.as_ref() == "发布标题"))
            .count();
        assert_eq!(count, 1, "expected exactly 1 title in {body}");
        assert!(
            !laid[0].0.items.iter().any(|it| matches!(
                it,
                Item::Text { text, .. } if text.contains("'发布标题'")
            )),
            "quotes should be stripped in {body}"
        );
        let mut alone = None;
        draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
            alone = cx.diagram_alone(&raw, 1.0, false, env);
        });
        let (items, _, _) = alone.unwrap();
        let alone_count = items
            .iter()
            .filter(|it| matches!(it, Item::Text { text, .. } if text.as_ref() == "发布标题"))
            .count();
        assert_eq!(
            alone_count, 1,
            "expected exactly 1 title in fullscreen {body}"
        );
    }
}

#[test]
fn pie_small_slices_show_callout_or_legend_percentages_without_overlap() {
    let cases = [
        (
            "```mermaid\npie showData\n  title 工时分配\n  \"写作\" : 84.5\n  \"校对\" : 14\n  \"整理\" : 1.5\n```\n",
            vec!["84.5%", "14%", "1.5%", "[84.5]", "[14]", "[1.5]"],
        ),
        (
            "```mermaid\npie\n  \"A\" : 1\n  \"B\" : 1\n  \"C\" : 1\n```\n",
            vec!["33.3%"],
        ),
        (
            "```mermaid\npie\n  \"主\" : 98\n  \"次1\" : 1\n  \"次2\" : 1\n```\n",
            vec!["98%", "1%"],
        ),
    ];
    for (src, expected) in cases {
        let laid = lay(src, 720.0);
        let labels = text_rects(&laid[0].0.items);
        for token in expected {
            assert!(
                labels.iter().any(|(t, _)| t.contains(token)),
                "missing {token:?} in {src}: {labels:?}"
            );
        }
        for i in 0..labels.len() {
            for j in (i + 1)..labels.len() {
                assert!(
                    !rects_overlap(labels[i].1, labels[j].1),
                    "overlapping pie labels {:?} vs {:?} in {src}",
                    labels[i],
                    labels[j]
                );
            }
        }
        // Leader line segments must stay outside the pie circle interior.
        let circle = laid[0].0.items.iter().find_map(|it| match it {
            Item::Path { strokes, .. } => strokes.iter().find_map(|st| match *st {
                plinth_render::Stroke::Circle(cx, cy, r) => Some((cx, cy, r)),
                _ => None,
            }),
            _ => None,
        });
        if let Some((cx, cy, r)) = circle {
            for it in &laid[0].0.items {
                if let Item::Path { strokes, width, .. } = it
                    && (*width - 1.0).abs() < 0.01
                {
                    for st in strokes.iter() {
                        if let plinth_render::Stroke::Line(x0, y0, x1, y1) = *st {
                            let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
                            let dist = ((mx - cx).powi(2) + (my - cy).powi(2)).sqrt();
                            assert!(
                                dist >= r - 0.5,
                                "leader line crossed inside pie circle: ({mx}, {my}) vs ({cx}, {cy}, r={r}) in {src}"
                            );
                        }
                    }
                }
            }
        }
    }

    // Many tiny slices packed together fall back to merging percentages into the legend cleanly.
    let mut crowded = String::from("```mermaid\npie\n  \"大项\" : 80\n");
    for i in 0..20 {
        crowded.push_str(&format!("  \"项{i}\" : 1\n"));
    }
    crowded.push_str("```\n");
    let laid = lay(&crowded, 720.0);
    let labels = text_rects(&laid[0].0.items);
    assert!(labels.iter().any(|(t, _)| t.contains("(1%)")), "{labels:?}");
    for i in 0..labels.len() {
        for j in (i + 1)..labels.len() {
            assert!(
                !rects_overlap(labels[i].1, labels[j].1),
                "overlapping crowded pie labels {:?} vs {:?}",
                labels[i],
                labels[j]
            );
        }
    }
}

#[test]
fn gantt_multiday_axes_label_midnight_dates_and_preserve_custom_format() {
    let multi = lay(
        "```mermaid\ngantt\n  dateFormat YYYY-MM-DD\n  起草 :a, 2026-03-01, 2d\n  校对 :b, after a, 1d\n```\n",
        720.0,
    );
    let multi_texts: Vec<&str> = multi[0]
        .0
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Text { text, .. } => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    for date in ["03-01", "03-02", "03-03", "03-04"] {
        assert!(
            multi_texts.contains(&date),
            "expected date label {date} in {multi_texts:?}"
        );
    }

    let single = lay(
        "```mermaid\ngantt\n  dateFormat YYYY-MM-DD HH:mm\n  任务 :a, 2026-03-01 08:00, 4h\n```\n",
        720.0,
    );
    let single_texts: Vec<&str> = single[0]
        .0
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Text { text, .. } => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    assert!(
        !single_texts.contains(&"03-01") && single_texts.iter().any(|t| t.contains(':')),
        "single-day gantt should keep time labels: {single_texts:?}"
    );

    let custom = lay(
        "```mermaid\ngantt\n  dateFormat YYYY-MM-DD\n  axisFormat %H:%M\n  起草 :a, 2026-03-01, 2d\n  校对 :b, after a, 1d\n```\n",
        720.0,
    );
    let custom_texts: Vec<&str> = custom[0]
        .0
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Text { text, .. } => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    assert!(
        !custom_texts.contains(&"03-01") && custom_texts.contains(&"00:00"),
        "explicit axisFormat must be preserved verbatim: {custom_texts:?}"
    );
}

#[test]
fn leading_inline_code_flushes_text_left_in_top_level_paragraphs_only() {
    let first_text_x = |items: &[Item], needle: &str| -> f32 {
        items
            .iter()
            .find_map(|item| match item {
                Item::Text { x, text, .. } if text.as_ref().starts_with(needle) => Some(*x),
                _ => None,
            })
            .unwrap_or_else(|| {
                let seen: Vec<_> = items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Text { x, text, .. } => Some((*x, text.as_ref())),
                        _ => None,
                    })
                    .collect();
                panic!("missing text {needle:?} in {seen:?}")
            })
    };
    let code_fill_x = |items: &[Item], text_x: f32| -> f32 {
        items
            .iter()
            .filter_map(|item| match item {
                Item::Fill { rect, .. }
                    if rect.w > 6.0 && rect.x <= text_x && text_x <= rect.right() =>
                {
                    Some(rect.x)
                }
                _ => None,
            })
            .next_back()
            .expect("expected inline code background fill")
    };

    let plain = lay("./wt 说明", 500.0);
    let plain_x = first_text_x(&plain[0].0.items, "./wt");

    // 1. Non-editing top-level paragraph starting with inline code.
    let code = lay("`./wt` 说明", 500.0);
    let code_x = first_text_x(&code[0].0.items, "./wt");
    let fill_x = code_fill_x(&code[0].0.items, code_x);
    assert!(
        (code_x - plain_x).abs() < 0.01,
        "leading inline code text ({code_x}) should align with plain text ({plain_x})"
    );
    assert!(
        fill_x < plain_x,
        "inline code background ({fill_x}) should overflow left of body margin ({plain_x})"
    );

    // 2. The opening backtick becomes the first visible glyph, just like a bold delimiter.
    let src = "`./wt` 说明";
    let parsed = plinth_markdown::parse(src);
    let mut edited_out = Out::default();
    let raw = Raw::new(Arc::from(src), 0..src.len(), src.len(), 2, true, None);
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        cx.raw = Some(raw);
        cx.block(&parsed.blocks[0], 0.0, 0.0, 500.0, env, &mut edited_out);
    });
    let edited_code_x = first_text_x(&edited_out.items, "./wt");
    let bt_x = first_text_x(&edited_out.items, "`");
    assert!(
        (bt_x - plain_x).abs() < 0.01,
        "the opening backtick ({bt_x}) should start at the body margin ({plain_x})"
    );
    assert!(
        edited_code_x > code_x,
        "revealing the opening backtick should move the text from {code_x} to the right"
    );

    // 3. Nested list item and blockquote must NOT overflow their container content edge.
    let list_plain = lay("- ./wt 说明", 500.0);
    let list_code = lay("- `./wt` 说明", 500.0);
    let list_plain_x = first_text_x(&list_plain[0].0.items, "./wt");
    let list_code_x = first_text_x(&list_code[0].0.items, "./wt");
    let list_code_fill_x = code_fill_x(&list_code[0].0.items, list_code_x);
    assert!(
        list_code_fill_x >= list_plain_x - 0.01,
        "list inline code fill ({list_code_fill_x}) should not overflow left of list edge ({list_plain_x})"
    );

    let quote_plain = lay("> ./wt 说明", 500.0);
    let quote_code = lay("> `./wt` 说明", 500.0);
    let quote_plain_x = first_text_x(&quote_plain[0].0.items, "./wt");
    let quote_code_x = first_text_x(&quote_code[0].0.items, "./wt");
    let quote_code_fill_x = code_fill_x(&quote_code[0].0.items, quote_code_x);
    assert!(
        quote_code_fill_x >= quote_plain_x - 0.01,
        "quote inline code fill ({quote_code_fill_x}) should not overflow left of quote edge ({quote_plain_x})"
    );

    // 4. Soft-wrapped line 2 starting with inline code flushes its text left, while mid-line code keeps normal padding.
    let wrapped = lay("prefix word `./wt` tail", 95.0);
    let wrapped_code_x = first_text_x(&wrapped[0].0.items, "./wt");
    let prefix_x = first_text_x(&wrapped[0].0.items, "prefix");
    assert!(
        (wrapped_code_x - prefix_x).abs() < 0.01,
        "soft-wrapped leading inline code ({wrapped_code_x}) should align with line edge ({prefix_x})"
    );
    let inline_mid = lay("a `./wt` b", 500.0);
    let mid_code_x = first_text_x(&inline_mid[0].0.items, "./wt");
    let mid_fill_x = code_fill_x(&inline_mid[0].0.items, mid_code_x);
    assert!(
        mid_code_x > mid_fill_x + 2.0,
        "mid-line inline code ({mid_code_x}) should keep left padding inside fill ({mid_fill_x})"
    );

    // 5. A syntax-only span also starts at the margin, even with another code span later.
    let syntax_only_inline = plinth_markdown::Inline {
        text: "` plain second".to_owned(),
        runs: vec![
            plinth_markdown::Run {
                end: 1,
                style: plinth_markdown::Style {
                    flags: plinth_markdown::Style::CODE | plinth_markdown::Style::SYNTAX,
                    link: 0,
                },
            },
            plinth_markdown::Run {
                end: 8,
                style: plinth_markdown::Style::default(),
            },
            plinth_markdown::Run {
                end: 14,
                style: plinth_markdown::Style {
                    flags: plinth_markdown::Style::CODE,
                    link: 0,
                },
            },
        ],
        links: vec![],
        images: vec![],
        align: plinth_markdown::Align::None,
        map: Default::default(),
        ids: vec![],
        source: 0,
    };
    let mut syntax_only_out = Out::default();
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        cx.block(
            &plinth_markdown::Block::Paragraph(syntax_only_inline),
            0.0,
            0.0,
            500.0,
            env,
            &mut syntax_only_out,
        );
    });
    let bt_syntax_only_x = first_text_x(&syntax_only_out.items, "`");
    assert!(
        (bt_syntax_only_x - plain_x).abs() < 0.01,
        "syntax-only leading backtick ({bt_syntax_only_x}) must not overflow left using a later code span ({plain_x})"
    );

    // 6. Live editing on line 2 of a multi-line top-level paragraph (flow_pinned) keeps leading
    // inline code flush with the left margin.
    let pinned_src = "`./wt` first line content here secondword tail";
    let pinned_doc = plinth_markdown::parse(pinned_src);
    let caret_line2 = pinned_src.find("tail").unwrap() + 1;
    let pinned_raw = Raw::new(
        Arc::from(pinned_src),
        0..pinned_src.len(),
        pinned_src.len(),
        caret_line2,
        true,
        None,
    );
    let mut pinned_out = Out::default();
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        cx.raw = Some(pinned_raw);
        cx.block(&pinned_doc.blocks[0], 0.0, 0.0, 140.0, env, &mut pinned_out);
    });
    let pinned_code_x = first_text_x(&pinned_out.items, "./wt");
    assert!(
        (pinned_code_x - plain_x).abs() < 0.01,
        "flow_pinned leading inline code ({pinned_code_x}) should stay aligned with plain text ({plain_x})"
    );
}

#[test]
fn table_shadow_adds_opaque_surface_backdrop_and_huge_table_respects_header_uppercase() {
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.table_shadow = Some(plinth_theme::BoxShadow {
        x: 4.0,
        y: 4.0,
        blur: 0.0,
        color: Some(Color::hex(0x000000)),
    });
    style.table_header_uppercase = true;

    let mut md = String::from("| col_a | col_b |\n| --- | --- |\n");
    for i in 0..34 {
        md.push_str(&format!("| r{i} | v{i} |\n"));
    }
    let parsed = plinth_markdown::parse(&md);
    let mut out = Out::default();
    let mut upper_widths = Vec::new();
    let mut normal_widths = Vec::new();

    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.block(&parsed.blocks[0], 0.0, 0.0, 600.0, env, &mut out);
        if let Some(Item::Table { cols, .. }) = out
            .items
            .iter()
            .find(|item| matches!(item, Item::Table { .. }))
        {
            upper_widths = cols.to_vec();
        }
    });

    // Item 0 should be the offset shadow fill; item 1 should be the opaque surface backdrop.
    match (&out.items[0], &out.items[1]) {
        (
            Item::Fill {
                rect: sh_rect,
                color: sh_color,
                ..
            },
            Item::Fill {
                rect: bg_rect,
                color: bg_color,
                ..
            },
        ) => {
            assert_eq!(*sh_color, Color::hex(0x000000));
            assert_eq!(*bg_color, Color::hex(0xffffff));
            assert_eq!(sh_rect.x - bg_rect.x, 4.0);
            assert_eq!(sh_rect.y - bg_rect.y, 4.0);
        }
        _ => panic!("expected shadow fill followed by surface fill"),
    }

    // Header text rendered in table row 0 should be uppercased even for >= 32 rows.
    let has_upper_header = out.items.iter().any(|item| match item {
        Item::Text { text, .. } => text.contains("COL_A"),
        _ => false,
    });
    assert!(has_upper_header, "expected uppercased header cell COL_A");

    // Verify cache key includes table_header_uppercase and measures uppercase widths for >= 32 rows.
    let mut style_normal = style;
    style_normal.table_header_uppercase = false;
    draw_typeset(&(), 0.0, &style_normal, |cx, env| {
        let mut out_normal = Out::default();
        cx.block(&parsed.blocks[0], 0.0, 0.0, 600.0, env, &mut out_normal);
        if let Some(Item::Table { cols, .. }) = out_normal
            .items
            .iter()
            .find(|item| matches!(item, Item::Table { .. }))
        {
            normal_widths = cols.to_vec();
        }
    });
    assert!(!upper_widths.is_empty() && upper_widths.len() == normal_widths.len());
}

#[test]
fn external_link_icon_and_underline_have_separate_bounds() {
    let md = "[Example](https://example.com) after";
    let parsed = plinth_markdown::parse(md);
    for external_icon in [true, false] {
        let style = plinth_theme::TypesetStyle {
            external_icon,
            ..plinth_theme::TypesetStyle::BUILTIN
        };
        draw_typeset(&(), 0.0, &style, |cx, env| {
            let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
            let items = laid.items();
            assert_eq!(laid.text().trim_end_matches('\n'), "Example after");
            let icons: Vec<_> = items
                .iter()
                .filter_map(|it| match it {
                    Item::Path { rect, color, .. } => {
                        assert_eq!(*color, cx.colors.muted);
                        Some(rect)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(icons.len(), usize::from(external_icon));
            let link_text_right = items
                .iter()
                .find_map(|it| match it {
                    Item::Text {
                        x,
                        text,
                        span: Some(span),
                        ..
                    } if text.as_ref() == "Example" => Some(*x + span.advances.iter().sum::<f32>()),
                    _ => None,
                })
                .expect("link text item");
            let after_left = items
                .iter()
                .find_map(|it| match it {
                    Item::Text { x, text, .. } if text.starts_with(' ') => Some(*x),
                    _ => None,
                })
                .expect("following text item");
            let (link_rect, hover_underline) = items
                .iter()
                .find_map(|it| match it {
                    Item::Link {
                        rect,
                        target,
                        underline,
                    } if *target
                        == plinth_markdown::LinkTarget::External("https://example.com".into()) =>
                    {
                        Some((*rect, *underline))
                    }
                    _ => None,
                })
                .expect("link hit rect");
            if let Some(icon) = icons.first() {
                assert!(icon.x > link_text_right);
                assert!(icon.right() <= link_rect.right());
            } else {
                assert!((link_rect.right() - link_text_right).abs() < 0.5);
            }
            assert!((after_left - link_rect.right()).abs() < 0.5);
            let underlines: Vec<Rect> = items
                .iter()
                .filter_map(|it| match it {
                    Item::Fill { rect, radius, .. } if *radius == 0.0 && rect.h <= 2.5 => {
                        Some(*rect)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(underlines.len(), 1, "expected one static default underline");
            assert!((underlines[0].right() - link_text_right).abs() < 0.5);
            assert!(
                hover_underline.is_some(),
                "default link underline should strengthen on hover"
            );
        });
    }
}

#[test]
fn only_web_text_gets_one_icon_even_across_styles_and_wraps() {
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for (text, count) in [
            ("[A **long** label](https://example.com)", 1),
            ("[A](http://example.com)[B](https://example.org)", 2),
            ("[local](note.md) [[Note]] [anchor](#heading)", 0),
            ("[mail](mailto:hello@example.com)", 0),
            ("[![alt](image.png)](https://example.com)", 0),
        ] {
            let parsed = plinth_markdown::parse(text);
            for width in [54., 600.] {
                let laid = cx.layout_block(&parsed.blocks[0], width, env, None);
                let items = laid.items();
                let icons = items.iter().filter_map(|it| match it {
                    Item::Path { rect, color, .. } if *color == cx.colors.muted => Some(rect),
                    _ => None,
                });
                let mut seen = 0;
                for icon in icons {
                    seen += 1;
                    // Even at a tight wrap the icon stays with the final underlined word.
                    assert!(
                        items.iter().any(|it| matches!(it,
                            Item::Link { rect, underline: Some((line, _)), .. }
                                if rect.contains(icon.x, icon.y) && line.right() <= icon.x
                        )),
                        "{text} at {width}"
                    );
                }
                assert_eq!(seen, count, "{text} at {width}");
            }
        }
    });
}

#[test]
fn link_underline_modes_and_footnote_exclusion() {
    use plinth_theme::LinkUnderline;

    let count_underlines = |mode: LinkUnderline, md: &str| -> (usize, bool) {
        let parsed = plinth_markdown::parse(md);
        let mut style = plinth_theme::TypesetStyle::BUILTIN;
        style.link_underline = mode;
        let mut out = (0, false);
        draw_typeset(&(), 0.0, &style, |cx, env| {
            let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
            let static_lines = laid
                .items()
                .iter()
                .filter(|it| matches!(it, Item::Fill { rect, radius, .. } if *radius == 0.0 && rect.h <= 2.5))
                .count();
            let has_hover = laid.items().iter().any(|it| {
                matches!(
                    it,
                    Item::Link {
                        underline: Some(_),
                        ..
                    }
                )
            });
            out = (static_lines, has_hover);
        });
        out
    };

    let md = "[Doc](https://example.com)";
    assert_eq!(count_underlines(LinkUnderline::Default, md), (1, true));
    assert_eq!(count_underlines(LinkUnderline::Always, md), (1, false));
    assert_eq!(count_underlines(LinkUnderline::Hover, md), (0, true));
    assert_eq!(count_underlines(LinkUnderline::None, md), (0, false));

    let footnote_md = "Ref[^1].\n\n[^1]: note";
    assert_eq!(
        count_underlines(LinkUnderline::Default, footnote_md),
        (0, false)
    );
}

#[test]
fn wikilink_renders_as_single_inline_button_including_multi_run_and_reveal() {
    let md = "参考[[目标笔记]]继续";
    let parsed = plinth_markdown::parse(md);
    let style = plinth_theme::TypesetStyle {
        wikilink_style: plinth_theme::WikilinkStyle::Button,
        ..plinth_theme::TypesetStyle::BUILTIN
    };
    draw_typeset(&(), 0.0, &style, |cx, env| {
        let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
        let items = laid.items();
        let (fill_idx, fill_rect, fill_radius) = items
            .iter()
            .enumerate()
            .find_map(|(idx, it)| match it {
                Item::Fill { rect, radius, .. } if *radius >= 4.0 => Some((idx, *rect, *radius)),
                _ => None,
            })
            .expect("wikilink button fill");
        assert!(fill_radius >= 4.0);
        let border_idx = items
            .iter()
            .position(|it| matches!(it, Item::Path { .. }))
            .expect("wikilink button border");
        let text_idx = items
            .iter()
            .position(|it| matches!(it, Item::Text { text, .. } if text.as_ref() == "目标笔记"))
            .expect("wikilink button label");
        assert!(fill_idx < text_idx && border_idx < text_idx);
        let text_width = match &items[text_idx] {
            Item::Text {
                span: Some(span), ..
            } => span.advances.iter().sum::<f32>(),
            _ => unreachable!(),
        };
        assert!(
            fill_rect.w > text_width + 4.0,
            "button width ({}) should include horizontal padding around label ({text_width})",
            fill_rect.w
        );
        assert!(
            !items
                .iter()
                .any(|it| matches!(it, Item::Fill { rect, radius, .. } if *radius == 0.0 && rect.h <= 2.5)),
            "wikilink button must not draw a text underline"
        );
        let links: Vec<_> = items
            .iter()
            .filter_map(|it| match it {
                Item::Link {
                    rect,
                    target,
                    underline,
                } => Some((*rect, target, *underline)),
                _ => None,
            })
            .collect();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].0, fill_rect);
        assert!(matches!(links[0].1, plinth_markdown::LinkTarget::Wiki(_)));
        assert!(links[0].2.is_none());

        // Multi-run wikilink merges into one button fill and one link hit area.
        let multi_md = "[[目标|**加粗**别名]]";
        let multi_parsed = plinth_markdown::parse(multi_md);
        let multi = cx.layout_block(&multi_parsed.blocks[0], 600.0, env, None);
        let multi_fills = multi
            .items()
            .iter()
            .filter(|it| matches!(it, Item::Fill { radius, .. } if *radius >= 4.0))
            .count();
        let multi_links = multi
            .items()
            .iter()
            .filter(|it| matches!(it, Item::Link { .. }))
            .count();
        assert_eq!(multi_fills, 1, "multi-run wikilink should use one fill");
        assert_eq!(multi_links, 1, "multi-run wikilink should use one link");

        // Live reveal keeps `[[` and `]]` syntax markers outside the button with exact source offsets.
        let caret = md.find("目标").unwrap() + 3;
        let raw = Raw::new(Arc::from(md), 0..md.len(), md.len(), caret, true, None);
        let revealed = cx.layout_block(&parsed.blocks[0], 600.0, env, Some(&raw));
        let rev_items = revealed.items();
        let rev_fill = rev_items
            .iter()
            .find_map(|it| match it {
                Item::Fill { rect, radius, .. } if *radius >= 4.0 => Some(*rect),
                _ => None,
            })
            .expect("revealed wikilink button fill");
        let open_pos = rev_items
            .iter()
            .find_map(|it| match it {
                Item::Text {
                    x,
                    text,
                    span: Some(span),
                    ..
                } if text.as_ref() == "[[" => {
                    Some((*x + span.advances.iter().sum::<f32>(), span.source))
                }
                _ => None,
            })
            .expect("revealed opening [[");
        let close_pos = rev_items
            .iter()
            .find_map(|it| match it {
                Item::Text {
                    x,
                    text,
                    span: Some(span),
                    ..
                } if text.as_ref() == "]]" => Some((*x, span.source)),
                _ => None,
            })
            .expect("revealed closing ]]");
        assert!(
            open_pos.0 <= rev_fill.x + 0.5,
            "opening [[ ({}) must stay outside button ({})",
            open_pos.0,
            rev_fill.x
        );
        assert!(
            close_pos.0 >= rev_fill.right() - 0.5,
            "closing ]] ({}) must stay outside button right ({})",
            close_pos.0,
            rev_fill.right()
        );
        assert_eq!(open_pos.1, Some(md.find("[[").unwrap() as u32));
        assert_eq!(close_pos.1, Some(md.find("]]").unwrap() as u32));
    });
}

#[test]
fn local_path_links_render_as_buttons_while_anchors_and_web_stay_underlined() {
    let style = plinth_theme::TypesetStyle {
        wikilink_style: plinth_theme::WikilinkStyle::Button,
        ..plinth_theme::TypesetStyle::BUILTIN
    };
    draw_typeset(&(), 0.0, &style, |cx, env| {
        for (md, expected_url, expected_label) in [
            ("[主页.md](./工作台/主页.md)", "./工作台/主页.md", "主页.md"),
            (
                "[技术深研目录](./技术深研/README.md#说明)",
                "./技术深研/README.md#说明",
                "技术深研目录",
            ),
        ] {
            let parsed = plinth_markdown::parse(md);
            let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
            let items = laid.items();
            let fill_rect = items
                .iter()
                .find_map(|it| match it {
                    Item::Fill { rect, radius, .. } if *radius >= 4.0 => Some(*rect),
                    _ => None,
                })
                .expect("path link button fill");
            assert!(
                items.iter().any(|it| matches!(it, Item::Path { .. })),
                "path link should have rounded border: {md}"
            );
            assert!(
                !items.iter().any(
                    |it| matches!(it, Item::Fill { rect, radius, .. } if *radius == 0.0 && rect.h <= 2.5)
                ),
                "path link button must not draw underline: {md}"
            );
            let link = items
                .iter()
                .find_map(|it| match it {
                    Item::Link {
                        rect,
                        target,
                        underline,
                    } if *target == plinth_markdown::LinkTarget::LocalPath(expected_url.into()) => {
                        Some((*rect, *underline))
                    }
                    _ => None,
                })
                .expect("path link hit");
            assert_eq!(link.0, fill_rect);
            assert!(link.1.is_none());

            // Live reveal keeps `[` and `](path)` syntax markers outside the button.
            let caret = md.find(expected_label).unwrap() + 1;
            let raw = Raw::new(Arc::from(md), 0..md.len(), md.len(), caret, true, None);
            let revealed = cx.layout_block(&parsed.blocks[0], 600.0, env, Some(&raw));
            let rev_items = revealed.items();
            let rev_fill = rev_items
                .iter()
                .find_map(|it| match it {
                    Item::Fill { rect, radius, .. } if *radius >= 4.0 => Some(*rect),
                    _ => None,
                })
                .expect("revealed path link fill");
            let open_right = rev_items
                .iter()
                .find_map(|it| match it {
                    Item::Text {
                        x,
                        text,
                        span: Some(span),
                        ..
                    } if text.as_ref() == "[" => Some(*x + span.advances.iter().sum::<f32>()),
                    _ => None,
                })
                .expect("revealed opening [");
            let suffix = &md[md.find("](").unwrap()..];
            let close_left = rev_items
                .iter()
                .find_map(|it| match it {
                    Item::Text { x, text, .. } if text.as_ref() == suffix => Some(*x),
                    _ => None,
                })
                .expect("revealed closing ](...)");
            assert!(open_right <= rev_fill.x + 0.5);
            assert!(close_left >= rev_fill.right() - 0.5);
        }

        for md in ["[节](#heading)", "[Web](https://example.com)"] {
            let parsed = plinth_markdown::parse(md);
            let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
            let items = laid.items();
            assert!(
                !items
                    .iter()
                    .any(|it| matches!(it, Item::Fill { radius, .. } if *radius >= 4.0)),
                "non-path link must not render as a button: {md}"
            );
            assert!(
                items.iter().any(
                    |it| matches!(it, Item::Fill { rect, radius, .. } if *radius == 0.0 && rect.h <= 2.5)
                ),
                "non-path link should remain underlined: {md}"
            );
        }
    });
}

#[test]
fn default_theme_shares_link_ink_and_uses_gray_inline_code() {
    let theme = plinth_theme::Theme::default();
    for (dark, expected_code) in [(false, 0x6C6C6C), (true, 0xB8B8B8)] {
        let variant = theme.variant(dark).unwrap();
        let p = &variant.palette;
        let colors = Colors::from_theme(variant);
        draw_typeset(&(), 0.0, &variant.style, |cx, env| {
            cx.dark = dark;
            cx.colors = colors;
            let md = "[[笔记]] [Web](https://example.com) `code`";
            let parsed = plinth_markdown::parse(md);
            let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
            let items = laid.items();

            let wiki_color = items
                .iter()
                .find_map(|it| match it {
                    Item::Text { text, color, .. } if text.as_ref() == "笔记" => Some(*color),
                    _ => None,
                })
                .expect("wikilink text");
            assert_eq!(wiki_color, p.accent);
            assert_eq!(
                items
                    .iter()
                    .filter(|it| matches!(
                        it,
                        Item::Link {
                            underline: Some(_),
                            ..
                        }
                    ))
                    .count(),
                2
            );
            assert!(!items.iter().any(|it| matches!(it, Item::Fill { radius, .. } if *radius == variant.style.wikilink_radius)));

            let web_color = items
                .iter()
                .find_map(|it| match it {
                    Item::Text { text, color, .. } if text.as_ref() == "Web" => Some(*color),
                    _ => None,
                })
                .expect("web link text");
            assert_eq!(web_color, p.accent);

            let code_color = items
                .iter()
                .find_map(|it| match it {
                    Item::Text { text, color, .. } if text.as_ref() == "code" => Some(*color),
                    _ => None,
                })
                .expect("inline code text");
            assert_eq!(code_color, Color::hex(expected_code));
        });
    }
}

#[test]
fn wikilink_theme_style_and_color_overrides() {
    let md = "[[自定义]]";
    let parsed = plinth_markdown::parse(md);

    // Custom button geometry & colors
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.wikilink_style = plinth_theme::WikilinkStyle::Button;
    style.wikilink_radius = 9.0;
    style.wikilink_border_width = 1.5;
    style.wikilink_padding_x = Some(0.6);
    style.wikilink_padding_y = Some(0.25);
    let mut colors = Colors::new(TEXT, Color::hex(0x666666), Color::hex(0x3975B1), false);
    colors.wikilink_text = Color::hex(0x224466);
    colors.wikilink_bg = Color::hex(0xEEF2F6);
    colors.wikilink_border = Color::hex(0xAABBCC);
    colors.wikilink_hover = Color::hex(0xDDE4EC);
    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.colors = colors;
        let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
        let items = laid.items();
        let fill = items
            .iter()
            .find_map(|it| match it {
                Item::Fill {
                    rect,
                    color,
                    radius,
                } if (*radius - 9.0).abs() < 0.01 => Some((*rect, *color)),
                _ => None,
            })
            .expect("custom wikilink fill");
        assert_eq!(fill.1, Color::hex(0xEEF2F6));
        let path = items
            .iter()
            .find_map(|it| match it {
                Item::Path { width, color, .. } => Some((*width, *color)),
                _ => None,
            })
            .expect("custom wikilink border");
        assert!((path.0 - 1.5).abs() < 0.01);
        assert_eq!(path.1, Color::hex(0xAABBCC));
        let text_x = items
            .iter()
            .find_map(|it| match it {
                Item::Text { x, text, color, .. } if text.as_ref() == "自定义" => {
                    assert_eq!(*color, Color::hex(0x224466));
                    Some(*x)
                }
                _ => None,
            })
            .expect("custom wikilink text");
        let expected_px = (cx.base * 0.6).round();
        assert!(((text_x - fill.0.x) - expected_px).abs() <= 2.5);
    });

    // Pill style renders fill without border path
    let pill_style = plinth_theme::TypesetStyle {
        wikilink_style: plinth_theme::WikilinkStyle::Pill,
        wikilink_radius: 7.0,
        ..plinth_theme::TypesetStyle::BUILTIN
    };
    draw_typeset(&(), 0.0, &pill_style, |cx, env| {
        let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
        let items = laid.items();
        assert!(
            items
                .iter()
                .any(|it| matches!(it, Item::Fill { radius, .. } if (*radius - 7.0).abs() < 0.01))
        );
        assert!(!items.iter().any(|it| matches!(it, Item::Path { .. })));
    });

    // Text style renders without button fill/border and keeps link underline
    let text_style = plinth_theme::TypesetStyle {
        wikilink_style: plinth_theme::WikilinkStyle::Text,
        ..plinth_theme::TypesetStyle::BUILTIN
    };
    draw_typeset(&(), 0.0, &text_style, |cx, env| {
        let laid = cx.layout_block(&parsed.blocks[0], 600.0, env, None);
        let items = laid.items();
        assert!(
            !items
                .iter()
                .any(|it| matches!(it, Item::Fill { radius, .. } if *radius >= 4.0))
        );
        assert!(!items.iter().any(|it| matches!(it, Item::Path { .. })));
        assert!(items.iter().any(
            |it| matches!(it, Item::Fill { rect, radius, .. } if *radius == 0.0 && rect.h <= 2.5)
        ));
    });
}

#[test]
fn body_weight_elevates_strong_and_preserves_code_and_heading() {
    let mut style = plinth_theme::TypesetStyle::BUILTIN;
    style.strong_weight = Some(500);
    let parsed = plinth_markdown::parse("# Title\n\nBody **strong** `code`");
    let mut out = Out::default();
    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.body_weight = Some(450);
        let mut y = 0.0;
        for block in &parsed.blocks {
            y += cx.block(block, 0.0, y, 600.0, env, &mut out).height;
        }
    });
    let weights: Vec<(&str, Option<u16>)> = out
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text { text, faux, .. } => Some((text.as_ref(), faux.weight)),
            _ => None,
        })
        .collect();
    assert_eq!(
        weights
            .iter()
            .find(|(t, _)| t.contains("Title"))
            .map(|(_, w)| *w),
        Some(Some(650))
    );
    assert_eq!(
        weights
            .iter()
            .find(|(t, _)| t.contains("Body"))
            .map(|(_, w)| *w),
        Some(Some(450))
    );
    assert_eq!(
        weights
            .iter()
            .find(|(t, _)| t.contains("strong"))
            .map(|(_, w)| *w),
        Some(Some(600))
    );
    assert_eq!(
        weights
            .iter()
            .find(|(t, _)| t.contains("code"))
            .map(|(_, w)| *w),
        Some(None)
    );
}

#[test]
fn wrapping_keeps_trailing_space_selectable_at_the_column_edge() {
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let text = "alpha beta";
        let doc = plinth_markdown::parse(text);
        let raw = Raw::new(text.into(), 0..text.len(), text.len(), 1, true, None);
        let full = cx.layout_block(&doc.blocks[0], 600., env, None);
        let (prefix, space) = match &full.items()[0] {
            Item::Text { span: Some(s), .. } => (s.x_at(5), s.advances[5]),
            _ => panic!("missing text"),
        };
        for focus in [None, Some(&raw)] {
            for slack in [0., space * 0.5, space] {
                let width = prefix + slack;
                let laid = cx.layout_block(&doc.blocks[0], width, env, focus);
                assert_eq!(laid.text(), full.text());
                assert_eq!(laid.lines().len(), 2);
                let Item::Text {
                    text: first,
                    span: Some(s),
                    ..
                } = &laid.items()[0]
                else {
                    panic!()
                };
                assert_eq!(&**first, "alpha ");
                assert!((s.x_at(5) - prefix).abs() < 0.01);
                assert!(
                    s.x_at(6) <= prefix + slack.max(1.) + 0.01,
                    "{width} {:?}",
                    s.advances
                );
                assert!(s.x_at(6) > s.x_at(5));
                for k in [5, 6] {
                    assert_eq!(s.cluster_at_x(first, s.x_at(k)), k);
                    assert_eq!(s.source_of(first, k), Some(k));
                }
            }
        }
    });
}

#[test]
fn wrapping_prefers_separators_only_when_forced_to_split_long_tokens() {
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for (md, prefix) in [
            (
                "`workspace.preview.markdown.rendering.minimumColumnWidth`",
                "workspace.preview.",
            ),
            (
                "docs/markdown/editor/selection-and-caret.md",
                "docs/markdown/",
            ),
            (
                "<https://example.org/guide/markdown/long-document>",
                "https://example.org/",
            ),
        ] {
            let doc = plinth_markdown::parse(md);
            let full = cx.layout_block(&doc.blocks[0], 1200., env, None);
            let end = full
                .items()
                .iter()
                .find_map(|item| match item {
                    Item::Text {
                        x,
                        text,
                        span: Some(s),
                        ..
                    } if text.starts_with(prefix) => Some(x + s.x_at(prefix.len() + 5)),
                    _ => None,
                })
                .unwrap();
            let narrow = cx.layout_block(&doc.blocks[0], end, env, None);
            assert_eq!(narrow.text(), full.text());
            let row = &narrow.lines()[0];
            let first: String = narrow.text().chars().take(row.chars.end).collect();
            assert_eq!(first, prefix, "{md}");
        }
    });
}

#[test]
fn mixed_script_gap_is_smaller_than_a_space_and_disappears_at_wrap() {
    draw_typeset(&(), 0., &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        let mut first_row = |text: &str, width: f32| {
            let doc = plinth_markdown::parse(text);
            let laid = cx.layout_block(&doc.blocks[0], width, env, None);
            assert_eq!(laid.text(), format!("{text}\n"));
            let Item::Text {
                span: Some(span), ..
            } = &laid.items()[0]
            else {
                panic!("missing text")
            };
            (span.x_at(1), span.x_at(2), laid.lines().len())
        };
        let (han, _, _) = first_row("中", 500.);
        let (auto, _, _) = first_row("中A", 500.);
        let (before, manual, _) = first_row("中 A", 500.);
        assert!((han - before).abs() < 0.01 && han < auto && auto < manual);
        let (wrapped, _, rows) = first_row("中A", han + 0.1);
        assert_eq!(rows, 2);
        assert!((wrapped - han).abs() < 0.01);
    });
}

#[test]
fn leading_quote_blanks_are_not_counted_again_as_trailing_rows() {
    for eol in ["\n", "\r\n"] {
        for prefix in [">", "> ", "> > "] {
            let start = 2 + eol.len();
            let text = format!("> {eol}{prefix}{eol}> 正文");
            let caret = start + prefix.len();
            for hide in [false, true] {
                let raw = Raw::new(
                    text.as_str().into(),
                    0..text.len(),
                    text.len(),
                    caret,
                    true,
                    None,
                )
                .with_hide_syntax(hide);
                let shown = raw::reveal(&raw);
                assert_eq!(shown.leading_blanks, [0, start]);
                assert_eq!(shown.trailing, None);
                let [Block::Paragraph(line)] = shown.blocks.as_slice() else {
                    panic!("missing quote body for {text:?}");
                };
                assert!(line.text.ends_with("正文"));
                assert_eq!(
                    line.char_source_of(line.text.find('正').unwrap()),
                    text.find('正')
                );
            }
        }
    }
}

#[test]
fn reusing_a_paragraph_distinguishes_composition_from_identical_literal_text() {
    let draft = plinth_markdown::reveal::draft_heading(
        "# 标题测~~rust",
        Some("# 标题测".len()),
        Some("z"),
        Default::default(),
    )
    .unwrap();
    let committed = plinth_markdown::reveal::draft_heading(
        "# 标题测z~~rust",
        Some("# 标题测z".len()),
        None,
        Default::default(),
    )
    .unwrap();
    let rule = plinth_markdown::reveal::reveal("", Some(0), Some("zhong"), false);
    let plain = plinth_markdown::reveal::reveal("zhong", Some(5), None, false);
    draw_typeset(&(), 0., &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        for (marked, literal, shown) in [
            (&draft, &committed, "# 标题测z~~rust"),
            (&rule, &plain, "zhong"),
        ] {
            for preedit in [true, false, true, true, false] {
                let block = if preedit { marked } else { literal };
                let laid = cx.layout_block(block, 600., env, None);
                assert_eq!(laid.text().trim_end(), shown);
                let visible = laid.items().iter().any(
                    |item| matches!(item, Item::Text { span: Some(span), .. } if span.preedit),
                );
                assert_eq!(visible, preedit, "{shown}");
                assert_eq!(
                    laid.has_preedit(),
                    visible,
                    "{shown} 的组字标记必须跟随字形"
                );
            }
        }
    });
}

#[test]
fn mermaid_styled_paths_survive_subgraph_layout() {
    let source = "```mermaid\nflowchart LR\nsubgraph g[Group]\nA --> B\nend\nB --> C\nlinkStyle 0,1 stroke:#2244aa,stroke-width:3px\nstyle C stroke:#cc4422,stroke-width:2px\n```\n";
    let laid = lay(source, 720.);
    let strokes = |rgb, w: f32| {
        laid[0].0.items.iter().filter(|item| matches!(item.unwrapped(),
        Item::Path {color, width, ..} if *color == Color::hex(rgb) && (*width - w).abs() < 0.01
    )).count()
    };
    assert!(strokes(0x2244aa, 3.0_f32) >= 2);
    assert!(strokes(0xcc4422, 2.0_f32) >= 1);
}

#[test]
fn math_rules_use_stroked_lines_even_for_thin_arrays() {
    let laid = lay(
        "$$\n\\begin{array}{|c||r|}\\hline a&b\\\\\\hline c&d\\\\\\hline\\end{array}\n$$\n",
        400.,
    );
    let mut horizontal = 0;
    let mut vertical = 0;
    for item in &laid[0].0.items {
        if let Item::Path { strokes, width, .. } = item.unwrapped() {
            assert!(*width > 0.);
            for stroke in strokes.iter() {
                if let plinth_render::Stroke::Line(x, y, u, v) = *stroke {
                    horizontal += usize::from(y == v && x != u);
                    vertical += usize::from(x == u && y != v);
                }
            }
        }
    }
    assert_eq!((horizontal, vertical), (3, 4));
}
