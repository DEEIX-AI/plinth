//! Stage 3 覆盖矩阵测试：Callout 退格还原、表格移动/TSV 粘贴/空末行回车退表、
//! YAML 属性类型转换/顺序调整/列表格式切换/源码校验、以及双链与行内公式识别。

use plinth_markdown::{self as markdown, cells};
use plinth_richtext::{commands, mapping::SourceBridge};
use ropey::Rope;

use super::{apply_edit_plan, apply_enter_plan};

fn bs_text(text: &str, needle: &str, advance_bytes: usize) -> String {
    let rope = Rope::from_str(text);
    let parsed = markdown::parse(text);
    let caret_byte = text.find(needle).unwrap() + advance_bytes;
    let caret_char = rope.byte_to_char(caret_byte);
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(caret_byte);
    let action =
        commands::plan_backspace(&rope, Some(&parsed), leaf.as_ref(), caret_char, 1, Some(1))
            .expect("callout backspace action");
    super::apply_bs(text, action)
}

#[test]
fn callout_backspace_reverts_to_normal_blockquote_from_header_or_first_body() {
    let doc = "> [!NOTE]\n> 第一行内容\n";
    // 首行 `[!NOTE]` 右侧或左侧退格：移除首行并将光标留在正文前缀之后。
    assert_eq!(bs_text(doc, "[!NOTE]", "[!NOTE]".len()), "> 第一行内容\n");
    assert_eq!(bs_text(doc, "[!NOTE]", 0), "> 第一行内容\n");

    // 紧邻裸 `[!NOTE]` 下方的正文行首 `> ` 后退格：同样退回普通引用。
    assert_eq!(bs_text(doc, "第一行内容", 0), "> 第一行内容\n");

    // 带自定义标题时仅移除 `[!TIP] `，保留标题文字。
    let titled = "> [!TIP] 标题文字\n";
    assert_eq!(bs_text(titled, "标题文字", 0), "> 标题文字\n");
    assert_eq!(bs_text(titled, "[!TIP]", "[!TIP]".len()), "> 标题文字\n");
}

#[test]
fn table_move_to_paste_tsv_and_empty_last_row_enter_exit() {
    let tbl = "| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n|   |   |\n";
    let rope = Rope::from_str(tbl);
    let parsed = markdown::parse(tbl);
    let last_row_byte = tbl.rfind("|   |").unwrap() + 2;
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1))
        .leaf_at(last_row_byte)
        .unwrap();
    let exit_plan =
        commands::plan_table_empty_last_row_exit(&rope, &leaf, last_row_byte, false).unwrap();
    assert_eq!(exit_plan.paragraph_starts, [exit_plan.caret]);
    assert!(exit_plan.retract.is_none());
    let (after_exit, _, sel) = apply_enter_plan(tbl, rope.byte_to_char(last_row_byte), exit_plan);
    assert_eq!(
        after_exit.to_string(),
        "| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n\n\n"
    );
    assert!(sel.is_empty());

    // 非空末行回车仍按常规续行，不触发空行退表。
    let filled_tbl = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    let r2 = Rope::from_str(filled_tbl);
    let p2 = markdown::parse(filled_tbl);
    let cell_byte = filled_tbl.find("2 |").unwrap();
    let l2 = SourceBridge::new(&r2, &p2, 1, Some(1))
        .leaf_at(cell_byte)
        .unwrap();
    assert!(commands::plan_table_empty_last_row_exit(&r2, &l2, cell_byte, false).is_none());

    // `plan_paste_table_tsv` 多格自动扩容并保留竖线转义。
    let base = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    let r3 = Rope::from_str(base);
    let p3 = markdown::parse(base);
    let range = p3.leaves[0].range.clone();
    let (plan, rows, cols) = commands::plan_paste_table_tsv(
        Default::default(),
        &r3,
        range,
        1..=1,
        1..=1,
        "x|y\tz\na\tb",
    )
    .unwrap();
    let (after_paste, _) = apply_edit_plan(base, &plan);
    assert_eq!(rows, 1..=2);
    assert_eq!(cols, 1..=2);
    assert_eq!(
        after_paste.to_string(),
        "| A | B |  |\n| --- | --- |---|\n| 1 | x\\|y | z |\n|  | a | b |\n"
    );

    // MoveRowTo / MoveColumnTo 直接规划。
    let multi =
        "| C1 | C2 | C3 |\n| --- | --- | --- |\n| r1 | a | b |\n| r2 | c | d |\n| r3 | e | f |\n";
    let (moved_r, _) =
        cells::change_at(Default::default(), multi, 1, 0, cells::Change::MoveRowTo(3)).unwrap();
    assert!(moved_r.contains("| r2 | c | d |\n| r3 | e | f |\n| r1 | a | b |"));
    let (moved_c, _) = cells::change_at(
        Default::default(),
        multi,
        0,
        0,
        cells::Change::MoveColumnTo(2),
    )
    .unwrap();
    assert!(moved_c.starts_with("| C2 | C3 | C1 |"));
}
