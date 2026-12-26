//! A local edit may change the enclosing block. Compare the fast path with
//! reopening the exact same bytes, including offsets, separators and metadata.

use plinth_markdown::{parse_with_line_breaks, reparse_local};

#[test]
fn local_edits_match_reopening_across_block_and_whitespace_boundaries() {
    let examples = [
        "前Z后",
        "前  Z   后",
        "前\tZ\t后",
        "前　Z　后",
        "前\u{a0}Z\u{202f}后",
        "e\u{301}Z👨‍👩‍👧‍👧",
        "שָׁלוֹם Z السلام",
        "（Z），。！？：；",
        "abc123Z「中文」",
        "  Z  ",
        "# Z",
        "## Z ##",
        "### Z",
        "#### Z",
        "##### Z",
        "###### Z",
        "Z\n===",
        "Z\n---",
        "Z  \n硬换行",
        "Z\\\n硬换行",
        "前文\nZ\n软换行",
        "**Z**",
        "*Z*",
        "***Z***",
        "__Z__",
        "~~Z~~",
        "`Z`",
        "``a ` Z``",
        "\\*Z\\*",
        "**粗**  Z  *斜*",
        "==Z==",
        "#Z",
        "[[Z]]",
        "<kbd>Z</kbd>",
        "<br>Z",
        "&nbsp;Z&amp;",
        "$x+Z$",
        "$10 Z $30",
        "$$\nZ\n$$",
        "[Z](https://example.org/a_(b))",
        "<https://example.org/Z>",
        "![Z](a.png)",
        "[Z][id]\n\n[id]: a.md",
        "Z[^1]\n\n[^1]: 脚注",
        "- Z",
        "* Z",
        "+ Z",
        "1. Z",
        "9) Z",
        "- [ ] Z",
        "- [x] Z",
        "- 父\n  - Z\n    - 孙",
        "- 计划\n\n  Z\n\n  - 子",
        "> Z",
        "> > Z",
        "> [!NOTE]\n> Z",
        "~~~js\n  Z\n~~~",
        "```text\nZ\n```",
        "    Z",
        "<pre>Z</pre>",
        "<details>\n<summary>Z</summary>\n\n说明\n\n</details>",
        "| Z | 列 |\n|---|---|\n| 值 | 二 |",
        "a | b\n--- | ---\nZ | 行",
        "|a|b|c|\n|:-|:-:|-:|\n|Z|",
        "|a|b|\n|---|---|\n| \\|Z | `x\\|y` |",
        "|a|b|\n|---|---|\n| Z<br>换行 |  |",
        "|a|b|\n|---|---|\n| $10 | Z |",
        "<table><tr><td>Z</td></tr></table>",
    ];
    let containers = [
        ("", ""),
        ("", "> "),
        ("", "> > "),
        ("- 父\n\n", "  "),
        ("10. 父\n\n", "    "),
        ("> 1. 父\n>\n", ">    "),
        ("- 父\n\n", "  > "),
    ];
    let mut local = 0;
    let mut fallback = 0;
    for (lead, prefix) in containers {
        for sample in examples {
            let body = sample
                .lines()
                .map(|s| format!("{prefix}{s}"))
                .collect::<Vec<_>>()
                .join("\n");
            let document = format!("# 开始\n\n前文\n\n{lead}{body}\n\n后文\n\n## 结尾\n");
            for breaks in [false, true] {
                for eol in ["\n", "\r\n"] {
                    let source = document.replace('\n', eol);
                    let start = source.find('Z').unwrap();
                    let parsed = parse_with_line_breaks(&source, breaks);
                    for edit in [
                        "",
                        " ",
                        "   ",
                        "\t",
                        "　",
                        "\u{a0}",
                        "🦀",
                        "e\u{301}",
                        "中英文",
                        "|",
                        "\\|",
                        "**字**",
                        "\n",
                        "\n\n",
                        "  \n",
                        "<br>",
                    ] {
                        let token = edit.replace('\n', eol);
                        let updated = source.replace('Z', &token);
                        let reopened = parse_with_line_breaks(&updated, breaks);
                        for range in reopened
                            .ranges
                            .iter()
                            .chain(reopened.leaves.iter().map(|leaf| &leaf.range))
                        {
                            assert!(
                                updated.get(range.clone()).is_some(),
                                "{range:?} {updated:?}"
                            );
                        }
                        let Some(next) = reparse_local(
                            &parsed,
                            start..start + 1,
                            start..start + token.len(),
                            updated.len(),
                            |byte| {
                                updated.as_bytes()[..byte]
                                    .iter()
                                    .filter(|&&c| c == b'\n')
                                    .count()
                            },
                            |range| updated[range].to_owned(),
                        ) else {
                            fallback += 1;
                            continue;
                        };
                        local += 1;
                        assert_eq!(next, reopened, "{source:?} -> {updated:?} breaks={breaks}");
                    }
                }
            }
        }
    }
    assert!(local > 0, "all edits fell back to a full parse");
    eprintln!("{local} incremental edits and {fallback} full reparses");
}
