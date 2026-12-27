use super::*;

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
        "-    列表乙\n",
        "-         列表丙\n\n",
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
        ("列表短间距", "列表乙", " 增量"),
        ("列表长间距", "列表丙", " 增量"),
        ("引用输入", "引用内容", " 续写"),
        ("表格输入", "甲", " 数值"),
    ] {
        put_caret(&mut app, needle, true);
        paint(&mut app);
        app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
        app.run(plinth_editor::Command::Insert(insert.into()));
        // 只绘制 1 帧，不调用 wait_for_markdown / settle！
        paint(&mut app);
        let doc = app.editor.active().unwrap();
        assert!(
            app.preview.markdown.is_checked(doc),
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
        let full = plinth_preview::markdown::parse_with_options(
            &doc_text(&app),
            app.markdown_parse_options(),
        );
        assert_eq!(inc, full, "[{name}] 增量解析结果与全文解析存在差异");
    }

    // 段落内回车拆段同样走增量同步完成。
    put_caret(&mut app, "第一段正文内容", true);
    app.preview.markdown.cost = Some(std::time::Duration::from_millis(25));
    assert!(app.markdown_key(&enter, false));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(
        app.preview.markdown.is_checked(doc),
        "[拆段] 长文档回车拆段未通过增量重解析同步完成"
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

const INVARIANT_16_UNDO: &str = concat!(
    "# 撤销往返压力\n\n",
    "起始正文 **粗体** 与 *斜体* 文本。\n\n",
    "- 项目一\n",
    "- 项目二\n\n",
    "> 引用内容\n",
);

/// 不变量 16（R2 升级版多场景随机 Fuzz 单场景执行器，每场景 400 步）。
fn run_invariant_16_scenario(
    name: &str,
    doc: &str,
    anchor: &str,
    seed: u64,
    check_undo_drain: bool,
) {
    use winit::event::Ime;
    use winit::keyboard::ModifiersState;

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
            paint_once(&mut app);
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
                paint_once(&mut app);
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

        paint_once(&mut app);

        let text = doc_text(&app);
        if text.is_empty() {
            // 极少情况下全删空后再插入一个兜底字符，继续后续序列而不提前中止
            app.run(plinth_editor::Command::Insert("a".into()));
            paint_once(&mut app);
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
            && let Some(doc) = app.editor.active()
            && app.preview.markdown.is_checked(doc)
            && let Some(parsed) = app.preview.markdown.session.parsed.as_deref()
        {
            let full =
                plinth_preview::markdown::parse_with_options(&text, app.markdown_parse_options());
            if parsed != &full {
                violations.push(format!(
                    "[{name} step {step}] 已检验解析态与全文 parse 不一致 (act={action}, len={}):\n  blocks_eq={}\n  ranges_eq={}\n  lines_eq={}\n  leaves_eq={}\n  blank_rows_eq={}\n  hashes_eq={}\n  inc_blocks={:?}\n  full_blocks={:?}\n  inc_ranges={:?}\n  full_ranges={:?}\n  inc_leaves={:?}\n  full_leaves={:?}\n  inc_blank={:?}\n  full_blank={:?}\n  text={:?}",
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
                    parsed.leaves,
                    full.leaves,
                    parsed.blank_rows,
                    full.blank_rows,
                    text,
                ));
                break;
            }
        }
    }

    let _ = std::fs::remove_dir_all(dir);

    assert!(
        violations.is_empty(),
        "不变量 16 场景 {name}（400 步，实际执行 {total_steps} 步）发现 {} 处违背:\n{}",
        violations.len(),
        violations.join("\n")
    );
    assert_eq!(total_steps, 400);
}

#[test]
fn invariant_16_undo_roundtrip_stress() {
    run_invariant_16_scenario(
        "undo-roundtrip-stress",
        INVARIANT_16_UNDO,
        "起始正文",
        0xE550_2445_0005_5005,
        true,
    );
}

#[test]
fn repeated_diagnostics_follow_unparsed_edits_and_refresh_when_ready() {
    use plinth_richtext::DecorationLayer;

    let text = "body [甲](missing.md) [乙](missing.md) [ok](short.rs)\n";
    let (mut app, dir) = live_doc("repeated-diag-edits", text);
    let ranges = |app: &App| {
        app.preview
            .markdown
            .session
            .decorations
            .in_layer(DecorationLayer::Diagnostic)
            .map(|d| d.range.start.0..d.range.end.0)
            .collect::<Vec<_>>()
    };
    let marks = |text: &str| {
        ["甲", "乙"].map(|name| {
            let start = text.find(name).unwrap();
            start..start + name.len()
        })
    };
    assert_eq!(ranges(&app), marks(text));
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(0);
    doc.execute(plinth_editor::Command::Insert("开头 ".into()), 80, 4);
    assert!(!app.preview.markdown.is_checked(doc));
    app.sync_markdown_decorations();
    let updated = doc_text(&app);
    assert_eq!(ranges(&app), marks(&updated));
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .is_checked(app.editor.active().unwrap())
    );
    assert_eq!(ranges(&app), marks(&updated));
    std::fs::write(dir.join("missing.md"), "").unwrap();
    app.preview.markdown.links.clear();
    paint(&mut app);
    assert!(ranges(&app).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
