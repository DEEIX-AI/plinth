//! `markdown` 解析的测试：块与行内样式、表格与行内文字、HTML、脚注、数学与 mermaid 代码块。

use super::*;

#[test]
fn source_blank_rows_include_separators_but_exclude_hidden_reference_definitions() {
    let doc = parse("\r\n甲\r\n \r\n\t\r\n\r\n乙\r\n\r\n");
    let rows = &doc.blank_rows;
    assert_eq!(&rows.offsets()[rows.before(0)], &[0, 2]);
    assert_eq!(&rows.offsets()[rows.before(1)], &[7, 10, 13, 15]);
    assert_eq!(&rows.offsets()[rows.after()], &[20, 22, 23]);
    let doc = parse("- 甲\n- 乙\n\n\n下一段\n\n ");
    let rows = &doc.blank_rows;
    assert!(rows.before(0).is_empty());
    assert_eq!(&rows.offsets()[rows.before(1)], &[12, 13, 14]);
    assert_eq!(&rows.offsets()[rows.after()], &[24, 25, 27]);
    let rows = parse("甲\n\n  # 下一段").blank_rows;
    assert_eq!(&rows.offsets()[rows.before(1)], &[4, 5]);
    let doc = parse("甲\n\n[ref]: https://example.com\n\n\n乙\n");
    assert!(doc.blank_rows.before(0).is_empty());
    assert!(doc.blank_rows.before(1).is_empty());
    assert_eq!(doc.blank_rows.after().len(), 2);
    let rows = parse("甲\n\n乙").blank_rows;
    assert_eq!(&rows.offsets()[rows.before(1)], &[4, 5]);
}

fn paragraph(block: &Block) -> &Inline {
    match block {
        Block::Paragraph(inline) => inline,
        other => panic!("不是段落：{other:?}"),
    }
}

#[test]
fn image_source_window_distinguishes_wiki_dimensions_from_alts() {
    for (source, wiki, expected_alt, width, height) in [
        (
            "![[attack-rate-heatmap.png|300]]",
            true,
            "",
            Some(300),
            None,
        ),
        ("![[图.png|300x100]]", true, "", Some(300), Some(100)),
        ("![[图.png|热力图]]", true, "热力图", None, None),
        ("![300](图.png)", false, "300", None, None),
        ("![说明|120](图.png)", false, "说明", Some(120), None),
    ] {
        let doc = parse(source);
        let image = &paragraph(&doc.blocks[0]).images[0];
        assert_eq!(image.wiki, wiki, "{source}");
        assert_eq!(image.alt, expected_alt, "{source}");
        assert_eq!(image.width, width.map(Length::Px), "{source}");
        assert_eq!(image.height, height, "{source}");
    }
}

#[test]
fn currency_ranges_preserve_dollar_signs_in_preview_and_copy() {
    for source in ["从 $5–$10 美元", "$100-$200", "价格 $5 到 $10 元"] {
        let doc = parse(source);
        let inline = paragraph(&doc.blocks[0]);
        assert_eq!(inline.text, source);
        assert!(
            inline
                .runs()
                .all(|(_, style)| style.flags & Style::MATH == 0)
        );
        assert_eq!(super::clipboard::formatted(source).0, source);
    }

    let doc = parse("公式 $x^2$ 和代码 `$5-$10`");
    let inline = paragraph(&doc.blocks[0]);
    assert!(
        inline
            .runs()
            .any(|(range, style)| &inline.text[range] == "x^2" && style.flags & Style::MATH != 0)
    );
    assert!(inline.text.contains("$5-$10"));
}

