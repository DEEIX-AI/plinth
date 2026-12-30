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

// 给其他输入族单独的序列，保留原有种子、编号和缩短后的复现命令。
const UNICODE: &[(&str, &str)] = &[
    ("甲👩🏽‍💻乙\n\n尾", "甲"),
    ("👩‍👩‍👦‍👦 和 😀\n\n后文", "👩‍👩‍👦‍👦"),
    ("# 台北🇨🇳🇯🇵\n\n下一段", "台北🇨🇳"),
    ("前文 e\u{301}cole **粗**", "e\u{301}"),
    ("前\n\n- [ ] 👨🏻‍🎓学业\n- [x] 完成", "- [ ] "),
    ("> 1. 印度 नमस्ते\n> 2. 后项", "नमस्ते"),
    ("中文、مَرْحَبًا بالعالم 与 **عربي**", "مَرْحَبًا"),
    ("甲 [旅程✈️](記事.md) 乙", "旅程✈️"),
    ("甲 ![👍🏼](a.png) 乙", "甲 "),
    ("| 名 | 值 |\n| --- | --- |\n| 旗 | 🇵🇹 |\n\n后", "🇵🇹"),
    ("~~~txt\n⭐️ ご\n~~~\n\n后", "⭐️"),
    ("> - 编号1️⃣\n>   - 다음", "1️⃣"),
    ("前\n\n---\n\n🧑🏾‍🚀后", "🧑🏾‍🚀后"),
    ("“前”　**粗体** 「 」", "前”"),
    ("首段\n\n中间 👋🏿\n\n最后一段", "中间 "),
    ("# 标题\n\n- 🏳️‍🌈\n  - 𠀋\n- 结尾", "𠀋"),
];

// 从真实的块交界处开始。下标不依赖其他序列的长度，既有复现命令可以继续用。
const BLOCKS: &[(&str, &str)] = &[
    ("- 准备\n\n  # 标题\n\n  说明\n\n- 末", "标题"),
    ("- 准备\n\n  # 标题\n\n   说明\n\n- 末", "标题\n\n   "),
    ("> - 准备\n>\n>   # 标题\n>\n>   7\n>\n>   说明", "标题"),
    (
        "> - 准备\n>\n>   # 标题\n>\n>   7\n>\n>   说明",
        "标题\n>\n>   ",
    ),
    ("- 父\n  - 子\n\n  说明\n- 后", "子"),
    ("> - 父\n>   - 子\n>\n>   说明", "子\n>\n>   "),
    ("- 父\n\n  - 子\n\n  说明\n- 后", "父"),
    ("- 甲\n\n  标题\n  ---\n\n  说明", "甲"),
    ("- 甲\n\n  ---\n\n  乙", "甲"),
    ("> - 甲\n>\n>   ---\n>\n>   乙", "乙"),
    ("- 甲\n\n  | 名称 |\n  | --- |\n  | 茶 |", "甲"),
    ("> - 甲\n>\n>   | 名称 |\n>   | --- |\n>   | 茶 |", "茶"),
    ("- 甲\n\n  ~~~rs\n  写作\n  ~~~\n\n  说明", "甲"),
    ("- 甲\n\n  ~~~rs\n  写作\n  ~~~\n\n  说明", "~~~\n\n  "),
    ("> 9. 甲\n>\n>    $$\n>    y\n>    $$\n>\n>    乙", "甲"),
    ("- [ ] 甲\n\n  乙\n\n- [x] 末", "甲\n\n  "),
    ("1. 甲\n\n\n   乙\n\n2. 末", "甲"),
    ("> 10. 甲\n>\n>\n>     说明", "甲"),
    ("> > 10) 甲\n> >\n> >      写作", "写"),
    ("- 父\n  - 子\n\n    续段\n- 末", "续"),
];

const BLOCK_KEYS: &[Action] = &[
    Key(K::Delete),
    Key(K::Backspace),
    Key(K::ArrowLeft),
    Key(K::ArrowRight),
    Key(K::Enter),
    Clipboard("- 甲\n- 乙"),
    Clipboard("一\n二\n\n三"),
    PlainClipboard("一\n二"),
    Clipboard("甲\n"),
    Clipboard("# 标题"),
    Clipboard("> 甲"),
];

