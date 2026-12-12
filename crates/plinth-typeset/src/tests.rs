//! 排版的测试：折行、标题、表格、任务列表、代码块和链接排出的项。

use super::*;
use plinth_render::Renderer;

/// 正文颜色。
const TEXT: Color = Color::hex(0x202020);
/// 语法标记的颜色：与正文不同，用于确认代码已着色。
const TOKEN: Color = Color::hex(0x0000ff);

/// 以宽 `width`（逻辑像素）、正文字号 16 排版 `markdown`，返回各顶层块排出的内容和高度。
fn lay(markdown: &str, width: f32) -> Vec<(Out, f32)> {
    lay_with_spacing(markdown, width, 0.0)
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

fn lay_with_spacing(markdown: &str, width: f32, letter_spacing: f32) -> Vec<(Out, f32)> {
    lay_themed(
        markdown,
        width,
        letter_spacing,
        &plinth_theme::TypesetStyle::BUILTIN,
    )
}

fn lay_themed(
    markdown: &str,
    width: f32,
    letter_spacing: f32,
    style: &plinth_theme::TypesetStyle,
) -> Vec<(Out, f32)> {
    lay_with_options(markdown, width, letter_spacing, style, &())
}

fn lay_with_images(markdown: &str, width: f32, images: &dyn ImageMetrics) -> Vec<(Out, f32)> {
    lay_with_options(
        markdown,
        width,
        0.0,
        &plinth_theme::TypesetStyle::BUILTIN,
        images,
    )
}

fn lay_with_options(
    markdown: &str,
    width: f32,
    letter_spacing: f32,
    style: &plinth_theme::TypesetStyle,
    images: &dyn ImageMetrics,
) -> Vec<(Out, f32)> {
    let parsed = plinth_markdown::parse(markdown);
    let mut laid = Vec::new();
    draw_typeset(images, letter_spacing, style, |cx, env| {
        for block in &parsed.blocks {
            let mut out = Out::default();
            let flow = cx.block(block, 0.0, 0.0, width, env, &mut out);
            laid.push((out, flow.height));
        }
    });
    laid
}

pub(super) fn draw_typeset(
    images: &dyn ImageMetrics,
    letter_spacing: f32,
    style: &plinth_theme::TypesetStyle,
    draw: impl FnOnce(&mut Cx<'_, '_>, Env),
) {
    let mut renderer =
        Renderer::offscreen(800.0, 600.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    let toggled = HashSet::new();
    let mut memo = Memo::default();
    let image_path = |url: &str| Some(PathBuf::from(url));
    let mut draw = Some(draw);
    renderer.draw(|frame| {
        let accent = Color::hex(0x3574f0);
        let mut cx = Cx {
            style,
            frame,
            base: 16.0,
            line_height: BODY_LINE,
            paragraph_gap: PARAGRAPH_GAP,
            letter_spacing,
            token: &|_| TOKEN,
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
            cell: None,
            preedit: false,
            line_numbers: false,
            tall: f32::INFINITY,
            horizontal_scroll: true,
            repeat: 0,
            table_widths: None,
            base_embeds: None,
            toggles: HashMap::new(),
        };
        if let Some(draw) = draw.take() {
            draw(
                &mut cx,
                Env {
                    color: TEXT,
                    depth: 0,
                    strike: false,
                },
            );
        }
    });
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

/// 返回不同基线的个数，即文字的行数。
fn lines(out: &Out) -> usize {
    let mut baselines: Vec<i32> = texts(out).iter().map(|t| t.0.round() as i32).collect();
    baselines.sort_unstable();
    baselines.dedup();
    baselines.len()
}

#[test]
fn paragraphs_wrap_to_the_width() {
    let text = "word ".repeat(60);
    let wide = lay(&text, 4000.0);
    let narrow = lay(&text, 200.0);
    assert_eq!(lines(&wide[0].0), 1);
    assert!(lines(&narrow[0].0) > 3, "{}", lines(&narrow[0].0));
    // 行数增加时高度随之增加。
    assert!(narrow[0].1 > wide[0].1 * 3.0);
}

#[test]
fn headings_are_larger_than_body_text_and_record_anchors() {
    let laid = lay("# Getting Started\n\nbody\n", 600.0);
    let (heading, body) = (&laid[0].0, &laid[1].0);
    assert!(texts(heading)[0].1 > texts(body)[0].1);
    assert_eq!(heading.anchors.len(), 1);
    assert_eq!(heading.anchors[0].0, "getting-started");
    assert!(body.anchors.is_empty());
}

#[test]
fn tables_report_their_columns_and_rows() {
    let laid = lay(
        "| a | b | c |\n|---|---|---|\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n",
        600.0,
    );
    let table = laid[0].0.items.iter().find_map(|item| match item {
        Item::Table {
            rect, cols, rows, ..
        } => Some((*rect, cols.clone(), rows.clone())),
        _ => None,
    });
    let (rect, cols, rows) = table.expect("表格排出一个 `Item::Table`");
    assert_eq!((cols.len(), rows.len()), (3, 3));
    // 各列都有宽度，合计不超过表格的宽度；表格不超过可用宽度。
    assert!(cols.iter().all(|&w| w > 0.0));
    assert!(cols.iter().sum::<f32>() <= rect.w + 1.0);
    assert!(rect.w <= 600.0);
    assert!(laid[0].0.scrolls.is_empty());
}

#[test]
fn tables_wider_than_the_text_scroll_sideways() {
    let cell = "a-long-unbreakable-cell-value";
    let row = format!("| {} |\n", [cell; 8].join(" | "));
    let rule = format!("|{}\n", "---|".repeat(8));
    let laid = lay(&format!("{row}{rule}{row}"), 300.0);
    assert_eq!(laid[0].0.scrolls.len(), 1);
    assert!(laid[0].0.scrolls[0].max() > 0.0);
}

#[test]
fn focused_empty_table_never_degrades_to_raw_source() {
    let md_src = "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |";
    let parsed = plinth_markdown::parse(md_src);
    let mut renderer =
        Renderer::offscreen(800.0, 600.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    let (images, toggled) = ((), HashSet::new());
    let mut memo = Memo::default();

    // Caret in first empty cell, on delimiter line, and on outer pipe all render Item::Table.
    for caret in [0, 2, md_src.find("---").unwrap(), md_src.len() - 1] {
        let mut raw = Some(Raw::new(
            Arc::from(md_src),
            0..md_src.len(),
            md_src.len(),
            caret,
            false,
            None,
        ));
        let mut laid = Vec::new();
        renderer.draw(|frame| {
            let accent = Color::hex(0x3574f0);
            let mut cx = Cx {
                style: &plinth_theme::TypesetStyle::BUILTIN,
                frame,
                base: 16.0,
                line_height: BODY_LINE,
                paragraph_gap: PARAGRAPH_GAP,
                letter_spacing: 0.0,
                token: &|_| TOKEN,
                surface: Color::hex(0xffffff),
                accent,
                colors: Colors::new(TEXT, Color::hex(0x808080), accent, false),
                dark: false,
                images: &images,
                image_path: &|_| None,
                missing_image: None,
                wanted: Vec::new(),
                memo: &mut memo,
                toggled: &toggled,
                text: String::new(),
                chars: 0,
                raw: raw.take(),
                cell: None,
                preedit: false,
                line_numbers: false,
                tall: f32::INFINITY,
                horizontal_scroll: true,
                repeat: 0,
                table_widths: None,
                base_embeds: None,
                toggles: HashMap::new(),
            };
            let env = Env {
                color: TEXT,
                depth: 0,
                strike: false,
            };
            let mut out = Out::default();
            cx.block(&parsed.blocks[0], 0.0, 0.0, 600.0, env, &mut out);
            laid.push(out);
        });
        let table = laid[0].items.iter().find_map(|item| match item {
            Item::Table {
                rect, cols, rows, ..
            } => Some((*rect, cols.len(), rows.len())),
            _ => None,
        });
        let (rect, cols, rows) = table.expect("table must stay rendered as Item::Table");
        assert_eq!((cols, rows), (3, 3));
        assert!(
            rect.w > 500.0,
            "empty table should span content width, got {}",
            rect.w
        );
    }
}

#[test]
fn wide_text_only_tables_fill_width_by_default_and_scroll_with_custom_widths() {
    let cell = "alpha beta gamma delta epsilon zeta";
    let markdown = format!("| A | B | C |\n|---|---|---|\n| {cell} | {cell} | {cell} |\n");
    let narrow = lay(&markdown, 340.0);
    assert_eq!(narrow[0].0.scrolls.len(), 1);
    let laid = lay(&markdown, 470.0);
    let out = &laid[0].0;
    assert!(
        out.scrolls.is_empty(),
        "default table should wrap to full content width without horizontal scroll"
    );
    let (rect, col_count) = out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Table { rect, cols, .. } => Some((*rect, cols.len())),
            _ => None,
        })
        .expect("expected a table item");
    assert!(
        (rect.w - 470.0).abs() <= 1.0,
        "expected default table to span full width 470.0, got {}",
        rect.w
    );
    assert_eq!(col_count, 3);

    let parsed = plinth_markdown::parse(&markdown);
    const CUSTOM: [f32; 3] = [360.0, 360.0, 360.0];
    let mut custom_out = Out::default();
    draw_typeset(
        &(),
        0.0,
        &plinth_theme::TypesetStyle::default(),
        |cx, env| {
            cx.table_widths = Some(&CUSTOM);
            cx.block(&parsed.blocks[0], 0.0, 0.0, 340.0, env, &mut custom_out);
        },
    );
    assert_eq!(custom_out.scrolls.len(), 1);
    assert_eq!(
        lines(&custom_out),
        2,
        "widened cells should each fit on one line"
    );
}

#[test]
fn short_columns_do_not_bloat_to_force_horizontal_scroll() {
    let markdown = "| ID | St | Tag | Description |\n|---|---|---|---|\n| 1 | OK | a | Some longer description text that wraps cleanly inside the remaining space |\n";
    let laid = lay(markdown, 420.0);
    let out = &laid[0].0;
    assert!(
        out.scrolls.is_empty(),
        "short columns should keep natural width so long column wraps without horizontal scroll"
    );
    let cols = out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Table { cols, .. } => Some(cols.clone()),
            _ => None,
        })
        .expect("expected a table item");
    assert!(
        cols[0] < 80.0 && cols[1] < 80.0 && cols[2] < 80.0,
        "short columns should not be inflated to 10 * font_size: {cols:?}"
    );
}