#[test]
fn lists_tasks_quotes_and_alerts_nest() {
    let doc = parse("- [x] 完成\n- 待办\n  1. 子项\n\n> [!NOTE]\n> 注意\n");
    let Block::List(None, items) = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks[0]);
    };
    assert_eq!(items[0].task, Some(true));
    assert_eq!(paragraph(&items[0].blocks[0]).text, "完成");
    assert_eq!(items[1].task, None);
    assert!(matches!(&items[1].blocks[1], Block::List(Some(1), sub) if sub.len() == 1));
    let Block::Quote(Some(Alert::Note), inner) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    assert_eq!(paragraph(&inner[0]).text, "注意");

    // 勾选框在原文中的位置相对顶层块的开头，嵌套列表中的勾选框同样如此。
    let text = "段落\n\n- [ ] 甲\n  - [x] 乙\n";
    let doc = parse(text);
    let Block::List(None, items) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    let start = doc.ranges[1].start;
    assert_eq!(&text[start + items[0].task_source..][..3], "[ ]");
    let Block::List(None, sub) = &items[0].blocks[1] else {
        panic!("{:?}", items[0].blocks);
    };
    assert_eq!(&text[start + sub[0].task_source..][..3], "[x]");
}

/// 回归：自动链接对每个候选都从头扫到这一段文字的末尾，去末尾的 `)` 时每去一个都重数括号，
/// `(www.(www.…` 和一长串 `)` 都是平方级，数十 KB 的一段文字能让预览长时间无响应。
#[test]
fn autolinking_long_runs_stays_linear() {
    let nested = format!("{}x.com\n", "(www.".repeat(20_000));
    let doc = parse(&nested);
    assert_eq!(paragraph(&doc.blocks[0]).links, ["http://www.x.com"]);
    let closes = format!("www.a.com{}\n", ")".repeat(50_000));
    let doc = parse(&closes);
    assert_eq!(paragraph(&doc.blocks[0]).links, ["http://www.a.com"]);
}

#[test]
fn html_blocks_may_start_with_chinese_text() {
    // HTML 块里 `<img>` 后面紧跟中文：按字节切会切在「简」的中间，解析线程 panic。
    let doc = parse(
        "<p align=\"center\"><img src=\"a.png\">简体中文 | <a href=\"en.md\">English</a></p>\n",
    );
    let inline = paragraph(&doc.blocks[0]);
    assert_eq!(inline.text, format!("{IMAGE_MARK}简体中文 | English"));
    assert_eq!(inline.links, ["en.md"]);
}

#[test]
fn empty_footnote_definitions_have_one_writable_position_after_the_marker() {
    for eol in ["\n", "\r\n", "\r"] {
        for (prefix, suffix) in [
            ("", ""),
            ("甲[^茶]", ""),
            ("甲[^茶]", "后文"),
            ("正文", "其他段落"),
        ] {
            let marker = "[^茶]:  ";
            let head = format!("{prefix}{eol}{eol}{marker}");
            let text = if suffix.is_empty() {
                head.clone()
            } else {
                format!("{head}{eol}{eol}{suffix}")
            };
            let doc = parse(&text);
            let at = head.len();
            let empty = doc
                .leaves
                .iter()
                .filter(|leaf| leaf.range == (at..at) && leaf.kind.is_prose())
                .count();
            assert_eq!(empty, 1, "{text:?} leaves={:?}", doc.leaves);
            let Block::Footnote(_, blocks) = doc.blocks.last().unwrap() else {
                panic!("missing footnote {text:?}");
            };
            assert_eq!(blocks.len(), 1);
            let Block::Paragraph(note) = &blocks[0] else {
                panic!("missing paragraph")
            };
            let first = doc.ranges.last().unwrap().start + note.source;
            assert_eq!(first, at);
            assert_eq!(note.map.source(0), Some(0));
            assert_eq!(note.text, if prefix.contains("[^") { "↩" } else { "" });
        }
    }
}