// 同一份原文里既有不占版面的链接定义，也有排到最后的脚注。
// 让相同的按键分别从正文、定义、续段和看起来像定义的字面文本开始。
const NOTES: &[(&str, &str)] = &[
    ("甲文[^茶]之后\n\n[^茶]: 一杯茶\n\n乙文", "之后"),
    ("甲文[^茶]之后\n\n[^茶]: 一杯茶\n\n乙文", "一杯茶\n\n"),
    ("甲文[^茶]之后\n\n[^茶]: 一杯茶\n\n乙文", "之后\n\n"),
    ("甲文[^茶]之后\n\n[^茶]: 一杯茶\n\n乙文", "[^茶]: "),
    ("甲文[^茶]之后\n\n[^茶]: 一杯茶\n\n乙文", "乙文"),
    ("文[^2][^1]\n\n[^1]: 茶\n\n[^2]: 水", "茶"),
    ("文[^2][^1]\n\n[^1]: 茶\n\n[^2]: 水", "[^2]: "),
    ("甲\n\n[^1]: 一\n\n    续段\n\n后文", "续段"),
    ("甲\n\n[^1]: 一\n\n    续段\n\n后文", "一\n\n    "),
    ("甲\n\n   [^有 空]: 注\n\n乙", "甲"),
    ("- 甲\n\n  [^茶]: 注\n\n  乙", "甲"),
    ("> 甲\n>\n> [^茶]: 注\n>\n> 乙", "甲"),
    ("甲[茶]乙\n\n[茶]: a.md\n\n尾", "乙"),
    ("甲[茶]乙\n\n[茶]:\n   <a.md>\n\n尾", "乙\n\n"),
    ("[茶]\n\n> - [茶]: a.md\n\n尾", "[茶]"),
    ("甲\n\n\\[^茶]: 普通\n\n尾", "甲"),
    ("甲\n\n~~~\n[^茶]: 代码\n~~~\n\n尾", "代码"),
    ("甲\n\n[^没写完\n\n乙", "完"),
    ("**甲乙丙**\n\n尾", "乙"),
    ("# 标题\n\n下一段\n\n", "下一段\n\n"),
];

const NOTE_KEYS: &[Action] = &[
    InsertFootnote,
    InsertFootnote,
    Undo,
    Redo,
    Key(K::Delete),
    Key(K::Backspace),
    Character("^", C::Digit6),
    Character(":", C::Semicolon),
    Clipboard("[^茶]"),
    Clipboard("[^茶]: 说明"),
    Clipboard("[茶]: a.md"),
    After(1000, &Type("b")),
    After(1001, &Type("c")),
];

const SELECTIONS: &[Action] = &[
    ExtendRight,
    ExtendUp,
    ExtendDown,
    ExtendLeft,
    ExtendRight,
    ExtendDown,
    Key(K::ArrowUp),
    Key(K::ArrowDown),
    Undo,
    Redo,
    CancelComposition,
];

const MULTILINGUAL: &[Action] = &[
    Commit("你"),
    Commit("好"),
    Commit("，"),
    Commit("💡"),
    Clipboard("👨🏿‍💻"),
    Clipboard("е\u{301}"),
    Clipboard("🌈\nνέος"),
    Clipboard("👨‍👩‍👦‍👦"),
    Clipboard("【】"),
    Clipboard("✈️"),
];

