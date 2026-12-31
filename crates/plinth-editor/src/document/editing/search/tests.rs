//! 文件内查找与替换的测试：大小写折叠、字符偏移、跨行匹配、整词、回退到 `fancy-regex`，
//! 以及文档改动与结果达到上限之后继续搜索。

use super::*;
use crate::Command;
use plinth_search::is_multiline;

fn query(text: &str) -> Search {
    Search::with_query(text)
}

#[test]
fn case_insensitive_and_wraps() {
    let doc = Document::from_text(DocumentId(1), "Foo foo\nFOO");
    let mut search = query("foo");
    search.update(&doc);
    assert!(search.is_complete());
    assert_eq!(search.matches(), &[(0, 3), (4, 7), (8, 11)]);
    assert_eq!(search.lines(), &[0, 1]);
    assert_eq!(search.next_from(5, false), Some((8, 11)));
    assert_eq!(search.next_from(9, false), Some((0, 3)));
    assert_eq!(search.next_from(4, true), Some((0, 3)));
    assert_eq!(search.next_from(0, true), Some((8, 11)));

    search.toggle_case_sensitive();
    search.update(&doc);
    assert_eq!(search.matches(), &[(4, 7)]);
}

#[test]
fn newlines_in_a_regex_match_across_lines() {
    // 正则里含 `\n`、`\r`、`\W` 时跨行查找，`\n` 能匹配任意一种换行符。
    assert!(is_multiline("a\\nb", true) && is_multiline("a\\Wb", true));
    assert!(!is_multiline("a\\nb", false) && !is_multiline("a\\sb", true));

    let doc = Document::from_text(DocumentId(1), "a\r\nb\nc\rd\nx");
    let mut search = query("a\\nb|b\\nc|c\\nd");
    search.toggle_regex();
    search.update(&doc);
    assert!(search.is_complete());
    assert_eq!(search.matches(), &[(0, 4), (5, 8)]);
    assert_eq!(search.lines(), &[0, 1, 2, 3]);

    // `^`、`$` 仍按行首、行尾匹配；`\W` 也能跨过换行；终点落在换行之后的匹配不计入下一行。
    let mut search = query("^d$|c\\Wd|x\\n?");
    search.toggle_regex();
    search.update(&doc);
    assert_eq!(search.matches(), &[(5, 8), (9, 10)]);
    let mut search = query("b\\n");
    search.toggle_regex();
    search.update(&doc);
    assert_eq!(search.matches(), &[(3, 5)]);
    assert_eq!(search.lines(), &[1]);

    // 替换时 `\n` 换成文档的换行符，分组引用同样展开。
    let mut doc = Document::from_text(DocumentId(1), "key\r\nvalue\r\nkey\r\nother");
    doc.line_ending = plinth_core::LineEnding::CrLf;
    let mut search = query("(key)\\n(value)");
    search.toggle_regex();
    search.set_replacement("$2\\n$1");
    assert_eq!(search.replace_all(&mut doc), Ok(1));
    assert_eq!(
        doc.text().rope().unwrap().to_string(),
        "value\r\nkey\r\nkey\r\nother"
    );
}

#[test]
fn lookaround_and_backreferences_fall_back_to_fancy_regex() {
    let doc = Document::from_text(
        DocumentId(1),
        "price: $100, cost: $200\nfoo foo bar baz baz\n中文中文",
    );
    let found = |q: &str| {
        let mut search = query(q);
        search.toggle_regex();
        search.update(&doc);
        assert!(search.error().is_none(), "{q}: {:?}", search.error());
        search.matches().to_vec()
    };
    // 覆盖后顾、前瞻（含否定形式）、反向引用和长度不定的后顾；仍然不区分大小写。
    assert_eq!(found(r"(?<=\$)\d+"), [(8, 11), (20, 23)]);
    assert_eq!(found(r"(?<=PRICE: \$|cost: \$)\d+"), [(8, 11), (20, 23)]);
    assert_eq!(found(r"(?<=\w+: \$)2"), [(20, 21)]);
    assert_eq!(found(r"foo(?! bar)"), [(24, 27)]);
    assert_eq!(found(r"\b(\w+) \1\b"), [(24, 31), (36, 43)]);
    assert_eq!(found(r"(中文)\1"), [(44, 48)]);
    // 语法有误时，错误不能只是 `regex` 给出的「not supported」，应当带上 `fancy-regex` 的具体原因。
    let mut search = query(r"(?<=a");
    search.toggle_regex();
    search.update(&doc);
    assert!(search.error().is_some_and(|e| !e.contains("not supported")));

    // 含反向引用的查询在替换时同样展开分组引用，两个重复的词都换成第一个分组。
    let mut doc = Document::from_text(DocumentId(1), "foo foo bar baz baz");
    let mut search = query(r"(\w+) \1");
    search.toggle_regex();
    search.set_replacement("$1");
    assert_eq!(search.replace_all(&mut doc), Ok(2));
    assert_eq!(doc.text().rope().unwrap().to_string(), "foo bar baz");
}