#[test]
fn task_list_items_have_checkboxes() {
    let laid = lay("- [x] done\n- [ ] todo\n", 600.0);
    let checks: Vec<bool> = laid[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Check { checked, .. } => Some(*checked),
            _ => None,
        })
        .collect();
    assert_eq!(checks, [true, false]);
}

#[test]
fn code_blocks_keep_their_text_and_are_highlighted() {
    let laid = lay("```rust\nfn main() {}\n```\n", 600.0);
    let out = &laid[0].0;
    let code = out.items.iter().find_map(|item| match item {
        Item::Code { text, diagram, .. } => Some((text.to_string(), *diagram)),
        _ => None,
    });
    let (text, diagram) = code.expect("代码块排出一个 `Item::Code`");
    assert!(text.contains("fn main() {}"), "{text:?}");
    assert!(!diagram);
    // 关键字按语法标记的颜色绘制。
    assert!(texts(out).iter().any(|t| t.2 == TOKEN));
}

#[test]
fn links_cover_their_text() {
    let laid = lay("see [the site](https://example.com) for more\n", 600.0);
    let link = laid[0].0.items.iter().find_map(|item| match item {
        Item::Link { rect, url, .. } => Some((*rect, url.to_string())),
        _ => None,
    });
    let (rect, url) = link.expect("链接排出一个 `Item::Link`");
    assert_eq!(url, "https://example.com");
    assert!(rect.w > 0.0 && rect.h > 0.0);
}