#[test]
fn footnotes_link_both_ways() {
    let doc = parse("正文[^a]。\n\n[^a]: 说明\n");
    let body = paragraph(&doc.blocks[0]);
    assert_eq!(body.text, "正文[1]。");
    assert_eq!(body.links, ["#fn-1"]);
    let Block::Footnote(number, blocks) = &doc.blocks[2] else {
        panic!("{:?}", doc.blocks);
    };
    assert_eq!(number, "1");
    let note = paragraph(&blocks[0]);
    assert_eq!(note.text, "说明 ↩");
    assert_eq!(note.links, ["#fnref-1"]);
    // 悬停在编号上时提示的文字：不带跳回正文的 ↩。
    assert_eq!(doc.footnote_text("1").as_deref(), Some("说明"));
    assert_eq!(doc.footnote_text("2"), None);
}

#[test]
fn raw_html_cannot_pop_or_escape_its_markdown_item() {
    for middle in [
        "<table>乙",
        "<table>乙</table>",
        "<blockquote>乙",
        "<ul><li>乙",
        "<details>乙",
        "</li>乙",
        "</ul>乙",
    ] {
        let source = format!("- 甲\n\n- {middle}\n\n- 丙\n\n# 尾");
        let doc = parse(&source);
        let [Block::List(None, items), Block::Heading(1, tail)] = doc.blocks.as_slice() else {
            panic!("{source:?} {:?}", doc.ranges);
        };
        assert_eq!(items.len(), 3, "{middle}");
        assert_eq!(paragraph(&items[0].blocks[0]).text, "甲");
        assert_eq!(paragraph(&items[2].blocks[0]).text, "丙");
        assert_eq!(tail.text, "尾");
        let mut shown = String::new();
        for block in &items[1].blocks {
            block.visit_inlines(&mut |inline| shown.push_str(&inline.text));
        }
        assert!(shown.contains('乙'), "{middle} {shown:?}");
        assert_eq!(doc.ranges[1].start, source.find('#').unwrap());
    }
}

#[test]
fn unfinished_html_cell_ends_at_its_markdown_parent() {
    let doc = parse("> <table><tr><th>甲\n\n正文\n\n# 尾");
    let [
        Block::Quote(_, quote),
        Block::Paragraph(p),
        Block::Heading(1, _),
    ] = doc.blocks.as_slice()
    else {
        panic!("{:?}", doc.ranges);
    };
    let [Block::Table(_, rows, true)] = quote.as_slice() else {
        panic!("{quote:?}")
    };
    assert_eq!(rows[0][0].text.trim(), "甲");
    assert_eq!(p.text, "正文");
    assert!(!p.runs[0].style.has(Style::STRONG));
}

#[test]
fn html_tables_lists_and_pre_become_blocks() {
    let doc = parse(
        "<table>\n<tr><th>名字</th><th align=\"right\">数量</th></tr>\n<tr><td>苹果</td><td>3</td></tr>\n<tr><td>梨\n<td><b>5</b></td>\n</table>\n\n<ul>\n<li>一</li>\n<li>二\n<ol start=\"3\"><li>三</li></ol>\n</li>\n</ul>\n\n<blockquote>引用</blockquote>\n<hr>\n<pre lang=\"x\"><code class=\"language-rust\">fn a() {\n    1 &lt; 2\n}\n</code></pre>\n\n尾\n",
    );
    let Block::Table(aligns, rows, true) = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks[0]);
    };
    assert_eq!(aligns, &[Align::None, Align::Right]);
    let texts: Vec<Vec<&str>> = rows
        .iter()
        .map(|r| r.iter().map(|c| c.text.as_str()).collect())
        .collect();
    assert_eq!(texts, [["名字", "数量"], ["苹果", "3"], ["梨", "5"]]);
    let Block::List(None, items) = &doc.blocks[1] else {
        panic!("{:?}", doc.blocks[1]);
    };
    assert_eq!(items.len(), 2);
    assert_eq!(paragraph(&items[1].blocks[0]).text, "二");
    assert!(matches!(&items[1].blocks[1], Block::List(Some(3), inner) if inner.len() == 1));
    assert!(matches!(&doc.blocks[2], Block::Quote(None, b) if paragraph(&b[0]).text == "引用"));
    assert_eq!(doc.blocks[3], Block::Rule(None));
    assert!(matches!(
        &doc.blocks[4],
        Block::Code { lang, text, .. } if lang == "rust" && text == "fn a() {\n    1 < 2\n}"
    ));
    assert_eq!(paragraph(&doc.blocks[5]).text, "尾");
    // 没有 `<th>` 的表格没有表头；单元格里空一行写的 Markdown 接在单元格里。
    let doc = parse("<table><tr><td>\n\n**粗**\n\n</td><td>b</td></tr></table>\n");
    let Block::Table(_, rows, false) = &doc.blocks[0] else {
        panic!("{:?}", doc.blocks);
    };
    assert_eq!(rows[0][0].text, "粗");
    assert_eq!(doc.blocks.len(), 1);
}