#[test]
fn replace_current_then_all() {
    let mut doc = Document::from_text(DocumentId(1), "a = 1\nb = 2\nc = 3");
    let mut search = query("=");
    search.set_replacement(":");

    // 选区不是匹配时不替换。
    assert_eq!(search.replace_current(&mut doc), Ok(false));

    doc.selection = Selection::new(2, 3);
    assert_eq!(search.replace_current(&mut doc), Ok(true));
    assert_eq!(doc.text().substring(0, 17), "a : 1\nb = 2\nc = 3");
    assert_eq!(doc.selection, Selection::point(3));

    assert_eq!(search.replace_all(&mut doc), Ok(2));
    assert_eq!(doc.text().substring(0, 17), "a : 1\nb : 2\nc : 3");

    // 全部替换是一次修改，撤销一次即可恢复。
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text().substring(0, 17), "a : 1\nb = 2\nc = 3");
}

/// 一直搜索到底（每次 `update` 只搜一个时间片）。
fn search_all(search: &mut Search, doc: &Document) {
    search.update(doc);
    while !search.is_complete() {
        search.update(doc);
    }
}

#[test]
fn edits_keep_the_matches_above_them() {
    let text: String = (0..500).map(|i| format!("foo {i} foo\n")).collect();
    let mut doc = Document::from_text(DocumentId(1), &text);
    let mut search = query("foo");
    search_all(&mut search, &doc);
    let revision = doc.revision;
    // 在第 300 行插入一处、在第 400 行删除一处：之前的结果保留，之后的从第 300 行继续搜索。
    for (line, insert) in [(300, "foo "), (400, "")] {
        let at = doc.text().line_start(line);
        let to = if insert.is_empty() { at + 4 } else { at };
        doc.set_selections(vec![Selection::new(at, to)], 0);
        doc.execute(Command::Insert(insert.into()), 10, 4);
    }
    assert_eq!(doc.unchanged_lines_since(revision), 300);
    search.update(&doc);
    assert!(search.matches().len() >= 600, "更改之上的结果还在");
    search_all(&mut search, &doc);
    let mut fresh = query("foo");
    search_all(&mut fresh, &doc);
    assert_eq!(search.matches(), fresh.matches());
    assert_eq!(search.lines(), fresh.lines());
}

/// 回归：正则回溯超过上限时，那一行按没有匹配处理，计数和「全部替换」都当作结果完整。
#[test]
fn regex_backtracking_limits_are_reported() {
    let mut doc = Document::from_text(DocumentId(1), &format!("{}bc\naac", "a".repeat(40)));
    // 反向引用把它交给 `fancy-regex`；第一行有 `c`，整块预查放行，`(a|aa)+` 在那一行上的
    // 回溯次数随长度指数增长。
    let mut search = query(r"(a|aa)+\1c");
    search.toggle_regex();
    search.update(&doc);
    assert!(search.is_complete());
    assert_eq!(search.matches(), &[(43, 46)]);
    assert!(search.gave_up() && !search.is_truncated());
    search.set_replacement("x");
    assert_eq!(
        search.replace_all(&mut doc),
        Err(t!("editor-replace-all-gave-up"))
    );
    // 查询变了，从头查找，标记随之清除。
    search.set_query("aac");
    search.toggle_regex();
    search.update(&doc);
    assert!(!search.gave_up());
    assert_eq!(search.matches(), &[(43, 46)]);
}

#[test]
fn replace_only_requested_matches_skips_stale_ranges_and_keeps_captures() {
    let source = "甲1 乙2 丙3 丁4\r\n戊5";
    let mut doc = Document::from_text(DocumentId(1), source);
    let mut search = query(r"(\p{Han})(\d)");
    search.toggle_regex();
    search.set_replacement("$2$1");
    let targets = [(0, 1), (3, 5), (7, 8), (13, 15)];
    assert_eq!(search.replace_ranges(&mut doc, &targets), Ok(2));
    assert_eq!(
        doc.text().rope().unwrap().to_string(),
        "甲1 2乙 丙3 丁4\r\n5戊"
    );
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text().rope().unwrap().to_string(), source);

    let mut end = query("$");
    end.toggle_regex();
    end.set_replacement("!");
    assert_eq!(end.replace_ranges(&mut doc, &[(11, 11), (15, 15)]), Ok(2));
    assert_eq!(
        doc.text().rope().unwrap().to_string(),
        "甲1 乙2 丙3 丁4!\r\n戊5!"
    );
}