#[test]
fn external_link_icons_are_clickable_but_not_part_of_the_text() {
    let laid = lay(
        "[external](https://example.org) [internal](./note.md) [[note|wiki]]\n",
        600.0,
    );
    let out = &laid[0].0;
    let shown = texts(out);
    assert_eq!(
        shown.iter().map(|item| item.3.trim()).collect::<Vec<_>>(),
        ["external", "internal", "wiki"]
    );
    let mut icons = out.items.iter().filter_map(|item| match item {
        Item::Path { rect, .. } => Some(*rect),
        _ => None,
    });
    let icon = icons.next().expect("the web link has its arrow");
    assert!(icons.next().is_none());
    assert!(out.items.iter().any(|item| matches!(item,
        Item::Link { rect, url, .. } if url.as_ref() == "https://example.org"
            && rect.contains(icon.x + icon.w / 2.0, icon.y + icon.h / 2.0)
    )));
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

/// 状态图中往返和并排的连线上的文字不重叠。
#[test]
fn edge_labels_do_not_overlap() {
    let source = "```mermaid\nstateDiagram-v2\n\
        [*] --> queued: 提交通过校验\n\
        [*] --> succeeded: 输入与通过验收的旧任务完全相同（复用结果）\n\
        queued --> running: worker 领取（没有租约）\n\
        running --> queued: 租约过期（worker 失联），重试次数未用完\n\
        queued --> canceled: 取消\n\
        running --> canceled: 心跳发现取消，终止 pi 容器\n\
        queued --> failed: 排队超过截止时间（expired）\n\
        running --> succeeded: 有结果（passed 或 degraded）\n\
        running --> failed: 拿不出结果（input_error / refused / system_error）\n\
        canceled --> [*]\nsucceeded --> [*]\nfailed --> [*]\n```\n";
    let laid = lay(source, 900.0);
    // 按字号估算文字宽度：汉字为一个字号，其余字符为半个字号。
    let boxes: Vec<(String, Rect)> = laid[0]
        .0
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text {
                x,
                baseline,
                text,
                size,
                ..
            } => {
                let w: f32 = text
                    .chars()
                    .map(|c| if c.is_ascii() { size * 0.5 } else { *size })
                    .sum();
                Some((
                    text.to_string(),
                    Rect::new(*x, baseline - size * 0.8, w, *size),
                ))
            }
            _ => None,
        })
        .collect();
    assert!(boxes.iter().any(|(t, _)| t.contains("领取")), "{boxes:?}");
    for (i, (a, ra)) in boxes.iter().enumerate() {
        for (b, rb) in &boxes[i + 1..] {
            let r = ra.inset(1.0, 1.0).intersect(rb.inset(1.0, 1.0));
            assert!(r.w <= 0.0 || r.h <= 0.0, "「{a}」和「{b}」重叠");
        }
    }
}