/// 第 `block` 个顶层块的行内文字 `inline` 中，`shown` 第一次出现处在原文中的字节偏移。
fn source_of(doc: &Markdown, block: usize, inline: &Inline, shown: &str) -> usize {
    let at = inline.text.find(shown).expect("文字中没有");
    doc.ranges[block].start + inline.source_of(at).expect("没有对照")
}

#[test]
fn inline_text_maps_back_to_the_source() {
    let cases = [
        // 跳过样式标记、链接地址和转义；中文之间的软换行不生成空格，其后的文字仍能对应到原文。
        ("# 标题\n\n第一段 **粗体** 文字", 1, "文字"),
        ("第一段\n第二行", 0, "第二行"),
        ("> 引用\n> 第二行", 0, "第二行"),
        ("[链接](https://example.com/a) 之后", 0, "之后"),
        ("a\\*b* 星号之后", 0, "星号之后"),
        ("前 :tada: 后", 0, "后"),
        ("`code` 与 $x^2$ 之后", 0, "之后"),
        ("前面\n\n- 一\n- 二\n  续行", 1, "续行"),
    ];
    for (text, block, shown) in cases {
        let doc = parse(text);
        let inline = match &doc.blocks[block] {
            Block::Paragraph(inline) | Block::Heading(_, inline) => inline,
            Block::Quote(_, blocks) => paragraph(&blocks[0]),
            Block::List(_, items) => paragraph(items.last().unwrap().blocks.last().unwrap()),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            source_of(&doc, block, inline, shown),
            text.find(shown).unwrap(),
            "{text}"
        );
    }
}

#[test]
fn leaves_cover_each_editable_block() {
    let text = "# 标题\n\n段落一\n续行\n\n- 一\n- 二\n  - 三\n\n```\ncode\n```\n\n| a |\n|---|\n| b |\n\n---\n\n<div>\nhtml\n</div>\n";
    let doc = parse(text);
    let shown: Vec<&str> = doc
        .leaves
        .iter()
        .map(|l| text[l.range.clone()].trim_end())
        .collect();
    assert_eq!(
        shown,
        [
            "# 标题",
            "段落一\n续行",
            "一",
            "二",
            "三",
            "```\ncode\n```",
            "| a |\n|---|\n| b |",
            "---",
            "<div>\nhtml\n</div>",
        ]
    );
    assert_eq!(doc.len, text.len());
}

