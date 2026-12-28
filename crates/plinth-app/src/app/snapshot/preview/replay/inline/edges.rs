//! 进入标记、从文字边缘离开、在地址内部移动，是三个不同的方向。

use super::*;

const RIGHT: Action = Key(NamedKey::ArrowRight);

#[test]
fn leaving_a_paired_style_uses_the_inner_edge_after_typing() {
    for (open, close) in [
        ("**", "**"),
        ("__", "__"),
        ("~~", "~~"),
        ("`", "`"),
        ("[", "](文(一).md)"),
    ] {
        let before = format!("甲 {open}");
        let after = format!("{close} 乙");
        let source = format!("{before}茶{after}");
        let updated = format!("{before}茶新{close}");
        let trace = compare(
            "在里面改字再离开",
            &source,
            "茶",
            &[Type("新"), RIGHT, Commit("外"), Undo, Redo],
        );
        check_state(
            &trace.states[0],
            &format!("{before}茶新|{after}"),
            "还在里面",
        );
        for step in [1, 3] {
            check_state(&trace.states[step], &format!("{updated}| 乙"), "走到格式外");
        }
        for step in [2, 4] {
            check_state(&trace.states[step], &format!("{updated}外| 乙"), "外面写字");
        }
        let trace = compare("离开开头", &source, &before, &[LEFT, Commit("外")]);
        check_state(
            &trace.states[1],
            &format!("甲 外|{open}茶{after}"),
            "走到前方",
        );
    }
}

#[test]
fn moving_within_a_link_or_extending_over_a_delimiter_still_visits_one_character() {
    let trace = compare(
        "地址里的左右键",
        "甲 [茶](文(一).md) 乙",
        "(文",
        &[RIGHT, RIGHT, LEFT, Type("书")],
    );
    check_state(&trace.states[3], "甲 [茶](文(书|一).md) 乙", "编辑链接地址");
    let trace = compare(
        "星号上扩选",
        "甲 **茶** 乙",
        "茶",
        &[ExtendRight, ExtendLeft, RIGHT],
    );
    let start = "甲 **茶".chars().count();
    assert_eq!(
        trace.states[0].selection,
        plinth_core::Selection::new(start, start + 1)
    );
    check_state(&trace.states[1], "甲 **茶|** 乙", "缩回");
    check_state(&trace.states[2], "甲 **茶**| 乙", "普通移动");
}

#[test]
fn a_fence_or_an_unpaired_token_does_not_allow_an_inline_exit() {
    for (source, expected) in [
        ("```md\n甲 **茶** 乙\n```", "```md\n甲 **茶新*字|* 乙\n```"),
        ("甲 茶** 乙", "甲 茶新*字|* 乙"),
        ("甲 `**茶**` 乙", "甲 `**茶新*字|*` 乙"),
    ] {
        let trace = compare("星号是原文", source, "茶", &[Type("新"), RIGHT, Type("字")]);
        check_state(&trace.states[2], expected, "每次只走一个标记");
    }
}