#[test]
fn cjk_latin_spacing_and_punctuation_squeeze_and_kerning_work_without_mutating_text() {
    // 1. 中西文/数字混排自动加视觉间距，且不修改块文字。
    let collect_text = |items: &[Item]| -> String {
        items
            .iter()
            .filter_map(|it| match it {
                Item::Text { text, .. } => Some(&**text),
                _ => None,
            })
            .collect()
    };
    let mixed = lay("中文Rust版本2026年", 600.0);
    assert_eq!(collect_text(&mixed[0].0.items), "中文Rust版本2026年");
    let mixed_adv: Vec<f32> = mixed[0]
        .0
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Text {
                span: Some(span), ..
            } => Some(span.advances.iter().copied()),
            _ => None,
        })
        .flatten()
        .collect();
    // 字符序：0:中 1:文 2:R 3:u 4:s 5:t 6:版 7:本 8:2 9:0 10:2 11:6 12:年
    assert_eq!(mixed_adv.len(), 13);
    assert!(
        mixed_adv[1] > mixed_adv[0] + 0.5,
        "「文」后接 R 应增加视觉留白: {:?}",
        mixed_adv
    );
    assert!(
        mixed_adv[7] > mixed_adv[6] + 0.5,
        "「本」后接 2 应增加视觉留白: {:?}",
        mixed_adv
    );
    // 手打空格的宽度仍严格大于自动留白，确保输入空格时光标单调推进。
    let spaced = lay("中文 Rust", 600.0);
    let spaced_w: f32 = spaced[0]
        .0
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Text {
                span: Some(span), ..
            } => Some(span.advances.iter().sum::<f32>()),
            _ => None,
        })
        .sum();
    let tight = lay("中文Rust", 600.0);
    let tight_w: f32 = tight[0]
        .0
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Text {
                span: Some(span), ..
            } => Some(span.advances.iter().sum::<f32>()),
            _ => None,
        })
        .sum();
    assert!(
        spaced_w > tight_w + 0.5,
        "手打空格应比自动混排留白更宽: spaced={spaced_w}, tight={tight_w}"
    );

    // 2. 连续全角标点挤压与行首全角开括号挤压。
    let punct = lay("「测试」，（括号）", 600.0);
    assert_eq!(collect_text(&punct[0].0.items), "「测试」，（括号）");
    let first_span = punct[0]
        .0
        .items
        .iter()
        .find_map(|it| match it {
            Item::Text {
                span: Some(span), ..
            } => Some(span),
            _ => None,
        })
        .expect("应有文字段");
    assert!(
        first_span.lead_shift > 2.0,
        "行首全角开括号应启用左移挤压: lead_shift={}",
        first_span.lead_shift
    );
    // 字符序：0:「 1:测 2:试 3:」 4:， 5:（ 6:括 7:号 8:）
    let cjk_w = first_span.advances[1];
    assert!(
        first_span.advances[0] < cjk_w * 0.75,
        "行首「宽度应被挤压: adv0={}, cjk={cjk_w}",
        first_span.advances[0]
    );
    assert!(
        first_span.advances[3] < cjk_w * 0.75,
        "连续标点」，中的」应被挤压: adv3={}, cjk={cjk_w}",
        first_span.advances[3]
    );
    assert!(
        first_span.advances[4] < cjk_w * 0.75,
        "连续标点，（中的，应被挤压: adv4={}, cjk={cjk_w}",
        first_span.advances[4]
    );

    // 3. 拉丁比例字体字偶 kerning（AV / To）在 macOS SFNS 上应使字偶略微收紧。
    #[cfg(target_os = "macos")]
    {
        let kerned = lay("AVATAR To We", 600.0);
        let spans: Vec<&Span> = kerned[0]
            .0
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Text {
                    span: Some(span), ..
                } => Some(span),
                _ => None,
            })
            .collect();
        let alone_a = lay("A", 600.0);
        let a_w = alone_a[0]
            .0
            .items
            .iter()
            .find_map(|it| match it {
                Item::Text {
                    span: Some(span), ..
                } => span.advances.first().copied(),
                _ => None,
            })
            .unwrap();
        assert!(
            spans[0].advances[0] < a_w,
            "AV 字偶应启用负字距调整: kerned_A={} vs alone_A={a_w}",
            spans[0].advances[0]
        );
    }
}

#[test]
fn letter_spacing_changes_wrap_and_keeps_graphemes_and_line_ends_together() {
    let advances = |out: &Out| -> Vec<f32> {
        out.items
            .iter()
            .filter_map(|item| match item {
                Item::Text {
                    span: Some(span), ..
                } => Some(span.advances.iter().copied()),
                _ => None,
            })
            .flatten()
            .collect()
    };
    let wide = |source, spacing| advances(&lay_with_spacing(source, 600.0, spacing)[0].0);
    let source = "中**文**字";
    let normal = wide(source, 0.0);
    let expanded = wide(source, 0.125);
    let compact = wide(source, -0.03125);
    assert_eq!(expanded, [normal[0] + 2.0, normal[1] + 2.0, normal[2]]);
    assert_eq!(compact, [normal[0] - 0.5, normal[1] - 0.5, normal[2]]);

    let normal = wide("👩‍💻字", 0.0);
    let expanded = wide("👩‍💻字", 0.125);
    assert_eq!(expanded, [normal[0], normal[1], normal[2] + 2.0, normal[3]]);
    assert_eq!(wide("`code`", 0.0), wide("`code`", 0.125));

    let word = "甲乙";
    let normal = wide(word, 0.0);
    let width = normal.iter().sum::<f32>();
    let default = lay(word, width);
    let wrapped = lay_with_spacing(word, width, 0.125);
    assert_eq!(lines(&default[0].0), 1);
    assert_eq!(lines(&wrapped[0].0), 2);
    assert_eq!(advances(&wrapped[0].0), normal);
}