// 行首尾最容易在容器、隐藏标记、文字选择与后台刷新交叉时失去原文边界。
// 每组先走一次行首尾，再混入原有按键。不改变其他场景的随机序列。
const EDGES: &[(&str, &str)] = &[
    ("- 父\n  - **茶** 后\n- 末", "后"),
    ("- 父\n  - 乙\n\n    前 `茶`\n\n尾", "前"),
    ("> 1. 甲\n>    - 子\n>\n>      **茶** 后", "后"),
    ("- 甲\n  - # **茶** 后", "后"),
    ("- 甲  \n  [茶](a) 后", "后"),
    ("> 甲\n> [**茶**](./x) 后", "后"),
    ("- 前 [茶][]\n\n[茶]: /x", "前"),
    ("1. [茶][x]\n\n[x]: /x", "茶"),
    ("[茶][x]\n\n[x]: /x", "[茶][x]"),
    ("[茶][x]\n\n无定义", "茶"),
    ("# [茶][x] 后\n\n[x]: /x", "后"),
    ("- [x] 前 ~~茶~~  \n- [ ] 乙", "前"),
    ("> ~~~\n>   > 茶\n> ~~~\n\n乙", "茶"),
    ("- 父\n  - > ```text\n    > **茶** 后\n    > ```", "后"),
    ("> 甲\n>\n>     **茶** 后\n\n乙", "后"),
    ("- 甲\n\n      一\n      > 茶\n\n乙", "茶"),
    ("| 前 | 后 |\n| --- | --- |\n| **茶** | 乙 |", "茶"),
    ("前\n\n---\n\n后文", "后文"),
    ("- 👩🏽‍💻 **茶** 后\n- 乙", "👩🏽‍💻"),
    (
        "**把一段文字写到下一行，继续写到换行，再回头看。把一段文字写到下一行，继续写到换行，再回头看。请把这里再读一遍。** 末",
        "这里",
    ),
];

const EDGE_MOVES: &[Action] = &[Key(K::Home), Key(K::End), ExtendHome, ExtendEnd];
const EDGE_KEYS: &[Action] = &[
    Commit("又"),
    Character("7", C::Digit7),
    Clipboard("**茶**"),
    Clipboard("[茶][x]"),
    Undo,
    Redo,
];

#[derive(Clone, Copy)]
enum Profile {
    Original,
    View,
    Unicode,
    Ime,
    Blocks,
    Notes,
    Edges,
}

impl Profile {
    fn prefix(self) -> &'static str {
        match self {
            Self::Original => "",
            Self::View => "view ",
            Self::Unicode => "unicode ",
            Self::Ime => "ime ",
            Self::Blocks => "blocks ",
            Self::Notes => "notes ",
            Self::Edges => "edges ",
        }
    }

    fn initial(self, index: usize) -> (String, &'static str) {
        let samples = match self {
            Self::Original | Self::View | Self::Ime => INITIAL,
            Self::Unicode => UNICODE,
            Self::Blocks => BLOCKS,
            Self::Notes => NOTES,
            Self::Edges => EDGES,
        };
        let (text, anchor) = samples[index % samples.len()];
        if !matches!(self, Self::View) {
            return (text.to_owned(), anchor);
        }
        // 保持元数据位于文首。其他样本轮流靠近视口底边、远离首屏或接近文尾。
        let section = "滚动参照。上下移动后继续输入。\n\n";
        let round = index / samples.len();
        let before = if text.starts_with("---\nname:") {
            0
        } else {
            [12, 18, 25, 32][(index % samples.len() + round) % 4]
        };
        let after = if before > 0 && (index % 3 + round % 3).is_multiple_of(3) {
            0
        } else {
            14
        };
        let mut note = section.repeat(before);
        note.push_str(text);
        if after > 0 {
            note.push_str("\n\n");
            note.push_str(&section.repeat(after));
        }
        (note, anchor)
    }

    // 以短串模拟候选的变化、清空、提交和打断。每个事件仍占一步，
    // 所以截断到第 K 步可以停在拼音可见时，也可以停在清空与提交之间。
    fn actions(self, state: &mut u64, keys: usize) -> Vec<Action> {
        let mut actions = Vec::with_capacity(keys);
        while actions.len() < keys {
            let choice = pick(state);
            if matches!(self, Self::Edges) && (actions.is_empty() || choice.is_multiple_of(5)) {
                actions.push(EDGE_MOVES[(choice / 5) % EDGE_MOVES.len()]);
            } else if matches!(self, Self::Ime) && choice.is_multiple_of(5) {
                actions.extend([Preedit("z"), Preedit("zhong")]);
                match pick(state) % 6 {
                    0 => actions.push(ImeCommit("中")),
                    1 => actions.push(CancelComposition),
                    2 => actions.extend([Preedit(""), ImeCommit("中")]),
                    3 => actions.extend([Preedit(""), RestartIme, ImeCommit("中")]),
                    4 => actions.extend([Preedit(""), Key(K::ArrowLeft), ImeCommit("中")]),
                    _ => actions.extend([Preedit("zh"), Preedit("zhi"), ImeCommit("纸")]),
                }
            } else {
                actions.push(self.action(choice));
            }
        }
        actions.truncate(keys);
        actions
    }

    fn action(self, choice: usize) -> Action {
        let extra = match self {
            Self::Original => return KEYS[choice % KEYS.len()],
            Self::View | Self::Ime => &[][..],
            Self::Unicode => MULTILINGUAL,
            Self::Blocks => BLOCK_KEYS,
            Self::Notes => NOTE_KEYS,
            Self::Edges => EDGE_KEYS,
        };
        let i = choice % (KEYS.len() + SELECTIONS.len() + extra.len());
        if i < KEYS.len() {
            KEYS[i]
        } else if i < KEYS.len() + SELECTIONS.len() {
            SELECTIONS[i - KEYS.len()]
        } else {
            extra[i - KEYS.len() - SELECTIONS.len()]
        }
    }
}