#[test]
fn deep_containers_are_flattened() {
    fn depth(blocks: &[Block]) -> usize {
        let inner = |b: &Block| match b {
            Block::Quote(_, blocks)
            | Block::Footnote(_, blocks)
            | Block::Details { blocks, .. } => 1 + depth(blocks),
            Block::List(_, items) => 1 + items.iter().map(|i| depth(&i.blocks)).max().unwrap_or(0),
            _ => 0,
        };
        blocks.iter().map(inner).max().unwrap_or(0)
    }
    // 回归：两万层 `>`、数百层缩进的列表、两万层 HTML 的 `<blockquote>`，在收缩容量、
    // 调整原文位置、比较和释放时使后台线程（2 MB）栈溢出。超过上限的部分不再嵌套，文字仍然保留。
    let lists: String = (0..300)
        .map(|i| format!("{}- x{i}\n", "  ".repeat(i)))
        .collect();
    for text in [
        format!("{} deep\n", ">".repeat(20_000)),
        lists,
        format!("{}\n\ndeep\n", "<blockquote>".repeat(20_000)),
    ] {
        let (depth, same) = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || {
                let doc = parse(&text);
                (depth(&doc.blocks), doc.blocks.clone() == doc.blocks)
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(depth <= MAX_NESTING && same, "{depth}");
    }
    let doc = parse(&format!("{} deep\n", ">".repeat(200)));
    let mut blocks = &doc.blocks;
    while let [Block::Quote(_, inner)] = blocks.as_slice() {
        blocks = inner;
    }
    assert_eq!(paragraph(&blocks[0]).text, "deep");
}

#[test]
fn image_source_window_uses_real_markers_in_nested_inline_content() {
    let text = "> - 文字![一](a) 和 ![二](b)\n";
    let doc = parse(text);
    let block = &doc.blocks[0];
    for expected in ["![一](a)", "![二](b)"] {
        let at = text.find(expected).unwrap() - doc.ranges[0].start;
        let window = block
            .image_source_window(at + 1, doc.ranges[0].len())
            .unwrap();
        assert_eq!(window.start, at);
        let candidate = &text[doc.ranges[0].clone()][window];
        let image = crate::resize::image_span(candidate).unwrap();
        assert_eq!(&candidate[image], expected);
    }
    let sample = parse(r"\![转义](a) `![代码](b)`");
    assert_eq!(sample.blocks[0].image_source_window(2, sample.len), None);
}

#[test]
fn image_source_window_excludes_following_prose() {
    let image = "![图](a.png)";
    let text = format!("{image}{}", "后文".repeat(10_000));
    let parsed = parse(&text);
    let block = &parsed.blocks[0];
    assert_eq!(
        block.image_source_window(1, text.len()),
        Some(0..image.len())
    );
    assert_eq!(block.image_source_window(image.len(), text.len()), None);
}

#[test]
fn autolink_email_boundaries_are_mapped_to_the_original_bytes() {
    let raw =
        "联系甲：a.b-c_d+e@sub.example.test。例 no@x+y.test m@host m@a.b- n@a.b_ via x@y.test.";
    let doc = parse(raw);
    let expected = ["a.b-c_d+e@sub.example.test", "x@y.test"].map(|address| {
        let start = raw.find(address).unwrap();
        (
            start..start + address.len(),
            LinkTarget::External(format!("mailto:{address}")),
            address,
        )
    });
    assert_eq!(doc.links_with_text(), expected);
    let literal = parse_with_options(
        raw,
        ParseOptions {
            autolink: false,
            ..ParseOptions::default()
        },
    );
    assert!(literal.links_with_text().is_empty());
}

#[test]
fn autolink_protocols_keep_the_address_resource_and_source_span() {
    let raw = "邮件mailto:a+b@domain.test/ 或 xmpp:dev@chat.test/lab@b.test/more；(XMPP:you@chat.test) xmpp:bad@chat.test-";
    let expected = [
        "mailto:a+b@domain.test",
        "xmpp:dev@chat.test/lab@b.test",
        "XMPP:you@chat.test",
    ]
    .map(|address| {
        let start = raw.find(address).unwrap();
        (
            start..start + address.len(),
            LinkTarget::External(address.into()),
            address,
        )
    });
    assert_eq!(parse(raw).links_with_text(), expected);
    let off = ParseOptions {
        autolink: false,
        ..Default::default()
    };
    assert!(parse_with_options(raw, off).links_with_text().is_empty());
}

#[test]
fn autolink_url_suffix_is_distinct_from_a_query_parameter() {
    let raw = "见www.a.test/x?i=1&lang; 与 www.a.test/x?i=1&lang=zh 以及 www.a.test/a;b";
    let doc = parse(raw);
    assert_eq!(
        paragraph(&doc.blocks[0]).links,
        [
            "http://www.a.test/x?i=1",
            "http://www.a.test/x?i=1&lang=zh",
            "http://www.a.test/a;b"
        ]
    );
    for (r, _, s) in doc.links_with_text() {
        assert_eq!(&raw[r], s);
    }
}

#[test]
fn autolink_never_overrides_explicit_targets_code_or_math() {
    let doc = parse("`first@ex.test` [second@ex.test](/actual) <third@ex.test> $fourth@ex.test$");
    let links: Vec<_> = doc
        .links_with_text()
        .into_iter()
        .map(|(_, dest, _)| dest)
        .collect();
    assert_eq!(
        links,
        [
            LinkTarget::LocalPath("/actual".into()),
            LinkTarget::External("mailto:third@ex.test".into())
        ]
    );
}

#[test]
fn autolink_domains_keep_local_http_but_reject_invalid_public_hosts() {
    let doc = parse(
        "www.x_y.test www.local www.a..t www.a_b.x.test https://localhost:8080/a ftp://example.test",
    );
    assert_eq!(
        paragraph(&doc.blocks[0]).links,
        ["http://www.a_b.x.test", "https://localhost:8080/a"]
    );
}

#[test]
fn email_candidates_do_not_restart_a_url_or_rebind_at_the_link_limit() {
    let raw = "www.a.test?to=x@y.z https://example.com/a@b.c ";
    let doc = parse(raw);
    assert_eq!(
        paragraph(&doc.blocks[0]).links,
        ["http://www.a.test?to=x@y.z", "https://example.com/a@b.c"]
    );
    let email = "a@b.c ";
    let text = email.repeat(usize::from(u16::MAX) + 1);
    let mut inline = Inline::default();
    inline.push(&text, Style::default());
    autolink::autolink(&mut inline, &text);
    assert_eq!(inline.links.len(), usize::from(u16::MAX));
    let (range, style) = inline.runs().last().unwrap();
    assert!(inline.text[range].ends_with(email));
    assert_eq!(style.link, 0);
}

#[test]
fn autolink_a_literal_pair_of_angles_stays_literal() {
    for src in ["< https://abc.example >", r"<dev\+qa@email.test>"] {
        assert!(parse(src).links_with_text().is_empty(), "{src}");
    }
    let doc = parse("<https://abc.example> <dev+qa@email.test>");
    assert_eq!(doc.links_with_text().len(), 2);
}

// 同一串符号可以是分隔线、表格的一部分或保护区里的字面量。
// 编辑器从所属叶子读取结构，不能只看光标所在行是否像 `---`。
#[test]
fn a_rule_and_literal_dashes_keep_distinct_leaf_kinds() {
    use LeafKind::{Code, Html, Math, Prose, Rule, Table};
    for eol in ["\n", "\r\n"] {
        for (fragment, at, want) in [
            ("# 标题", "标题", Prose),
            ("- 甲", "甲", Prose),
            ("> ---", "---", Rule),
            ("- 甲\n\n  * * *", "* * *", Rule),
            ("~~~\n---\n~~~", "---", Code),
            ("- 甲\n\n      ---", "---", Code),
            ("$$\n---\n$$", "---", Math),
            ("| 甲 | 乙 |\n| --- | --- |\n| 丙 | 丁 |", "---", Table),
            ("<div>\n---\n</div>", "---", Html),
        ] {
            let body = format!("前文\n\n{fragment}\n\n后文").replace('\n', eol);
            let doc = parse(&body);
            let pos = body.find(at).unwrap();
            let leaves: Vec<_> = doc
                .leaves
                .iter()
                .filter(|leaf| leaf.range.contains(&pos))
                .map(|leaf| leaf.kind)
                .collect();
            assert_eq!(leaves, [want], "{body:?}");
        }
    }
}