#[test]
fn themed_heading_rules_and_emphasis_are_laid_out() {
    use plinth_theme::{HeadingRule, TypesetStyle};

    let mut style = TypesetStyle {
        em_font: true,
        ..TypesetStyle::BUILTIN
    };
    style.headings[0].rule = HeadingRule::Double;
    style.headings[0].weight = Some(650);
    style.headings[1].rule = HeadingRule::None;
    let laid = lay_themed(
        "# Level one\n\n## Level two\n\n*强调字族*\n",
        500.0,
        0.0,
        &style,
    );
    for (index, count) in [(0, 2), (1, 0)] {
        assert_eq!(
            laid[index]
                .0
                .items
                .iter()
                .filter(|item| matches!(item, Item::Fill { .. }))
                .count(),
            count
        );
        assert!(laid[index].0.items.iter().any(|item| matches!(
            item,
            Item::Text {
                font: FontKind::Heading,
                ..
            }
        )));
    }
    assert!(
        laid[0]
            .0
            .items
            .iter()
            .any(|item| matches!(item, Item::Text { faux, .. } if faux.weight == Some(650)))
    );
    assert!(laid[2].0.items.iter().any(|item| matches!(item,
        Item::Text { font: FontKind::BodyEmphasis, faux, .. } if !faux.italic)));
}

#[test]
fn builtin_headings_have_no_bottom_rule() {
    let laid = lay("# H1\n\n## H2\n", 500.0);
    for block in &laid {
        assert_eq!(
            block
                .0
                .items
                .iter()
                .filter(|item| matches!(item, Item::Fill { .. }))
                .count(),
            0
        );
    }
}

#[test]
fn checked_task_item_mutes_and_strikes_first_paragraph_only() {
    let laid = lay("- [x] Done\n  - Nested\n- [ ] Open\n", 500.0);
    let muted = Color::hex(0x808080);
    let text_color = |needle: &str| {
        laid[0].0.items.iter().find_map(|item| match item {
            Item::Text { text, color, .. } if text.contains(needle) => Some(*color),
            _ => None,
        })
    };
    let baseline_of = |needle: &str| {
        laid[0].0.items.iter().find_map(|item| match item {
            Item::Text { text, baseline, .. } if text.contains(needle) => Some(*baseline),
            _ => None,
        })
    };
    assert_eq!(text_color("Done"), Some(muted));
    assert_eq!(text_color("Nested"), Some(TEXT));
    assert_eq!(text_color("Open"), Some(TEXT));

    let done_base = baseline_of("Done").unwrap();
    let open_base = baseline_of("Open").unwrap();
    let has_strike_near = |base: f32, color: Color| {
        laid[0].0.items.iter().any(|item| match item {
            Item::Fill { rect, color: c, .. } => {
                *c == color && rect.y < base && (base - rect.y) < 10.0 && rect.h <= 2.0
            }
            _ => false,
        })
    };
    assert!(has_strike_near(done_base, muted));
    assert!(!has_strike_near(open_base, TEXT));
}

#[test]
fn themed_quotes_tables_and_code_use_variant_geometry() {
    use plinth_theme::{CodeStyle, QuoteStyle, TableStyle, TypesetStyle};

    for (quote, expected) in [
        (QuoteStyle::Bar, 1),
        (QuoteStyle::Plain, 0),
        (QuoteStyle::Tinted, 2),
    ] {
        let style = TypesetStyle {
            quote,
            quote_indent: Some(30.0),
            ..TypesetStyle::BUILTIN
        };
        let laid = lay_themed("> Citation\n", 300.0, 0.0, &style);
        assert_eq!(
            laid[0]
                .0
                .items
                .iter()
                .filter(|item| matches!(item, Item::Fill { .. } | Item::Corners { .. }))
                .count(),
            expected
        );
        assert!(
            laid[0]
                .0
                .items
                .iter()
                .any(|item| matches!(item, Item::Text { x, .. } if *x == 30.0))
        );
    }
    let style = TypesetStyle {
        code: CodeStyle::Outline,
        code_radius: 3.0,
        ..TypesetStyle::BUILTIN
    };
    let laid = lay_themed("```rust\nlet x = 1;\n```\n", 300.0, 0.0, &style);
    assert!(
        laid[0]
            .0
            .items
            .iter()
            .any(|item| matches!(item, Item::Path { .. }))
    );
    assert!(
        laid[0]
            .0
            .items
            .iter()
            .any(|item| matches!(item, Item::Fill { radius, .. } if *radius == 3.0))
    );

    for table in [
        TableStyle::Horizontal,
        TableStyle::Striped,
        TableStyle::GridStriped,
    ] {
        let style = TypesetStyle {
            table,
            ..TypesetStyle::BUILTIN
        };
        let laid = lay_themed(
            "| A | B |\n|---|---|\n| a | b |\n| c | d |\n",
            300.0,
            0.0,
            &style,
        );
        assert_eq!(
            laid[0].0.items.iter().any(
                |item| matches!(item, Item::Fill { rect, .. } if rect.w == 1.0 && rect.h > 1.0)
            ),
            table == TableStyle::GridStriped
        );
        assert_eq!(
            laid[0]
                .0
                .items
                .iter()
                .any(|item| matches!(item, Item::Fill { rect, .. } if rect.h > 10.0)),
            matches!(table, TableStyle::Striped | TableStyle::GridStriped)
        );
    }
}

