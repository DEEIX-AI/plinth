use super::{LinkTarget, parse, parse_for_editing, reparse_for_editing, reparse_local_bounded};

fn check_update(source: &str, old: std::ops::Range<usize>, insert: &str, local: bool) {
    let mut text = source.to_owned();
    text.replace_range(old.clone(), insert);
    let new = old.start..old.start + insert.len();
    for editing in [false, true] {
        let full = |s: &str, position| {
            if editing {
                parse_for_editing(s, Default::default(), position)
            } else {
                parse(s)
            }
        };
        let mut doc = full(source, old.start);
        let line = |b: usize| text[..b].matches('\n').count();
        let slice = |range: std::ops::Range<usize>| text[range].to_owned();
        let accepted = if editing {
            reparse_for_editing(
                &mut doc,
                old.clone(),
                new.clone(),
                text.len(),
                line,
                slice,
                65536,
            )
        } else {
            reparse_local_bounded(
                &mut doc,
                old.clone(),
                new.clone(),
                text.len(),
                line,
                slice,
                65536,
            )
        };
        assert_eq!(accepted, local, "editing={editing}, bytes={}", source.len());
        let expected = if accepted {
            full(&text, new.end)
        } else {
            full(source, old.start)
        };
        assert_eq!(doc.links_with_text(), expected.links_with_text());
        assert_eq!(doc, expected);
    }
}

#[test]
fn quoted_reference_across_a_transient_cut_keeps_the_first_definition() {
    for eol in ["\n", "\r\n"] {
        for transient in [
            "```",
            "~~~rs",
            "```rs\nlet x = 42;",
            "$$\n\n后文\n\n$$\nx\n$$",
        ] {
            for (before, after) in [
                ("[Foo]", "> - [foo]: /one"),
                ("> [foo]: /one", "[Foo]"),
                ("[foo]: /one", "[FOO]: /two\n\n[Foo]"),
                ("[Foo][]", "[FOO]: /one\n\n[foo]: /two"),
                ("[Foo][栏]", "> [栏]:\n>   /one"),
            ] {
                let source = format!("{before}\n\n{transient}\n\n{after}\n").replace('\n', eol);
                let at = before.len() + 2 * eol.len() + 2;
                let doc = parse_for_editing(&source, Default::default(), at);
                assert!(doc.has_transient_blocks, "{source:?}");
                assert_eq!(
                    doc.links_with_text(),
                    [(
                        source.find("Foo").unwrap()..source.find("Foo").unwrap() + 3,
                        LinkTarget::LocalPath("/one".into()),
                        "Foo"
                    )],
                    "{source:?}"
                );
            }
        }
    }
}

#[test]
fn quoted_reference_respects_the_parsers_global_expansion_limit() {
    // 一百次解析同一个长地址，正好用完全文可展开的字节。仅改前方的普通正文。
    let mut text = format!(
        "plain\n\n{}\n\n[x]: /{}\n\n",
        "[x] ".repeat(101),
        "m".repeat(999)
    );
    text.push_str(&"p".repeat(100_000 - text.len()));
    assert_eq!(parse(&text).links_with_text().len(), 100);
    let longer = text.replacen("plain", "plain中", 1);
    assert_eq!(parse(&longer).links_with_text().len(), 101);
    check_update(&text, 5..5, "中", false);
    check_update(&longer, 5..8, "", false);
}

#[test]
fn quoted_reference_reads_unchanged_definitions_without_reparsing_the_whole_note() {
    for eol in ["\n", "\r\n"] {
        let text = "---\ntitle: 标题\n---\n\n前文\n\n第0段 写作起点，参见 [资料0] 和 [旧][I]。\n\n后文\n\n> - [资料0]: /ref/0\n\n[i]: old.md \"标题\"\n\n[I]: new.md\n".replace('\n',eol);
        let at = text.find('，').unwrap();
        let label = text.find("资料0").unwrap();
        let target = text.find("old.md").unwrap();
        let links = parse(&text);
        assert_eq!(
            links.links_with_text()[0].1,
            LinkTarget::LocalPath("/ref/0".into())
        );
        assert_eq!(
            links.links_with_text()[1].1,
            LinkTarget::LocalPath("old.md".into())
        );
        check_update(&text, at..at, "中", true);
        check_update(&text, at..at, "[i] [不存在]", true);
        check_update(&text, label..label + "资料0".len(), "i", true);
        check_update(&text, at..at, "![alt][资料0]", true);
        check_update(&text, target..target + 6, "next.md", false);
        check_update(&text, at..at, "\n\n[i]: /earlier\n\n", false);
    }
}

#[test]
fn quoted_reference_remains_visible_even_when_the_incremental_index_is_too_large() {
    // 很多方括号实际位于代码中。即使不保留快路索引，临时拆开的前后文仍是同一篇。
    let before = format!("```txt\n{}\n```\n\n[资料]\n\n", "[".repeat(9_000));
    let src = format!("{before}~~~\n\n> [资料]: /real\n");
    let live = parse_for_editing(&src, Default::default(), before.len() + 3);
    assert!(live.has_transient_blocks);
    assert_eq!(live.links_with_text().len(), 1);
    assert_eq!(
        live.links_with_text()[0].1,
        LinkTarget::LocalPath("/real".into())
    );
}

#[test]
fn quoted_reference_can_change_label_and_return_to_the_original_after_many_edits() {
    let mut text = "前文\n\n文中 [Straße] 与 [乙][二]。\n\n后文\n\n[STRASSE]: a.md\n\n[二]: b.md\n"
        .to_string();
    let mut doc = parse(&text);
    for (from, to) in [
        ("前文", "新前文 [二]"),
        ("新前文 [二]", "开头"),
        ("Straße", "二"),
        ("[二] 与", "[X] 和"),
        ("后文", "[二] [Straße]"),
        ("乙", "甲"),
        ("甲", "乙"),
        ("X", "STRASSE"),
    ] {
        let start = text.find(from).unwrap();
        text.replace_range(start..start + from.len(), to);
        let accepted = reparse_local_bounded(
            &mut doc,
            start..start + from.len(),
            start..start + to.len(),
            text.len(),
            |b| text[..b].matches('\n').count(),
            |r| text[r].to_owned(),
            65536,
        );
        let expected = parse(&text);
        // 最后一个正文块的窗口一直延伸到文末定义，须拒绝，不能把失败的更新带到下一步。
        assert_eq!(accepted, from != "后文", "{from:?} -> {to:?}");
        if accepted {
            assert_eq!(doc, expected);
        } else {
            doc = expected;
        }
    }
    assert_eq!(doc.links_with_text().len(), 4);
    assert_eq!(
        doc.links_with_text()[0].1,
        LinkTarget::LocalPath("a.md".into())
    );
}

#[test]
fn quoted_reference_shadowed_by_a_shorter_definition_obeys_one_expansion_budget() {
    let target = format!("/{}", "m".repeat(999));
    let prefix = format!("[id]: {target}\n\n");
    let source = format!(
        "{prefix}~~~\n\n[id]: /other\n\n{}末尾\n",
        "[**注**][id] ".repeat(105)
    );
    let live = parse_for_editing(&source, Default::default(), prefix.len() + 3);
    let links = live.links_with_text();
    assert_eq!(links.len(), 100);
    assert!(
        links
            .iter()
            .all(|(_, to, _)| *to == LinkTarget::LocalPath(target.clone()))
    );
    let Some(super::Block::Paragraph(p)) = live.blocks.last() else {
        panic!("missing trailing text")
    };
    assert!(
        p.text
            .ends_with(&format!("{}末尾", "[**注**][id] ".repeat(5)))
    );
}