fn pick(state: &mut u64) -> usize {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 32) as usize
}

fn trace(profile: Profile, seed: u64, index: usize, keys: usize, verbose: bool) {
    let mut state = seed.wrapping_add((index as u64).wrapping_mul(1_073_932_097));
    let (source, anchor) = profile.initial(index);
    let eol = if pick(&mut state).is_multiple_of(2) {
        "\n"
    } else {
        "\r\n"
    };
    let source = source.replace('\n', eol);
    let anchor = anchor.replace('\n', eol);
    let actions = profile.actions(&mut state, keys);
    let name = format!(
        "cargo xtask markdown --replay {}{seed} {index} {keys}",
        profile.prefix()
    );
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
    let profile = match parts.next() {
        None => Profile::Original,
        Some("view") => Profile::View,
        Some("unicode") => Profile::Unicode,
        Some("ime") => Profile::Ime,
        Some("blocks") => Profile::Blocks,
        Some("notes") => Profile::Notes,
        Some("edges") => Profile::Edges,
        Some(other) => panic!("未知场景 {other}"),
    };
    assert!(parts.next().is_none() && (1..=512).contains(&keys) && count > 0);
    let end = first.checked_add(count).expect("末尾编号越界");
    for i in first..end {
        trace(profile, seed, i, keys, count == 1);
        if (i - first + 1).is_multiple_of(100) {
            eprintln!("已核对 {} / {count} 组", i - first + 1);
        }
    }
    println!(
        "逐键绘制、连续输入、延迟解析、等待时绘制、交替停顿一致，共 {count} 组，每组 {keys} 步。"
    );
}

#[test]
fn generated_view_and_unicode_paths() {
    for (profile, samples) in [(Profile::View, INITIAL), (Profile::Unicode, UNICODE)] {
        for i in 0..samples.len() {
            trace(profile, 233729, i, 16, false);
        }
    }
}

#[test]
fn generated_composition_paths() {
    for i in 0..INITIAL.len() {
        trace(Profile::Ime, 233729, i, 21, false);
    }
}

#[test]
fn generated_list_block_paths() {
    for i in 0..BLOCKS.len() {
        trace(Profile::Blocks, 233729, i, 16, false);
    }
}

#[test]
fn generated_definition_paths() {
    for i in 0..NOTES.len() {
        trace(Profile::Notes, 233729, i, 16, false);
    }
}

#[test]
fn generated_line_edge_paths() {
    for i in 0..EDGES.len() {
        trace(Profile::Edges, 233729, i, 20, false);
    }
}