#[test]
fn extended_headings_lists_tables_and_inline_code_apply_styles() {
    use plinth_theme::{
        DocColors, HeadingAlign, HeadingRule, ListBullet, Rgba, TableStyle, TypesetStyle,
    };

    let mut style = TypesetStyle {
        quote_radius: 9.0,
        inline_code_scale: 0.92,
        table: TableStyle::GridStriped,
        list_bullet: ListBullet::Dash,
        list_indent: Some(2.5),
        list_gap: Some(0.5),
        ..TypesetStyle::BUILTIN
    };
    style.headings[0].align = HeadingAlign::Center;
    style.headings[0].rule = HeadingRule::LeftBar;
    style.headings[1].rule = HeadingRule::LeftBar;

    let accent = Rgba::hex(0x285e50);
    let stripe = Rgba::hex(0xf4f0e8);
    let head_text = Rgba::hex(0x1e4a3d);
    let mut colors = Colors::new(Color::hex(0x222222), Color::hex(0x666666), accent, false);
    colors.elements = DocColors {
        table_stripe: Some(stripe),
        table_head_text: Some(head_text),
        list_marker: Some(accent),
        ..DocColors::default()
    };
    let parsed = plinth_markdown::parse(
        "# Centered\n\n## Ribbon\n\n- one\n- two\n\n`code`\n\n| H | V |\n|---|---|\n| 1 | 2 |\n",
    );
    let mut laid = Vec::new();
    draw_typeset(&(), 0.0, &style, |cx, env| {
        cx.colors = colors;
        for block in &parsed.blocks {
            let mut out = Out::default();
            cx.block(block, 0.0, 0.0, 400.0, env, &mut out);
            laid.push(out);
        }
    });
    // H1 centered short accent bar has narrow width < full 400px.
    assert!(laid[0].items.iter().any(
        |i| matches!(i, Item::Fill { rect, radius, .. } if rect.w < 100.0 && *radius == 1.25)
    ));
    // H2 left bar sits at x=0 with narrow width <= 5px and text shifted right.
    assert!(
        laid[1]
            .items
            .iter()
            .any(|i| matches!(i, Item::Fill { rect, .. } if rect.x == 0.0 && rect.w <= 5.0))
    );
    // List dash bullet uses accent color and custom indent (16 * 2.5 = 40).
    assert!(
        laid[2]
            .items
            .iter()
            .any(|i| matches!(i, Item::Fill { color, .. } if *color == accent))
    );
    assert!(
        laid[2]
            .items
            .iter()
            .any(|i| matches!(i, Item::Text { x, .. } if (*x - 40.0).abs() < 0.01))
    );
    // Inline code uses 16 * 0.92 = 14.72px.
    assert!(
        laid[3]
            .items
            .iter()
            .any(|i| matches!(i, Item::Text { size, .. } if (*size - 16.0 * 0.92).abs() < 0.05))
    );
    // Table has header text override and GridStriped outer Path frame.
    assert!(
        laid[4]
            .items
            .iter()
            .any(|i| matches!(i, Item::Text { color, .. } if *color == head_text))
    );
    assert!(laid[4].items.iter().any(|i| matches!(i, Item::Path { .. })));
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
fn large_images_in_two_column_table_scale_to_fit_without_scrolling() {
    let mut images = HashMap::new();
    images.insert(PathBuf::from("left.png"), ready_image(1920, 1080));
    images.insert(PathBuf::from("right.png"), ready_image(1920, 1080));
    let md = "| Left | Right |\n| :---: | :---: |\n| ![left](left.png) | ![right](right.png) |\n";
    let laid = lay_with_images(md, 760.0, &images);
    let out = &laid[0].0;
    assert!(
        out.scrolls.is_empty(),
        "two-column image grid should fit without horizontal scroll"
    );
    let (rect, cols, rows) = out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Table {
                rect, cols, rows, ..
            } => Some((*rect, cols.clone(), rows.clone())),
            _ => None,
        })
        .expect("table should emit Item::Table");
    assert_eq!(cols.len(), 2);
    assert!(
        rect.w <= 760.0,
        "table width {} exceeded viewport 760.0",
        rect.w
    );
    assert!(
        (cols[0] - cols[1]).abs() <= 1.0,
        "equal images should balance columns: {cols:?}"
    );

    let imgs: Vec<Rect> = out
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(imgs.len(), 2);
    for (col_idx, img) in imgs.iter().enumerate() {
        assert!(
            img.w < cols[col_idx],
            "image width {} should fit inside column {}",
            img.w,
            cols[col_idx]
        );
        assert!(img.w > 200.0, "image width {} should not be crushed", img.w);
        let ratio = img.w / img.h;
        assert!(
            (ratio - 16.0 / 9.0).abs() < 0.05,
            "aspect ratio distorted: {ratio}"
        );
        assert!(
            img.h < rows[1],
            "row height {} must contain image height {}",
            rows[1],
            img.h
        );
    }
    // Second image starts inside second column rather than overlapping the first.
    assert!(
        imgs[1].x >= cols[0],
        "second image x={} overlaps col 0 width={}",
        imgs[1].x,
        cols[0]
    );
}

