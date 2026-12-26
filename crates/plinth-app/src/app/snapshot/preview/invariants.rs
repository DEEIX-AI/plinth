//! 富文本编辑器体验基线不变量巡检套件。
//!
//! 对标 Zettlr（CodeMirror 6 + Lezer）与 MarkText（Muya）的统一编辑体验，以 7 条硬不变量覆盖
//! 坐标往返、输入单调推进、聚焦/失焦零跳变、异步解析零滚动漂移、光标几何统一、全选区覆盖
//! 以及结构编辑与撤销矩阵。任何违背基线的体验缺陷都会在此直接暴露并定位到具体块与偏移。

use super::*;
use winit::keyboard::{Key, NamedKey};

mod extended;

const FULL_DOC: &str = concat!(
    "---\n",
    "title: 传染病动力学入门：SIR 模型、基本再生数与群体免疫\n",
    "authors:\n",
    "  - 公共卫生建模学习小组\n",
    "date: 2024-03-28\n",
    "tags:\n",
    "  - 流行病学\n",
    "  - 数学建模\n",
    "---\n\n",
    "# 传染病动力学入门：SIR 模型\n\n",
    "公共卫生建模学习小组  \n",
    "2024 年 3 月 · 第 1.2 版\\\n",
    "适用读者：具备微积分基础的公共卫生、统计与计算机专业读者\n\n",
    "**摘要** 🦠 本文从仓室模型出发，介绍 *SIR* 模型、`cargo test`、~~旧写法~~、==高亮==、",
    "[示例链接](https://example.com) 与基本再生数 $R_0$ 的含义[^km]。\n\n",
    "## 列表与引用\n\n",
    "- 第一项 **加粗**\n",
    "- 第二项普通文字\n\n",
    "1. 有序一\n",
    "2. 有序二\n\n",
    "- [x] 已完成任务\n",
    "- [ ] 待办任务\n\n",
    "> 引用第一行\n",
    "> 引用第二行\n\n",
    "```rust\n",
    "fn main() {\n",
    "    println!(\"hello\");\n",
    "}\n",
    "```\n\n",
    "| 指标 | 数值 | 说明 |\n",
    "|:---|:---:|---:|\n",
    "| R0 | 3.0 | 基本再生数 |\n",
    "| H | 67% | 群体免疫阈值 |\n\n",
    "---\n\n",
    "$$\n",
    "H = 1 - 1/R_0\n",
    "$$\n\n",
    "尾段正文。\n\n\n",
    "空行后的段落。\n\n",
    "[^km]: Kermack & McKendrick (1927)。\n",
);

pub(super) fn set_caret_byte(app: &mut App, byte: usize) {
    let ch = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(byte);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(ch);
    app.start_live_editing();
}

pub(super) fn caret_xyh(app: &App) -> Option<(f32, f32, f32)> {
    let laid = app.preview.markdown.session.layout.as_ref()?;
    laid.caret_point(app.live_caret_source()?)
}

