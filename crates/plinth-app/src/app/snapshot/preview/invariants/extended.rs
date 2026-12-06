use super::*;

/// 不变量 11：确定性伪随机编辑序列（60 步混合输入、空格、中文、换行、退格、方向键、异步解析）
/// 任何一步都不得崩溃、产生非法 UTF-8 偏移、丢失光标坐标或产出 NaN 滚动值。
#[test]
fn invariant_11_deterministic_random_edit_fuzz() {
    let doc = concat!(
        "# 标题\n\n",
        "第一段 **加粗** 与 *斜体* 文本  \n",
        "第二行含 $R_0$ 与 `code`\n\n",
        "- 列表甲\n",
        "- 列表乙\n\n",
        "> 引用内容\n\n",
        "末尾段落\n",
    );
    let (mut app, dir) = live_doc("inv-11-fuzz", doc);
    put_caret(&mut app, "第一段", true);
    settle(&mut app);

    let enter = Key::Named(NamedKey::Enter);
    let bs = Key::Named(NamedKey::Backspace);
    let left = Key::Named(NamedKey::ArrowLeft);
    let right = Key::Named(NamedKey::ArrowRight);
    let up = Key::Named(NamedKey::ArrowUp);
    let down = Key::Named(NamedKey::ArrowDown);

    let mut state: u64 = 0x5EED_CAFE_BABE_1234;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 33) as usize
    };

    let mut violations = Vec::new();
    for step in 0..60 {
        // 交替模拟即时内联解析与慢速异步解析。
        app.preview.markdown.cost = Some(std::time::Duration::from_millis(if step % 3 == 0 {
            20
        } else {
            0
        }));

        match next() % 11 {
            0 => app.run(plinth_editor::Command::Insert(" ".into())),
            1 => app.run(plinth_editor::Command::Insert("a".into())),
            2 => app.run(plinth_editor::Command::Insert("中".into())),
            3 => {
                if !app.markdown_key(&enter, false) {
                    app.run(plinth_editor::Command::Insert("\n".into()));
                }
            }
            4 => {
                if !app.markdown_key(&bs, false) {
                    app.run(plinth_editor::Command::Backspace { word: false });
                }
            }
            5 => {
                if !app.markdown_key(&left, false) {
                    app.run(plinth_editor::Command::MoveLeft {
                        extend: false,
                        word: false,
                    });
                }
            }
            6 => {
                if !app.markdown_key(&right, false) {
                    app.run(plinth_editor::Command::MoveRight {
                        extend: false,
                        word: false,
                    });
                }
            }
            7 => {
                app.markdown_key(&up, false);
            }
            8 => {
                app.markdown_key(&down, false);
            }
            9 => app.run(plinth_editor::Command::Insert("**".into())),
            _ => {
                // 偶尔强制追平后台解析。
                settle(&mut app);
            }
        }
        paint(&mut app);

        let text = doc_text(&app);
        let Some(src) = app.live_caret_source() else {
            violations.push(format!("step {step}: live_caret_source 为 None"));
            break;
        };
        if src > text.len() || !text.is_char_boundary(src) {
            violations.push(format!(
                "step {step}: 非法光标字节偏移 src={src}, len={}",
                text.len()
            ));
            break;
        }
        match caret_xyh(&app) {
            Some((x, y, h)) => {
                if !x.is_finite() || !y.is_finite() || !h.is_finite() || x < -1.0 || h < 10.0 {
                    violations.push(format!(
                        "step {step}: 异常光标几何 ({x:.1},{y:.1},{h:.1}), src={src}"
                    ));
                }
            }
            None => {
                violations.push(format!(
                    "step {step}: caret_point 为 None (src={src}, doc={text:?})"
                ));
            }
        }
        let scroll = app.preview.markdown.scroll();
        if !scroll.is_finite() || scroll < 0.0 {
            violations.push(format!("step {step}: 非法滚动值 scroll={scroll}"));
        }
    }

    std::fs::remove_dir_all(dir).unwrap();
    assert!(
        violations.is_empty(),
        "不变量 11（60 步随机编辑 fuzz）发现 {} 处违背:\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 不变量 12：长文档（含 YAML、[TOC]、脚注与数百行正文）在全文解析耗时超预算的情况下，
/// 常规正文/列表/引用/表格编辑必须通过块级增量重解析在首帧同步完成（`is_checked == true`），
/// 无需等待后台线程，且结果与全文解析完全一致。
#[test]
fn invariant_12_long_doc_edits_stay_synchronous_via_incremental_reparse() {
    let mut doc = String::from(concat!(
        "---\n",
        "title: 传染病动力学长文档\n",
        "---\n\n",
        "# 传染病动力学入门\n\n",
        "[TOC]\n\n",
        "第一段正文内容，包含 **加粗** 与 $R_0$。\n\n",
        "- 列表甲\n",
        "- 列表乙\n\n",
        "> 引用内容\n\n",
        "| 列一 | 列二 |\n",
        "|---|---|\n",
        "| 甲 | 乙 |\n\n",
    ));
    for i in 1..=60 {
        doc.push_str(&format!(
            "第 {i} 段常规正文内容，用于拉长文档规模并验证块级局部增量重解析的同步响应。\n\n"
        ));
    }
    doc.push_str("带脚注[^km]的尾段。\n\n[^km]: Kermack & McKendrick (1927)。\n");

    let (mut app, dir) = live_doc("inv-12-incremental-sync", &doc);
    // 模拟长文档整篇解析耗时 25ms（远超 4ms INLINE_PARSE 预算）。
    app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));

    let enter = Key::Named(NamedKey::Enter);
    for (name, needle, insert) in [
        ("正文输入", "第一段正文内容", " 同步增量"),
        ("列表输入", "列表甲", " 增量"),
        ("引用输入", "引用内容", " 续写"),
        ("表格输入", "甲", " 数值"),
    ] {
        put_caret(&mut app, needle, true);
        paint(&mut app);
        app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
        app.run(plinth_editor::Command::Insert(insert.into()));
        // 只绘制 1 帧，不调用 wait_for_markdown / settle！
        paint(&mut app);
        let rev = app.editor.active().unwrap().revision;
        assert!(
            app.preview.markdown.is_checked(rev),
            "[{name}] 长文档常规输入未通过增量重解析同步完成（仍退回后台异步解析）"
        );
        // 验证增量解析出的 Markdown 与全文解析逐字段一致。
        let inc = app
            .preview
            .markdown
            .session
            .parsed
            .as_ref()
            .unwrap()
            .as_ref()
            .clone();
        let full = plinth_preview::markdown::parse(&doc_text(&app));
        assert_eq!(inc, full, "[{name}] 增量解析结果与全文解析存在差异");
    }

    // 段落内回车拆段同样走增量同步完成。
    put_caret(&mut app, "第一段正文内容", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
    assert!(app.markdown_key(&enter, false));
    paint(&mut app);
    let rev = app.editor.active().unwrap().revision;
    assert!(
        app.preview.markdown.is_checked(rev),
        "[拆段] 长文档回车拆段未通过增量重解析同步完成"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

/// 不变量 13：非侵入式装饰层（批注高亮与 AI 幽灵补全挂件）不污染文档正文与撤销历史，
/// 在上方持续编辑后自动随原文精确平移并产出有效的视图几何。
#[test]
fn invariant_13_decoration_layer_anchors_and_tracks_edits() {
    use plinth_richtext::{Decoration, DecorationId, DecorationLayer, MarkStyle, WidgetStyle};

    let doc = "第一段前言。\n\n第二段讨论**基本再生数**的含义。\n\n尾段。\n";
    let (mut app, dir) = live_doc("inv-13-decorations", doc);
    let target = "基本再生数";
    let target_start = doc.find(target).unwrap();
    let target_range = target_start..target_start + target.len();
    let ghost_at = doc.find("的含义").unwrap() + "的含义".len();

    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(1),
            DecorationLayer::Annotation,
            plinth_richtext::ByteOffset::range(target_range),
            MarkStyle::Background(plinth_render::Color::hex(0xfff2a8).alpha(0.5)),
        ));
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::inline_widget(
            DecorationId(2),
            DecorationLayer::AiPreview,
            plinth_richtext::ByteOffset(ghost_at),
            "（建议补充数学推导）",
            WidgetStyle {
                color: plinth_render::Color::hex(0x7c8696),
                background: None,
                italic: true,
            },
        ));
    paint(&mut app);

    // 在装饰上方插入新文本与新段落：装饰锚点必须自动同步平移到新位置。
    put_caret(&mut app, "第一段前言。", true);
    let inserted = " 新增说明文字\n\n插入的中间段";
    app.run(plinth_editor::Command::Insert(inserted.into()));
    paint(&mut app);

    let now_text = doc_text(&app);
    assert!(
        !now_text.contains("建议补充数学推导"),
        "行内虚文字不得写入原文"
    );
    let expected_start = now_text.find(target).unwrap();
    let expected_range = expected_start..expected_start + target.len();
    let expected_ghost = now_text.find("的含义").unwrap() + "的含义".len();

    let dec_mark = app
        .preview
        .markdown
        .session
        .decorations
        .get(DecorationId(1))
        .expect("应存在批注装饰");
    let dec_ghost = app
        .preview
        .markdown
        .session
        .decorations
        .get(DecorationId(2))
        .expect("应存在行内挂件装饰");
    assert_eq!(app.preview.markdown.session.decorations.len(), 2);
    assert_eq!(
        dec_mark.range,
        plinth_richtext::ByteOffset::range(expected_range),
        "批注锚点未随上方编辑精确平移"
    );
    assert_eq!(
        dec_ghost.range,
        plinth_richtext::ByteOffset::range(expected_ghost..expected_ghost),
        "AI 预览挂件锚点未随上方编辑精确平移"
    );

    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let rects = laid.mark_rects(plinth_richtext::ByteOffset::raw_range(&dec_mark.range));
    assert!(
        !rects.is_empty() && rects[0].w > 20.0,
        "装饰投影矩形无效: {rects:?}"
    );
    assert!(
        laid.inline_widget_point(dec_ghost.range.start.0).is_some(),
        "行内挂件锚点坐标缺失"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

/// 不变量 14：可编辑预览的查找匹配高亮与断链诊断统一走非侵入式装饰层，
/// 查找关闭或断链修复后自动清理，不污染批注或 AI 预览等其他装饰层。
#[test]
fn invariant_14_search_and_broken_links_route_through_decorations() {
    use plinth_richtext::{Decoration, DecorationId, DecorationLayer, MarkStyle};

    let doc = "# 标题\n\n第一段含[好链接](short.rs)与[坏链接](missing.md)，再次提到链接。\n";
    let (mut app, dir) = live_doc("inv-14-search-diag", doc);
    // 放一条用户批注，验证 Search / Diagnostic 刷新不会误删其他层。
    let note_start = doc.find("第一段").unwrap();
    app.preview
        .markdown
        .session
        .decorations
        .upsert(Decoration::mark(
            DecorationId(1),
            DecorationLayer::Annotation,
            plinth_richtext::ByteOffset::range(note_start..note_start + "第一段".len()),
            MarkStyle::Background(plinth_render::Color::hex(0xfff2a8).alpha(0.5)),
        ));
    paint(&mut app);

    // 14a. 断链 `[坏链接](missing.md)` 自动进入 Diagnostic 层，`short.rs` 有效不进入。
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Diagnostic),
        1,
        "预期恰好 1 条断链诊断装饰"
    );
    let diag = app
        .preview
        .markdown
        .session
        .decorations
        .in_layer(DecorationLayer::Diagnostic)
        .next()
        .unwrap();
    let expected_bad = doc.find("坏链接").unwrap();
    assert_eq!(
        diag.range,
        plinth_richtext::ByteOffset::range(expected_bad..expected_bad + "坏链接".len()),
        "断链诊断装饰锚点应精确覆盖链接文字"
    );

    // 14b. 打开查找条搜索「链接」：所有匹配自动同步到 Search 层。
    app.open_search(false);
    app.bars.find.input.set_text("链接");
    app.bars.search.set_query("链接");
    app.search_changed();
    paint(&mut app);
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Search),
        3,
        "搜索「链接」应在 Search 装饰层产出 3 条匹配"
    );
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Annotation),
        1,
        "刷新 Search 层不得清除 Annotation 层"
    );

    // 关闭查找条后 Search 层自动清空，Annotation 与 Diagnostic 不受影响。
    app.close_search();
    paint(&mut app);
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Search),
        0,
        "关闭查找条后 Search 装饰层应清空"
    );

    // 14c. 目标文件创建并清空链接校验缓存后，Diagnostic 层自动清零。
    std::fs::write(dir.join("missing.md"), "").unwrap();
    app.preview.markdown.links.clear();
    paint(&mut app);
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Diagnostic),
        0,
        "断链修复后 Diagnostic 装饰层应自动清除"
    );
    assert_eq!(
        app.preview
            .markdown
            .session
            .decorations
            .layer_len(DecorationLayer::Annotation),
        1,
        "刷新 Diagnostic 层不得清除 Annotation 层"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

/// 不变量 15：块级虚拟挂件（`BlockWidget`）在排版流中准确预留纵向空间并支持命中查询，
/// 不修改 Markdown 原文或撤销栈；上下段落的光标、点击定位与移除后的几何还原全部严格一致。
#[test]
fn invariant_15_block_widget_reserves_layout_slot_and_preserves_geometry() {
    use plinth_richtext::{Decoration, DecorationId, DecorationLayer, WIDGET_GAP};

    let doc = "第一段正文内容。\n\n第二段正文内容。\n\n第三段正文内容。\n";
    let (mut app, dir) = live_doc("inv-15-block-widget", doc);
    paint(&mut app);

    let baseline_height = app.preview.markdown.session.layout.as_ref().unwrap().height;
    let baseline_top1 = app.preview.markdown.session.layout.as_ref().unwrap().top(1);
    let baseline_top2 = app.preview.markdown.session.layout.as_ref().unwrap().top(2);

    // 在第二段下方挂载一个高 64px 的 AI 修订建议虚拟卡片。
    let p2_at = doc.find("第二段").unwrap();
    let card_h = 64.0;
    app.preview.markdown.session.decorations.upsert(
        Decoration::block_widget(
            DecorationId(101),
            DecorationLayer::AiPreview,
            plinth_richtext::ByteOffset(p2_at),
            "ai-suggest-1",
            card_h,
            true,
        )
        .with_label("AI 建议：精简第二段表述"),
    );
    paint(&mut app);

    // 原文与撤销栈完全未被触碰。
    assert_eq!(doc_text(&app), doc, "挂载块级虚拟挂件不得改写原文");

    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert_eq!(laid.widget_count(), 1);
    let w = laid.widget_by_id(DecorationId(101)).unwrap();
    assert_eq!(w.block, Some(1));
    assert!((w.rect.h - card_h).abs() < 0.01);
    let expected_shift = card_h + WIDGET_GAP;
    assert!(
        (laid.top(1) - baseline_top1).abs() < 0.5,
        "挂载在第二段下方的卡片不应移动第二段自身"
    );
    assert!(
        (laid.top(2) - (baseline_top2 + expected_shift)).abs() < 1.0,
        "第三段未准确下移: got={}, expected={}",
        laid.top(2),
        baseline_top2 + expected_shift
    );
    assert!(
        (laid.height - (baseline_height + expected_shift)).abs() < 1.0,
        "文档总高度未计入块级虚拟挂件: got={}, expected={}",
        laid.height,
        baseline_height + expected_shift
    );

    // 命中测试：卡片内部命中 `widget_at`，卡片下方的第三段仍能准确点击定位到原文。
    let area = app.preview.markdown.area;
    let scroll = app.preview.markdown.scroll();
    let (left, _) = laid.column_bounds();
    let origin_y = laid.origin_y(area.y, scroll);
    let card_center = (left + w.rect.w * 0.5, origin_y + w.rect.y + w.rect.h * 0.5);
    assert_eq!(
        laid.widget_at(area.y, scroll, card_center.0, card_center.1)
            .map(|hit| hit.id),
        Some(DecorationId(101)),
        "点击虚拟挂件卡片应命中该挂件"
    );
    let p3_start = doc.find("第三段").unwrap();
    let (p3_x, p3_y, p3_h) = laid.caret_point(p3_start).unwrap();
    let hit_p3 = laid.source_at(
        area.y,
        scroll,
        left + p3_x + 2.0,
        area.y - scroll + p3_y + p3_h * 0.5,
    );
    assert!(
        hit_p3.is_some_and(|b| (p3_start..p3_start + "第三段正文内容。".len()).contains(&b)),
        "点击虚拟卡片下方段落应精确命中第三段原文: hit={hit_p3:?}"
    );

    // 在第一段上方插入新文本后，卡片锚点自动平移，仍稳定挂在第二段下方。
    put_caret(&mut app, "第一段", false);
    app.run(plinth_editor::Command::Insert("新增前缀 ".into()));
    paint(&mut app);
    let now = doc_text(&app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert_eq!(laid.widget_count(), 1);
    let w_after = laid.widget_by_id(DecorationId(101)).unwrap();
    assert_eq!(w_after.source, now.find("第二段").unwrap());
    assert_eq!(w_after.block, Some(1));

    // 移除卡片并撤销编辑后，整篇排版几何完全恢复到初始基线。
    app.preview
        .markdown
        .session
        .decorations
        .clear_layer(DecorationLayer::AiPreview);
    app.run(plinth_editor::Command::Undo);
    paint(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(!laid.has_widgets());
    assert!((laid.height - baseline_height).abs() < 0.5);
    assert!((laid.top(2) - baseline_top2).abs() < 0.5);

    std::fs::remove_dir_all(dir).unwrap();
}

/// 不变量 16（R2 升级版多场景随机 Fuzz，共 5 场景 × 400 步 = 2,000 步）：
/// 覆盖中英 Emoji 混排、三层嵌套列表/引用、YAML/表格/代码围栏/数学块、CRLF 文档与 Undo/Redo 往返；
/// 动作包含字符/中文/Emoji 输入、Enter/Shift+Enter/Backspace/Delete/Tab/Shift+Tab、
/// 四向移动、Home/End、Shift 扩选替换、Undo/Redo 交错与 IME 组字提交/取消。
#[test]
fn invariant_16_extended_multiscenario_fuzz() {
    use winit::event::Ime;
    use winit::keyboard::ModifiersState;

    const SCENARIO_MIXED: &str = concat!(
        "# 中文标题 🦠\n\n",
        "第一段 **加粗** 与 *斜体*、~~删除~~、==高亮==、`code`、[链接](https://example.com) 与 $R_0$。\n\n",
        "第二段含 4 字节表情 🚀 与多行  \n硬换行结尾。\n",
    );
    const SCENARIO_NESTED: &str = concat!(
        "- 一级项目\n",
        "  - 二级项目\n",
        "    - 三级项目\n",
        "- [ ] 待办甲\n",
        "- [x] 已办乙\n\n",
        "1. 有序一\n",
        "2. 有序二\n\n",
        "> 一层引用\n",
        "> > 二层引用\n\n",
        "> - 引用内列表\n",
    );
    const SCENARIO_STRUCTURAL: &str = concat!(
        "---\n",
        "title: 结构体文档\n",
        "---\n\n",
        "| 列一 | 列二 | 列三 |\n",
        "|:---|:---:|---:|\n",
        "| 甲 |  | 数值 |\n",
        "| 乙 | B | 99 |\n\n",
        "```rust\n",
        "fn demo() {\n",
        "    let x = 1;\n",
        "}\n",
        "```\n\n",
        "---\n\n",
        "$$\n",
        "E = mc^2\n",
        "$$\n\n",
        "尾段正文。\n",
    );
    const SCENARIO_CRLF: &str = concat!(
        "# CRLF 文档\r\n\r\n",
        "第一段 **加粗** 内容\r\n\r\n",
        "- 列表一\r\n",
        "- 列表二\r\n\r\n",
        "> 引用行\r\n\r\n",
        "| 甲 | 乙 |\r\n",
        "| --- | --- |\r\n",
        "| 1 | 2 |\r\n",
    );
    const SCENARIO_UNDO: &str = concat!(
        "# 撤销往返压力\n\n",
        "起始正文 **粗体** 与 *斜体* 文本。\n\n",
        "- 项目一\n",
        "- 项目二\n\n",
        "> 引用内容\n",
    );

    let scenarios: [(&str, &str, &str, u64, bool); 5] = [
        (
            "mixed-prose-cn-emoji",
            SCENARIO_MIXED,
            "第一段",
            0xA11C_E001_0001_1001,
            false,
        ),
        (
            "nested-lists-quotes",
            SCENARIO_NESTED,
            "三级项目",
            0xB22D_F112_0002_2002,
            false,
        ),
        (
            "tables-fences-math-yaml",
            SCENARIO_STRUCTURAL,
            "尾段正文",
            0xC33E_0223_0003_3003,
            false,
        ),
        (
            "crlf-doc",
            SCENARIO_CRLF,
            "加粗",
            0xD44F_1334_0004_4004,
            false,
        ),
        (
            "undo-roundtrip-stress",
            SCENARIO_UNDO,
            "起始正文",
            0xE550_2445_0005_5005,
            true,
        ),
    ];

    let enter = Key::Named(NamedKey::Enter);
    let bs = Key::Named(NamedKey::Backspace);
    let del = Key::Named(NamedKey::Delete);
    let tab = Key::Named(NamedKey::Tab);
    let left = Key::Named(NamedKey::ArrowLeft);
    let right = Key::Named(NamedKey::ArrowRight);
    let up = Key::Named(NamedKey::ArrowUp);
    let down = Key::Named(NamedKey::ArrowDown);
    let home = Key::Named(NamedKey::Home);
    let end = Key::Named(NamedKey::End);

    let mut violations = Vec::new();
    let mut total_steps = 0usize;

    for (name, doc, anchor, seed, check_undo_drain) in scenarios {
        let (mut app, dir) = live_doc(&format!("inv-16-{name}"), doc);
        put_caret(&mut app, anchor, true);
        settle(&mut app);

        let mut state: u64 = seed;
        let mut next = || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) as usize
        };

        for step in 0..400 {
            total_steps += 1;
            app.preview.markdown.cost = Some(std::time::Duration::from_millis(if step % 3 == 0 {
                20
            } else {
                0
            }));

            let action = if check_undo_drain && step == 200 {
                // 在第 200 步先执行一次全量 Undo 排空校验（200 步编辑后应能无损回到初版全文）
                for _ in 0..600 {
                    let prev = doc_text(&app);
                    app.run(plinth_editor::Command::Undo);
                    if doc_text(&app) == prev {
                        break;
                    }
                }
                paint(&mut app);
                if doc_text(&app) != doc {
                    violations.push(format!(
                        "[{name} step {step}] 排空 Undo 未还原初始原文: got={:?}",
                        doc_text(&app)
                    ));
                    break;
                }
                19
            } else {
                next() % 20
            };

            match action {
                0 => app.run(plinth_editor::Command::Insert("a".into())),
                1 => app.run(plinth_editor::Command::Insert(" ".into())),
                2 => app.run(plinth_editor::Command::Insert("中".into())),
                3 => app.run(plinth_editor::Command::Insert("🦠".into())),
                4 => app.run(plinth_editor::Command::Insert("**".into())),
                5 => {
                    if !app.markdown_key(&enter, false) {
                        app.run(plinth_editor::Command::Insert("\n".into()));
                    }
                }
                6 => {
                    app.pointer.modifiers = ModifiersState::SHIFT;
                    let handled = app.markdown_key(&enter, false);
                    app.pointer.modifiers = ModifiersState::empty();
                    if !handled {
                        app.run(plinth_editor::Command::Insert("\n".into()));
                    }
                }
                7 => {
                    if !app.markdown_key(&bs, false) {
                        app.run(plinth_editor::Command::Backspace { word: false });
                    }
                }
                8 => {
                    if !app.markdown_key(&del, false) {
                        app.run(plinth_editor::Command::Delete { word: false });
                    }
                }
                9 => {
                    let _ = app.markdown_key(&tab, false);
                }
                10 => {
                    app.pointer.modifiers = ModifiersState::SHIFT;
                    let _ = app.markdown_key(&tab, false);
                    app.pointer.modifiers = ModifiersState::empty();
                }
                11 => {
                    if !app.markdown_key(&left, false) {
                        app.run(plinth_editor::Command::MoveLeft {
                            extend: false,
                            word: false,
                        });
                    }
                }
                12 => {
                    if !app.markdown_key(&right, false) {
                        app.run(plinth_editor::Command::MoveRight {
                            extend: false,
                            word: false,
                        });
                    }
                }
                13 => {
                    let _ = app.markdown_key(&up, false);
                }
                14 => {
                    let _ = app.markdown_key(&down, false);
                }
                15 => {
                    let _ = app.markdown_key(&home, false);
                }
                16 => {
                    let _ = app.markdown_key(&end, false);
                }
                17 => {
                    // Shift 扩选后再替换/删除
                    app.pointer.modifiers = ModifiersState::SHIFT;
                    let dir_key = if step % 2 == 0 { &right } else { &left };
                    if !app.markdown_key(dir_key, false) {
                        if step % 2 == 0 {
                            app.run(plinth_editor::Command::MoveRight {
                                extend: true,
                                word: false,
                            });
                        } else {
                            app.run(plinth_editor::Command::MoveLeft {
                                extend: true,
                                word: false,
                            });
                        }
                    }
                    app.pointer.modifiers = ModifiersState::empty();
                    if step % 4 == 0 {
                        app.run(plinth_editor::Command::Insert("替".into()));
                    } else if !app.markdown_key(&bs, false) {
                        app.run(plinth_editor::Command::Backspace { word: false });
                    }
                }
                18 => {
                    // Undo / Redo 交错（undo-roundtrip-stress 前 200 步只测持续正向编辑，后 200 步混入 Undo/Redo）
                    if !check_undo_drain || step > 200 {
                        if step % 3 == 0 {
                            app.run(plinth_editor::Command::Redo);
                        } else {
                            app.run(plinth_editor::Command::Undo);
                        }
                    }
                }
                _ => {
                    // IME preedit 组字（不改文档）-> 取消或上屏，并周期性 settle 追平后台解析
                    let before = doc_text(&app);
                    app.on_ime(Ime::Preedit("zhong".into(), Some((5, 5))));
                    paint(&mut app);
                    if doc_text(&app) != before {
                        violations.push(format!("[{name} step {step}] IME preedit 改写了原文"));
                        break;
                    }
                    if step % 2 == 0 {
                        app.on_ime(Ime::Preedit(String::new(), None));
                    } else {
                        app.on_ime(Ime::Commit("文".into()));
                    }
                    settle(&mut app);
                }
            }

            paint(&mut app);

            let text = doc_text(&app);
            if text.is_empty() {
                // 极少情况下全删空后再插入一个兜底字符，继续后续序列而不提前中止
                app.run(plinth_editor::Command::Insert("a".into()));
                paint(&mut app);
            }
            let text = doc_text(&app);
            let Some(src) = app.live_caret_source() else {
                violations.push(format!("[{name} step {step}] live_caret_source 为 None"));
                break;
            };
            if src > text.len() || !text.is_char_boundary(src) {
                violations.push(format!(
                    "[{name} step {step}] 非法光标字节偏移 src={src}, len={}",
                    text.len()
                ));
                break;
            }
            if let Some(doc_ref) = app.editor.active() {
                let chars = doc_ref.text().rope().unwrap().len_chars();
                if doc_ref.selection.anchor > chars || doc_ref.selection.head > chars {
                    violations.push(format!(
                        "[{name} step {step}] 选区越界 sel={:?}, chars={chars}",
                        doc_ref.selection
                    ));
                    break;
                }
            }
            match caret_xyh(&app) {
                Some((x, y, h)) => {
                    if !x.is_finite() || !y.is_finite() || !h.is_finite() || x < -1.0 || h < 10.0 {
                        violations.push(format!(
                            "[{name} step {step}] 异常光标几何 ({x:.1},{y:.1},{h:.1}), src={src}"
                        ));
                        break;
                    }
                }
                None => {
                    violations.push(format!(
                        "[{name} step {step}] caret_point 为 None (src={src}, act={action}, text={text:?})"
                    ));
                    break;
                }
            }
            let scroll = app.preview.markdown.scroll();
            if !scroll.is_finite() || scroll < 0.0 {
                violations.push(format!("[{name} step {step}] 非法滚动值 scroll={scroll}"));
                break;
            }
            if app.ime.preedit.is_empty()
                && let Some(rev) = app.editor.active().map(|d| d.revision)
                && app.preview.markdown.is_checked(rev)
                && let Some(parsed) = app.preview.markdown.session.parsed.as_deref()
            {
                let full = plinth_preview::markdown::parse(&text);
                if parsed != &full {
                    violations.push(format!(
                        "[{name} step {step}] 已检验解析态与全文 parse 不一致 (act={action}, len={}):\n  blocks_eq={}\n  ranges_eq={}\n  lines_eq={}\n  leaves_eq={}\n  blank_rows_eq={}\n  hashes_eq={}\n  inc_blocks={:?}\n  full_blocks={:?}\n  inc_ranges={:?}\n  full_ranges={:?}\n  inc_blank={:?}\n  full_blank={:?}",
                        text.len(),
                        parsed.blocks == full.blocks,
                        parsed.ranges == full.ranges,
                        parsed.lines == full.lines,
                        parsed.leaves == full.leaves,
                        parsed.blank_rows == full.blank_rows,
                        parsed.hashes == full.hashes,
                        parsed.blocks.len(),
                        full.blocks.len(),
                        parsed.ranges,
                        full.ranges,
                        parsed.blank_rows,
                        full.blank_rows,
                    ));
                    break;
                }
            }
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    assert!(
        violations.is_empty(),
        "不变量 16（5 场景 × 400 步 = 2,000 步多场景 Fuzz，实际执行 {total_steps} 步）发现 {} 处违背:\n{}",
        violations.len(),
        violations.join("\n")
    );
    assert_eq!(total_steps, 2000);
}