#[test]
fn small_icons_in_table_keep_natural_size() {
    let mut images = HashMap::new();
    images.insert(PathBuf::from("a.png"), ready_image(32, 32));
    images.insert(PathBuf::from("b.png"), ready_image(32, 32));
    let md = "| A | B |\n|---|---|\n| ![a](a.png) | ![b](b.png) |\n";
    let laid = lay_with_images(md, 600.0, &images);
    let out = &laid[0].0;
    assert!(out.scrolls.is_empty());
    let rect = out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Table { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("expected a table item");
    assert!(
        (rect.w - 600.0).abs() <= 1.0,
        "expected table to expand to full width 600.0, got {}",
        rect.w
    );
    let imgs: Vec<Rect> = out
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(imgs.len(), 2);
    for img in imgs {
        assert_eq!((img.w, img.h), (32.0, 32.0));
    }
}

#[test]
fn mixed_text_and_image_table_keeps_text_compact_and_scales_image() {
    let mut images = HashMap::new();
    images.insert(PathBuf::from("shot.png"), ready_image(1600, 900));
    let md = "| Item | Preview |\n|---|---|\n| ID | ![shot](shot.png) |\n";
    let laid = lay_with_images(md, 760.0, &images);
    let out = &laid[0].0;
    assert!(out.scrolls.is_empty());
    let (rect, cols) = out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Table { rect, cols, .. } => Some((*rect, cols.clone())),
            _ => None,
        })
        .expect("table should emit Item::Table");
    assert!(rect.w <= 760.0);
    assert!(
        cols[0] < 120.0,
        "short text column stayed compact: {}",
        cols[0]
    );
    assert!(
        cols[1] > 500.0,
        "image column got remaining space: {}",
        cols[1]
    );
    let img = out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("image should be emitted");
    assert!(img.w < cols[1]);
    assert!(img.w > 480.0);
}

#[test]
fn property_panel_renders_flat_nested_yaml_and_toggles_cleanly() {
    use plinth_markdown::properties::{self, Header, control::PropertyControl};

    let md = "---\ntitle: Acme\ntoc:\n  levels: [2, 3]\n  numbered: false\npackage:\n  name: acme-md\n  license: MIT\n  exports:\n    targets: [browser, node]\nlinks:\n  - label: GitHub\n    url: https://example.com/gh\n---\n\nBody\n";
    let Header::Valid { fields, .. } = properties::header(md) else {
        panic!("expected valid header");
    };
    let fields_panel = properties::panel(&fields, None, true);
    let source_panel = properties::panel(&fields, Some("title: Acme".into()), true);

    let mut out = Out::default();
    let mut src_out = Out::default();
    draw_typeset(&(), 0.0, &plinth_theme::TypesetStyle::BUILTIN, |cx, env| {
        cx.block(&fields_panel, 0.0, 0.0, 600.0, env, &mut out);
        cx.block(&source_panel, 0.0, 0.0, 600.0, env, &mut src_out);
    });
    let rendered_texts: Vec<&str> = out
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Text { text, .. } => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    for expected in [
        "title", "Acme", "toc", "levels", "numbered", "package", "name", "acme-md", "license",
        "MIT", "exports", "targets", "browser", "node", "links", "label", "url", "1", "GitHub",
    ] {
        assert!(
            rendered_texts.iter().any(|t| t.contains(expected)),
            "missing rendered nested YAML label {expected:?} in {rendered_texts:?}"
        );
    }
    assert!(
        rendered_texts
            .iter()
            .all(|t| !t.contains("复杂 YAML") && !t.contains("Complex YAML")),
        "nested YAML must render cleanly without unsupported fallback: {rendered_texts:?}"
    );
    let source_link = out.items.iter().find_map(|item| match item {
        Item::Control {
            rect,
            handle: PropertyControl::Source,
        } => Some(*rect),
        _ => None,
    });
    let add_link = out.items.iter().find_map(|item| match item {
        Item::Control {
            rect,
            handle: PropertyControl::Add,
        } => Some(*rect),
        _ => None,
    });
    let (source_rect, add_rect) = (
        source_link.expect("SOURCE toggle in fields header"),
        add_link.expect("ADD button in footer"),
    );
    assert!(
        add_rect.y > source_rect.bottom(),
        "ADD footer should sit below header/rows: add={add_rect:?}, source={source_rect:?}"
    );

    assert!(src_out.items.iter().any(|item| matches!(
        item,
        Item::Control {
            handle: PropertyControl::Fields,
            ..
        }
    )));
}

