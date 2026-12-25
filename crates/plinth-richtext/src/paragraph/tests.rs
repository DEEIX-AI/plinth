use super::*;

fn texts(lines: &[&str], kind: Kind) -> Vec<String> {
    change(lines, kind).into_iter().map(|l| l.text).collect()
}

#[test]
fn quotes_and_lists_toggle_on_every_selected_line() {
    assert_eq!(texts(&["一", "", "二"], Kind::Quote), ["> 一", "", "> 二"]);
    assert_eq!(texts(&["> 一", ">> 二"], Kind::Quote), ["一", "> 二"]);
    assert_eq!(texts(&["一", "二"], Kind::Ordered), ["1. 一", "2. 二"]);
    assert_eq!(texts(&["- 一", "* 二"], Kind::Ordered), ["1. 一", "2. 二"]);
    assert_eq!(texts(&["1. 一", "2. 二"], Kind::Ordered), ["一", "二"]);
    // 任务框在三向列表切换中与无序/有序正交。
    assert_eq!(texts(&["1. [x] 做完"], Kind::Bullet), ["- 做完"]);
    assert_eq!(texts(&["- [ ] 待办"], Kind::Bullet), ["- 待办"]);
    assert_eq!(texts(&["- [ ] 待办"], Kind::Ordered), ["1. 待办"]);
    assert_eq!(texts(&["1. 项"], Kind::Task), ["- [ ] 项"]);
    assert_eq!(texts(&["- [ ] 待办"], Kind::Task), ["待办"]);
    assert_eq!(
        texts(&["- [x] 完成", "- 普通"], Kind::Task),
        ["- [x] 完成", "- [ ] 普通"]
    );
    // 引用里的列表保留引用和缩进。
    assert_eq!(texts(&[">   二"], Kind::Bullet), [">   - 二"]);
}

#[test]
fn nested_lists_continuations_empty_lines_and_indented_headings() {
    // 多级嵌套无序列表 <-> 有序列表，按层级重新编号并同步移动子项缩进。
    let bullet_nested = &["- a", "  - b", "  - c", "    - d", "- e"];
    let ordered_nested = texts(bullet_nested, Kind::Ordered);
    assert_eq!(
        ordered_nested,
        ["1. a", "   1. b", "   2. c", "      1. d", "2. e"]
    );
    let ordered_refs: Vec<&str> = ordered_nested.iter().map(String::as_str).collect();
    assert_eq!(texts(&ordered_refs, Kind::Bullet), *bullet_nested);
    // 整段取消列表时，子项同步去缩进避免变成 4 格缩进代码。
    assert_eq!(
        texts(bullet_nested, Kind::Bullet),
        ["a", "b", "c", "d", "e"]
    );
    assert_eq!(
        texts(&ordered_refs, Kind::Ordered),
        ["a", "b", "c", "d", "e"]
    );

    // 只选中子项时保留相对于父项的缩进。
    assert_eq!(texts(&["  - 子"], Kind::Bullet), ["  子"]);

    // 续行不转化为新的列表项，并随父项记号宽度同步平移。
    assert_eq!(
        texts(&["- a", "  b", "- c"], Kind::Ordered),
        ["1. a", "   b", "2. c"]
    );
    assert_eq!(texts(&["- a", "  b", "- c"], Kind::Bullet), ["a", "b", "c"]);

    // 单空行写入对应前缀；多行选区中的空行保持不变。
    assert_eq!(texts(&[""], Kind::Bullet), ["- "]);
    assert_eq!(texts(&[""], Kind::Ordered), ["1. "]);
    assert_eq!(texts(&[""], Kind::Task), ["- [ ] "]);
    assert_eq!(texts(&[""], Kind::Quote), ["> "]);
    assert_eq!(texts(&[""], Kind::Heading(2)), ["## "]);
    assert_eq!(change_with_bullet(&[""], Kind::Task, '*')[0].text, "* [ ] ");
    assert_eq!(texts(&["- a", "", "- b"], Kind::Bullet), ["a", "", "b"]);

    // 缩进的 ATX 标题再次切换同级时还原为正文。
    assert_eq!(texts(&["  # title"], Kind::Heading(1)), ["  title"]);
}

#[test]
fn wiki_link_targets_and_callout_headers_are_detected() {
    assert_eq!(wiki_link_target("[["), Some((2, WikiTarget::Note)));
    assert_eq!(
        wiki_link_target("参考 [[dir/note"),
        Some((9, WikiTarget::Note))
    );
    assert_eq!(
        wiki_link_target("跳到 [[#小节"),
        Some((10, WikiTarget::Heading))
    );
    assert_eq!(wiki_link_target("[[note|别名"), None);
    assert_eq!(wiki_link_target("[[note]] 后"), None);
    assert_eq!(wiki_link_target("[[note#anchor"), None);
    assert_eq!(wiki_link_target("`[[note"), None);
    assert_eq!(slash("[[dir/"), None);

    assert_eq!(callout_kind_target("> [!"), Some(4));
    assert_eq!(callout_kind_target("> [!wa"), Some(4));
    assert_eq!(callout_kind_target("> [!note]"), None);
    assert_eq!(callout_kind_target("[!note"), None);

    let header = callout_header("> [!Tip] 自定义标题").expect("callout header");
    assert_eq!(header.alert, plinth_markdown::Alert::Tip);
    assert_eq!(header.quote_end, 2);
    assert_eq!(header.marker, 2..8);
    assert_eq!(&"> [!Tip] 自定义标题"[header.trailing], " 自定义标题");
    assert!(callout_header("> [!UNKNOWN]").is_none());
}

#[test]
fn review_regressions_fences_quoted_blanks_continuations_and_siblings() {
    // Fenced code inside list items stays continuation lines, not new list items.
    assert_eq!(
        texts(
            &["- a", "  ```md", "  - fake", "  ```", "- b"],
            Kind::Ordered
        ),
        ["1. a", "   ```md", "   - fake", "   ```", "2. b"]
    );
    // Loose quoted lists keep quote-only blank separators untouched.
    assert_eq!(
        texts(&["> - a", ">", "> - b"], Kind::Bullet),
        ["> a", ">", "> b"]
    );
    // Parent continuation after nested child stays attached to parent (not turned into a list item).
    assert_eq!(
        texts(
            &["- parent", "  - child", "", "  parent cont"],
            Kind::Bullet
        ),
        ["parent", "child", "", "parent cont"]
    );
    // Nested blockquote inside list item is preserved.
    assert_eq!(
        texts(&["- a", "  > quote", "- b"], Kind::Ordered),
        ["1. a", "   > quote", "2. b"]
    );
    // Ordered -> Bullet keeps siblings as siblings when indent < old content_col.
    assert_eq!(
        texts(&["1. first", "  2. second"], Kind::Bullet),
        ["- first", "- second"]
    );
    // Plain indented lines do not over-indent when converting to ordered.
    assert_eq!(texts(&["a", " b"], Kind::Ordered), ["1. a", " 2. b"]);
    // Single whitespace-only line with 4+ spaces does not emit indented code.
    assert_eq!(texts(&["    "], Kind::Bullet), ["- "]);
    assert_eq!(texts(&["    "], Kind::Heading(1)), ["# "]);
    assert_eq!(texts(&["  "], Kind::Quote), ["> "]);
}
