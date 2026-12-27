//! 用例号可独立回放。样本、动作顺序和权重是这组种子的一部分，勿随意重排。
//! 捕捉到的行为差异还要另写可读的短例，给出与实现无关的原文和选区预期。
use super::*;
use winit::keyboard::{KeyCode as C, NamedKey as K};

const INITIAL: &[(&str, &str)] = &[
    ("前文\n\n\n\n后文", "前文\n\n"),
    ("前文\n\n--\n\n后文", "前文\n\n--"),
    ("前文\n\n---\n\n后文", "后文"),
    ("前文\n\n---\n\n后文", "前文"),
    ("# 标题\n\n后文", "标题"),
    ("前文\n\n#\n\n后文", "\n\n#"),
    ("- [ ] \n- 后文", "- [ ] "),
    ("> - [ ]\n> - 下一项", "- [ ]"),
    ("- 一\n- 二\n  - 子\n- 三", "二"),
    ("> 9. 准备\n>    - 工具\n> 10. 验收\n>     - 原有", "工具"),
    ("- 1\n\n  # 小节\n\n  段落\n- 2", "小节"),
    ("- 1\n\n  # 小节\n\n  段落\n- 2", "段落"),
    ("> 层\n> 第二段\n\n结束", "层"),
    ("前文\n\n> \n\n后文", "> "),
    ("~~~rust\nx\n~~~\n\n后文", "x"),
    ("前文\n\n~~\n\n后文", "~~"),
    ("前文 **粗** 和 [链](a.md) 末尾", "粗"),
    ("[foo]\n\n> [foo]: /url\n", "[foo]"),
    ("甲 ![图](x.png) 结束", "甲 "),
    ("甲 ![图](x.png) 结束", "](x.png)"),
    ("前\n\n| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后", "左"),
    ("前\n\n| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后", "右"),
    ("前\n\n| 甲 | 乙 |\n| --- | --- |\n| 左 | 右 |\n\n后", "前"),
    ("==高亮== 与 $x$", "高亮"),
    ("---\nname: 笔记\n---\n\n写作", "name: "),
    ("---\n\n- [ ] \n- 2\n\n---\n\n尾", "- 2"),
    ("- 父\n  - 子\n\n    续段\n- 末", "子"),
    ("- 父\n  - 子\n\n    续段\n- 末", "续段"),
    ("1. 项\n2. 次\n3. 末", "1. "),
    ("前\n\n\n\n---\n\n末", "前\n\n"),
];

// 退格、回车、跨行最容易改变结构，多给一次机会。
const KEYS: &[Action] = &[
    Key(K::Enter),
    Key(K::Enter),
    Key(K::Tab),
    Key(K::Backspace),
    Key(K::Backspace),
    Key(K::Delete),
    Outdent,
    HardBreak,
    Key(K::ArrowUp),
    Key(K::ArrowDown),
    Key(K::ArrowRight),
    Key(K::ArrowLeft),
    Key(K::ArrowDown),
    Key(K::ArrowUp),
    ExtendLeft,
    Key(K::Escape),
    Undo,
    Redo,
    Character("-", C::Minus),
    Character(" ", C::Space),
    Character(" ", C::Space),
    Character("#", C::Digit3),
    Character("*", C::Digit8),
    Character("~", C::Backquote),
    Character("[", C::BracketLeft),
    Character("]", C::BracketRight),
    Character("7", C::Digit7),
    Character(">", C::Period),
    Commit("中"),
    Type("a"),
    Commit("测"),
    Clipboard("[ ] "),
    Clipboard("# 标题"),
    Clipboard("一\n二"),
    Clipboard("---"),
];

fn pick(state: &mut u64) -> usize {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 32) as usize
}

fn trace(seed: u64, index: usize, keys: usize, verbose: bool) {
    let mut state = seed.wrapping_add((index as u64).wrapping_mul(1_073_932_097));
    let (source, anchor) = INITIAL[index % INITIAL.len()];
    let eol = if pick(&mut state).is_multiple_of(2) {
        "\n"
    } else {
        "\r\n"
    };
    let source = source.replace('\n', eol);
    let anchor = anchor.replace('\n', eol);
    let actions: Vec<_> = (0..keys)
        .map(|_| KEYS[pick(&mut state) % KEYS.len()])
        .collect();
    let name = format!("cargo xtask markdown --replay {seed} {index} {keys}");
    let result = std::panic::catch_unwind(|| compare(&name, &source, &anchor, &actions));
    let replay = match result {
        Ok(replay) => replay,
        Err(error) => {
            eprintln!("复现命令 {name}\n初稿 {source:?}\n起点 {anchor:?} 后\n操作 {actions:?}");
            std::panic::resume_unwind(error);
        }
    };
    if verbose {
        println!("初稿 {source:?}　起点 {anchor:?} 后");
        for (i, (action, state)) in actions.iter().zip(&replay.states).enumerate() {
            println!(
                "{:02} {action:?} → {:?}　选区 {} → {}　{}",
                i + 1,
                state.text.to_string(),
                state.selection.anchor,
                state.selection.head,
                replay.evidence[i]
            );
        }
    }
}

#[test]
fn generated_edit_paths() {
    // 快检默认每种初稿一次。单独指定编号时打印每一步，批量执行只报告进度和失败。
    let args = std::env::var("PLINTH_MARKDOWN_REPLAY")
        .unwrap_or_else(|_| format!("233729 0 16 {}", INITIAL.len()));
    let mut parts = args.split_ascii_whitespace();
    let seed = parts
        .next()
        .unwrap()
        .parse::<u64>()
        .expect("种子必须是非负整数");
    let first = parts
        .next()
        .unwrap()
        .parse::<usize>()
        .expect("编号必须是非负整数");
    let keys = parts
        .next()
        .unwrap()
        .parse::<usize>()
        .expect("操作数必须是正整数");
    let count = parts
        .next()
        .unwrap()
        .parse::<usize>()
        .expect("组数必须是正整数");
    assert!(parts.next().is_none() && (1..=512).contains(&keys) && count > 0);
    let end = first.checked_add(count).expect("末尾编号越界");
    for i in first..end {
        trace(seed, i, keys, count == 1);
        if (i - first + 1).is_multiple_of(100) {
            eprintln!("已核对 {} / {count} 组", i - first + 1);
        }
    }
    println!(
        "逐键绘制、连续输入、延迟解析、等待时绘制、交替停顿一致，共 {count} 组，每组 {keys} 步。"
    );
}