#[test]
fn list_markers_align_near_top_when_item_starts_with_tall_image() {
    let mut images = HashMap::new();
    images.insert(PathBuf::from("pic.png"), ready_image(200, 160));

    let bullet_out = &lay_with_images("- ![](pic.png)\n", 500.0, &images)[0].0;
    let bullet_y = bullet_out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Fill { rect, .. } => Some(rect.y),
            _ => None,
        })
        .expect("bullet dot should exist");
    let img_top = bullet_out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Image { rect, .. } => Some(rect.y),
            _ => None,
        })
        .expect("image should exist");
    assert!(
        bullet_y < img_top + 30.0,
        "bullet should align near top of tall image: bullet_y={bullet_y}, img_top={img_top}"
    );

    let ordered_out = &lay_with_images("1. ![](pic.png)\n", 500.0, &images)[0].0;
    let marker_baseline = ordered_out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Text { text, baseline, .. } if text.as_ref() == "1." => Some(*baseline),
            _ => None,
        })
        .expect("ordered marker should exist");
    assert!(
        marker_baseline < img_top + 30.0,
        "ordered marker should align near top of tall image: marker_baseline={marker_baseline}"
    );

    let task_out = &lay_with_images("- [ ] ![](pic.png)\n", 500.0, &images)[0].0;
    let check_y = task_out
        .items
        .iter()
        .find_map(|item| match item {
            Item::Check { rect, .. } => Some(rect.y),
            _ => None,
        })
        .expect("task checkbox should exist");
    assert!(
        check_y < img_top + 30.0,
        "task checkbox should align near top of tall image: check_y={check_y}"
    );
}

#[test]
fn intra_list_blank_lines_allocate_proportional_height_and_slots() {
    let tight = &lay("- 甲\n- 乙\n", 500.0)[0];
    let one_blank = &lay("- 甲\n\n- 乙\n", 500.0)[0];
    let three_blanks = &lay("- 甲\n\n\n\n- 乙\n", 500.0)[0];

    assert!(tight.0.list_blanks.is_empty());
    assert_eq!(one_blank.0.list_blanks.len(), 1);
    assert_eq!(three_blanks.0.list_blanks.len(), 1);
    assert!(one_blank.1 > tight.1);
    assert!(three_blanks.1 > one_blank.1);
    assert!(three_blanks.0.list_blanks[0].1 > one_blank.0.list_blanks[0].1);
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
fn default_block_margins_align_to_three_rails() {
    let source = concat!(
        "# H\n\n",
        "P\n\n",
        "- bullet\n",
        "- [x] task\n\n",
        "1. ordered\n\n",
        "> quote\n\n",
        "> [!NOTE]\n> callout\n\n",
        "| A | B |\n| - | - |\n| 1 | 2 |\n\n",
        "```\ncode\n```\n",
    );
    let blocks = lay(source, 500.0);
    let first_text_x = |idx: usize, needle: &str| {
        blocks[idx]
            .0
            .items
            .iter()
            .find_map(|item| match item {
                Item::Text { x, text, .. } if text.as_ref().contains(needle) => Some(*x),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {needle:?} in block {idx}"))
    };

    // Rail 0: heading and paragraph sit at x = 0.
    assert!((first_text_x(0, "H") - 0.0).abs() < 0.5);
    assert!((first_text_x(1, "P") - 0.0).abs() < 0.5);

    // Rail 1 (containers): Quote, Callout, Table, and Code inner text all start at 16.0.
    for (idx, needle) in [(4, "quote"), (5, "callout"), (6, "A"), (7, "code")] {
        let x = first_text_x(idx, needle);
        assert!(
            (x - 16.0).abs() < 0.5,
            "expected container text {needle:?} at x=16.0, got {x}"
        );
    }

    // Rail 1 (prefixed lists): bullet, task, and ordered item texts all align at 24.0.
    for (idx, needle) in [(2, "bullet"), (2, "task"), (3, "ordered")] {
        let x = first_text_x(idx, needle);
        assert!(
            (x - 24.0).abs() < 0.5,
            "expected list text {needle:?} at x=24.0, got {x}"
        );
    }

    // Bullet dot center and task checkbox center align visually on Rail 0.
    let dot_cx = blocks[2]
        .0
        .items
        .iter()
        .find_map(|item| match item {
            Item::Fill { rect, .. } => Some(rect.x + rect.w * 0.5),
            _ => None,
        })
        .expect("bullet dot missing");
    let check_cx = blocks[2]
        .0
        .items
        .iter()
        .find_map(|item| match item {
            Item::Check { rect, .. } => Some(rect.x + rect.w * 0.5),
            _ => None,
        })
        .expect("task checkbox missing");
    assert!(
        (dot_cx - check_cx).abs() < 1.5,
        "bullet center ({dot_cx}) and checkbox center ({check_cx}) should align"
    );

    let s = &plinth_theme::TypesetStyle::BUILTIN;
    let m = |b| themed_margins(b, 16.0, PARAGRAPH_GAP, false, s);
    let bs = &plinth_markdown::parse(source).blocks;
    assert!(bs[1..].iter().all(|b| m(b) == (0.0, 8.0)));
    assert_eq!(m(&bs[0]), (20.0, 8.0));
    assert_eq!(m(&Block::Rule(None)), (10.0, 10.0));
}