/// 不变量 1：文档内所有可见块与空行的 `caret_point -> source_at` 坐标往返必须精准一致。
#[test]
fn invariant_1_hit_caret_roundtrip_across_all_blocks() {
    let (app, dir) = live_doc("inv-1-roundtrip", FULL_DOC);
    // 跳过第 0 块（YAML 属性面板），逐块检查正文所有可定位文本段的命中精度。
    let mut violations = Vec::new();
    let block_count = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .block_count();

    for block_idx in 1..block_count {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let Some(range) = laid.block_range(block_idx) else {
            continue;
        };
        let area_y = app.preview.markdown.area.y;
        let scroll = app.preview.markdown.scroll();
        let left = laid.column_bounds().0;

        // 收集该块中所有带源码映射且非零宽的字符起点。
        let mut samples: Vec<(usize, f32, f32, f32, char)> = Vec::new();
        for (top, _, ix, baseline, size, span, _, text) in laid.spans(block_idx..block_idx + 1) {
            let (y0, h) = crate::app::preview::markdown::laid::line_box(top + baseline, size);
            let mut pen = ix;
            for (k, ch) in text.chars().enumerate() {
                let w = span.advances.get(k).copied().unwrap_or(0.0);
                if w > 1.0
                    && let Some(rel) = span.source_of(text, k)
                {
                    let src = range.start + rel;
                    samples.push((src, pen, y0 + h / 2.0, w, ch));
                }
                pen += w;
            }
        }
        // 每块均匀抽样最多 12 个字符位置，覆盖行首、行中、行尾和样式边界。
        let step = (samples.len() / 12).max(1);
        for &(src, glyph_x, mid_y, glyph_w, ch) in samples.iter().step_by(step) {
            let laid = app.preview.markdown.session.layout.as_ref().unwrap();
            let Some((cx, cy, ch_h)) = laid.caret_point(src) else {
                violations.push(format!(
                    "block {block_idx} src={src}('{ch}'): caret_point 返回 None"
                ));
                continue;
            };
            // 光标横坐标应紧贴该字符左边缘（允许 1.5px 误差）。
            if (cx - glyph_x).abs() > 1.5 {
                violations.push(format!(
                    "block {block_idx} src={src}('{ch}'): caret_x={cx:.1} != glyph_x={glyph_x:.1}"
                ));
            }
            // 点击字符左半边（靠近左边缘 15% 处）应命中该字符起点 src。
            let hit_x = left + glyph_x + (glyph_w * 0.15).min(1.0);
            let hit_y = area_y - scroll + cy + ch_h / 2.0;
            let hit = laid.source_at(area_y, scroll, hit_x, hit_y);
            if hit != Some(src) {
                violations.push(format!(
                    "block {block_idx} src={src}('{ch}'): hit({hit_x:.1},{hit_y:.1})={hit:?} != Some({src}), mid_y={mid_y:.1}"
                ));
            }
        }
    }

    std::fs::remove_dir_all(dir).unwrap();
    assert!(
        violations.is_empty(),
        "不变量 1（点击↔光标往返一致）发现 {} 处违背:\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 不变量 7：结构编辑（Enter / Backspace / 方向键 / IME / Undo）在各块类型下必须保持结构完整、
/// 光标可定位、且撤销后无损还原。
#[test]
fn invariant_7_structural_editing_and_undo_matrix() {
    let enter = Key::Named(NamedKey::Enter);
    let bs = Key::Named(NamedKey::Backspace);
    let left = Key::Named(NamedKey::ArrowLeft);
    let right = Key::Named(NamedKey::ArrowRight);
    let mut violations = Vec::new();

    // 7a. 含富文本格式段落拆段：Enter 后未接触的加粗不退化为原始 ** 源码，且 Undo 无损还原。
    {
        let doc = "第一行 后续 **加粗** 尾部\n\n下段\n";
        let (mut app, dir) = live_doc("inv-7-enter-split", doc);
        put_caret(&mut app, "第一行", true);
        app.preview.markdown.cost = Some(std::time::Duration::from_millis(20));
        assert!(app.markdown_key(&enter, false));
        paint(&mut app);
        let immediate_text = app.preview.markdown.full_text().unwrap_or_default();
        if immediate_text.contains("**加粗**") {
            violations.push(format!(
                "[拆段即时帧] 拆段后未接触的加粗退化为原始源码: {immediate_text:?}"
            ));
        }
        if caret_xyh(&app).is_none() {
            violations.push("[拆段即时帧] Enter 后 caret_point 为 None".into());
        }
        settle(&mut app);
        app.run(plinth_editor::Command::Undo);
        settle(&mut app);
        if doc_text(&app) != doc {
            violations.push(format!(
                "[拆段撤销] Undo 未还原原文: got={:?}, expected={doc:?}",
                doc_text(&app)
            ));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    // 7b. 段间空行 Backspace 绝不把两段粘成一行。
    {
        let doc = "上段\n\n\n下段\n";
        let (mut app, dir) = live_doc("inv-7-blank-bs", doc);
        set_caret_byte(&mut app, doc.find("\n\n\n").unwrap() + 2);
        settle(&mut app);
        assert!(app.markdown_key(&bs, false));
        settle(&mut app);
        if doc_text(&app).contains("上段下段") || !doc_text(&app).contains("上段\n\n下段") {
            violations.push(format!("[空行退格] 错误粘连段落: got={:?}", doc_text(&app)));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    // 7c. 方向键遍历全文不卡死且每一步都有有效光标位置。
    {
        let doc = "# 标题\n\n前 **粗** 后\n\n- 项一\n- 项二\n\n\n末段\n";
        let (mut app, dir) = live_doc("inv-7-arrows", doc);
        put_caret(&mut app, "标题", false);
        settle(&mut app);
        let mut prev = app.live_caret_source().unwrap();
        let mut forward_steps = 0;
        while prev < doc.len() && forward_steps < 200 {
            if !app.markdown_key(&right, false) {
                app.run(plinth_editor::Command::MoveRight {
                    extend: false,
                    word: false,
                });
            }
            paint(&mut app);
            let now = app.live_caret_source().unwrap();
            if now <= prev {
                violations.push(format!("[右方向键遍历] 在偏移 {prev} 处停滞或倒退到 {now}"));
                break;
            }
            if caret_xyh(&app).is_none() {
                violations.push(format!("[右方向键遍历] 偏移 {now} 处 caret_point 为 None"));
            }
            prev = now;
            forward_steps += 1;
        }
        // 反向遍历回到起点。
        let mut back_steps = 0;
        while prev > "# ".len() && back_steps < 200 {
            if !app.markdown_key(&left, false) {
                app.run(plinth_editor::Command::MoveLeft {
                    extend: false,
                    word: false,
                });
            }
            paint(&mut app);
            let now = app.live_caret_source().unwrap();
            if now >= prev {
                violations.push(format!("[左方向键遍历] 在偏移 {prev} 处停滞或前进到 {now}"));
                break;
            }
            prev = now;
            back_steps += 1;
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    // 7d. IME 组字在行尾空格后与空行上均不污染文档且正常回退/提交。
    {
        let doc = "前文   \n\n\n后文\n";
        let (mut app, dir) = live_doc("inv-7-ime", doc);
        for (where_name, byte) in [
            ("行尾空格后", "前文   ".len()),
            ("空行上", "前文   \n\n".len()),
        ] {
            set_caret_byte(&mut app, byte);
            settle(&mut app);
            app.on_ime(winit::event::Ime::Preedit("zhong".into(), Some((5, 5))));
            paint(&mut app);
            if doc_text(&app) != doc {
                violations.push(format!("[IME {where_name}] preedit 污染了文档内容"));
            }
            if app.ime.cursor.is_none() {
                violations.push(format!("[IME {where_name}] preedit 时候选窗光标位置缺失"));
            }
            app.on_ime(winit::event::Ime::Preedit(String::new(), None));
            paint(&mut app);
            if doc_text(&app) != doc {
                violations.push(format!("[IME {where_name}] 取消 preedit 后文档未保持原样"));
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    assert!(
        violations.is_empty(),
        "不变量 7（结构编辑与撤销矩阵）发现 {} 处违背:\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 不变量 8：跨块选区删除（含隐藏标记、空行、标题）与粘贴（纯文本、多行、富文本语法）
/// 必须保持结构完整、光标可定位，且 Undo 逐字节无损还原。
#[test]
fn invariant_8_cross_block_selection_delete_and_paste() {
    let mut violations = Vec::new();

    // 8a. 跨段 + 跨加粗标记选区删除 + Undo。
    {
        let doc = "第一段 **加粗** 尾部\n\n## 二级标题\n\n第三段开头\n";
        let (mut app, dir) = live_doc("inv-8-cross-del", doc);
        let rope = app.editor.active().unwrap().text().rope().unwrap().clone();
        let from_byte = doc.find("加粗").unwrap();
        let to_byte = doc.find("开头").unwrap();
        let (a, b) = (rope.byte_to_char(from_byte), rope.byte_to_char(to_byte));
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(a, b);
        app.start_live_editing();
        settle(&mut app);

        let bs = Key::Named(NamedKey::Backspace);
        if !app.markdown_key(&bs, false) {
            app.run(plinth_editor::Command::Backspace { word: false });
        }
        settle(&mut app);
        if caret_xyh(&app).is_none() {
            violations.push("[跨块删除] 删除后 caret_point 为 None".into());
        }
        // 删除完整选中的 `加粗` 后不应残留悬空的 `**`。
        let after_del = doc_text(&app);
        if after_del.contains("**") {
            violations.push(format!("[跨块删除] 残留悬空粗体标记: {after_del:?}"));
        }
        app.run(plinth_editor::Command::Undo);
        settle(&mut app);
        if doc_text(&app) != doc {
            violations.push(format!(
                "[跨块删除撤销] Undo 未还原: got={:?}, expected={doc:?}",
                doc_text(&app)
            ));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    // 8b. 在段中、段尾空格后、空行上粘贴多行 Markdown 文本并 Undo。
    {
        let doc = "上段   \n\n\n下段\n";
        let (mut app, dir) = live_doc("inv-8-paste", doc);
        let payload = "粘入第一行\n\n**粘入加粗** 第二行";
        for (name, byte) in [
            ("段尾空格后", "上段   ".len()),
            ("空行上", "上段   \n\n".len()),
        ] {
            set_caret_byte(&mut app, byte);
            settle(&mut app);
            app.run(plinth_editor::Command::Paste(payload.into()));
            settle(&mut app);
            if caret_xyh(&app).is_none() {
                violations.push(format!("[粘贴 {name}] 粘贴后 caret_point 为 None"));
            }
            if !doc_text(&app).contains(payload) {
                violations.push(format!("[粘贴 {name}] 粘贴内容缺失: {:?}", doc_text(&app)));
            }
            app.run(plinth_editor::Command::Undo);
            settle(&mut app);
            if doc_text(&app) != doc {
                violations.push(format!(
                    "[粘贴撤销 {name}] Undo 未还原: got={:?}",
                    doc_text(&app)
                ));
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    assert!(
        violations.is_empty(),
        "不变量 8（跨块删改与粘贴撤销）发现 {} 处违背:\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// Literal interior spaces must advance the caret independently. Ignore
/// structural indentation, Markdown delimiters and hard-break suffixes.
#[test]
fn container_visible_spaces_keep_their_source_positions() {
    for gap in [" ", "   ", "\u{00a0}", "\u{3000}", "\t", " \u{3000} "] {
        let body = format!("甲{gap}乙");
        let source = [
            format!("# {body}"),
            format!("## {body}"),
            format!("正文 {body}"),
            format!("**{body}**"),
            format!("~~{body}~~"),
            format!("`{body}`"),
            format!("[{body}](https://example.org)"),
            format!("> {body}"),
            format!("- {body}"),
            format!("1. [ ] {body}"),
            format!("- 外层\n  - {body}"),
            format!("- 项\n\n  {body}"),
            format!("| A | B |\n|---|---|\n| {body} | 2 |"),
            format!("```text\n{body}\n```"),
            format!("中文🦀{body}English"),
        ]
        .join("\n\n");
        let (app, dir) = live_doc("md-container-spaces", &source);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        for (start, _) in source.match_indices(&body) {
            let left = start + '甲'.len_utf8();
            let mut point = layout.caret_point(left).expect("gap start");
            for (i, ch) in gap.char_indices() {
                let next = layout
                    .caret_point(left + i + ch.len_utf8())
                    .expect("gap end");
                assert!(
                    next.0 > point.0 && (next.1 - point.1).abs() < 0.5,
                    "space {ch:?} around {:?}: {point:?} -> {next:?}",
                    source[..start].lines().next_back()
                );
                point = next;
            }
        }
        assert_eq!(doc_text(&app), source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
