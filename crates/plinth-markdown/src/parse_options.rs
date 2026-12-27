//! Markdown 解析与方言特性开关配置。

use pulldown_cmark::Options;

/// 控制单次 Markdown 文档解析与实时揭示启用哪些扩展语法。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseOptions {
    /// 将普通单换行直接视为可见换行（否则按 `CommonMark` 规则折叠软换行）。
    pub preserve_line_breaks: bool,
    /// 严格 `CommonMark` / GFM 模式：关闭高亮、上下标、Wiki 双链、`%%` 注释与 LaTeX `\(...\)`/`\[...\]`。
    pub strict_mode: bool,
    /// 编辑器预览将列表首行及标题分隔符后的额外空白显示为正文。导出和严格模式遵循原语法。
    pub show_marker_spaces: bool,
    /// 是否启用 `==高亮==` 扩展语法。
    pub highlight: bool,
    /// 是否启用 `^上标^` 与 `~下标~` 扩展语法。
    pub super_sub: bool,
    /// 是否启用 `[[Wiki 链接]]` 扩展语法。
    pub wiki_links: bool,
    /// 是否启用 Markdown 脚注（`[^id]`）。
    pub footnotes: bool,
    /// 是否启用 `> [!NOTE]` Callout 提示块。
    pub callouts: bool,
    /// 是否隐藏 `%%行内注释%%`。
    pub comments: bool,
    /// 是否启用数学公式（块级/行内）。
    pub math_enabled: bool,
    /// 是否允许单美元符 `$...$` 作为行内数学公式定界符。
    pub math_single_dollar: bool,
    /// 是否支持 `\(...\)` 与 `\[...\]` LaTeX 公式定界符。
    pub math_latex_delimiters: bool,
    /// 是否将 `:tada:` 等短码替换为 Unicode Emoji。
    pub emoji: bool,
    /// 是否自动识别正文中的裸网址与邮箱为可点击链接。
    pub autolink: bool,
    /// 是否将独占一行的 `[TOC]` 展开为文档目录树。
    pub toc: bool,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            preserve_line_breaks: false,
            strict_mode: false,
            show_marker_spaces: false,
            highlight: true,
            super_sub: true,
            wiki_links: true,
            footnotes: true,
            callouts: true,
            comments: true,
            math_enabled: true,
            math_single_dollar: true,
            math_latex_delimiters: true,
            emoji: true,
            autolink: true,
            toc: true,
        }
    }
}

impl ParseOptions {
    /// 构造仅覆盖软换行行为的默认解析选项。
    pub const fn with_line_breaks(preserve_line_breaks: bool) -> Self {
        Self {
            preserve_line_breaks,
            strict_mode: false,
            show_marker_spaces: false,
            highlight: true,
            super_sub: true,
            wiki_links: true,
            footnotes: true,
            callouts: true,
            comments: true,
            math_enabled: true,
            math_single_dollar: true,
            math_latex_delimiters: true,
            emoji: true,
            autolink: true,
            toc: true,
        }
    }

    /// 应用 `strict_mode` 约束后实际生效的解析开关。
    pub const fn effective(self) -> Self {
        if self.strict_mode {
            Self {
                preserve_line_breaks: self.preserve_line_breaks,
                strict_mode: true,
                show_marker_spaces: false,
                highlight: false,
                super_sub: false,
                wiki_links: false,
                footnotes: self.footnotes,
                callouts: false,
                comments: false,
                math_enabled: self.math_enabled,
                math_single_dollar: self.math_single_dollar,
                math_latex_delimiters: false,
                emoji: false,
                autolink: self.autolink,
                toc: false,
            }
        } else {
            self
        }
    }

    /// 转换为底层 `pulldown_cmark::Options`。
    pub fn cmark_options(self) -> Options {
        let eff = self.effective();
        let mut opts = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
        // GFM 此开关会在块解析阶段消耗 [!NOTE] 等标记，关闭后原文应完整保留。
        if eff.callouts {
            opts |= Options::ENABLE_GFM;
        }
        if eff.footnotes {
            opts |= Options::ENABLE_FOOTNOTES;
        }
        if eff.wiki_links {
            opts |= Options::ENABLE_WIKILINKS;
        }
        if eff.math_enabled {
            opts |= Options::ENABLE_MATH;
        }
        if eff.super_sub {
            opts |= Options::ENABLE_SUPERSCRIPT | Options::ENABLE_SUBSCRIPT;
        }
        opts
    }
}

#[cfg(test)]
mod tests {
    use super::ParseOptions;
    use crate::{Block, Style, parse_with_options};

    #[test]
    fn heading_spaces_use_the_original_offsets_in_preview_only() {
        let preview = ParseOptions {
            show_marker_spaces: true,
            ..Default::default()
        };
        for gap in ["   ", "\t\t", " \t "] {
            let source = format!("## {gap}**标题** ##");
            for (options, extra) in [
                (preview, gap),
                (
                    ParseOptions {
                        strict_mode: true,
                        ..preview
                    },
                    "",
                ),
                (ParseOptions::default(), ""),
            ] {
                let doc = parse_with_options(&source, options);
                let Block::Heading(2, inline) = &doc.blocks[0] else {
                    panic!("{source:?}")
                };
                assert_eq!(inline.text, format!("{extra}标题"));
                for at in 0..extra.len() {
                    assert_eq!(inline.char_source_of(at), Some(3 + at));
                }
                assert_eq!(inline.char_source_of(extra.len()), source.find("标题"));
                assert!(
                    inline
                        .runs()
                        .any(|(r, style)| r.contains(&extra.len()) && style.has(Style::STRONG))
                );
            }
        }
    }

    #[test]
    fn list_spaces_keep_inline_styles_and_source_positions() {
        let options = ParseOptions {
            show_marker_spaces: true,
            ..Default::default()
        };
        for (source, expected) in [
            ("-    **正文**", "   正文"),
            ("-         正文", "        正文"),
            ("- [ ]    正文", "   正文"),
            ("-    ", "   "),
        ] {
            let doc = parse_with_options(source, options);
            let Block::List(_, items) = &doc.blocks[0] else {
                panic!("{source:?}")
            };
            let Block::Paragraph(line) = &items[0].blocks[0] else {
                panic!("{source:?}")
            };
            assert_eq!(line.text, expected, "{source:?}");
            let first = if source.contains("[ ]") { 6 } else { 2 };
            for i in 0..expected.bytes().take_while(|&b| b == b' ').count() {
                assert_eq!(line.char_source_of(i), Some(first + i));
            }
            if let Some(at) = expected.find("正文") {
                assert_eq!(line.char_source_of(at), source.find("正文"));
                assert_eq!(
                    line.runs()
                        .any(|(r, style)| r.contains(&at) && style.has(Style::STRONG)),
                    source.contains("**")
                );
            }
        }
    }

    #[test]
    fn list_spaces_leave_code_and_strict_parsing_intact() {
        let preview = ParseOptions {
            show_marker_spaces: true,
            ..Default::default()
        };
        for (source, options) in [
            ("- 正文\n\n      代码", preview),
            ("-     第一行\n      下一行", preview),
            ("-   ```rust\n    let n = 1;\n    ```", preview),
            (
                "-     代码",
                ParseOptions {
                    strict_mode: true,
                    ..preview
                },
            ),
            ("-     代码", ParseOptions::default()),
        ] {
            let doc = parse_with_options(source, options);
            let Block::List(_, items) = &doc.blocks[0] else {
                panic!("{source:?}")
            };
            assert!(
                matches!(items[0].blocks.last(), Some(Block::Code { .. })),
                "{source:?}"
            );
        }
    }

    #[test]
    fn compact_scripts_keep_literal_code_and_respect_settings() {
        let text = r"x^2^ + 2^10^，H~2~O，`x^2^`，x\^2\^，~~删除~~";
        let doc = parse_with_options(text, ParseOptions::default());
        let Block::Paragraph(line) = &doc.blocks[0] else {
            panic!()
        };
        assert_eq!(line.text, "x2 + 210，H2O，x^2^，x^2^，删除");
        for (value, flag) in [
            ("2", Style::SUP),
            ("10", Style::SUP),
            ("2", Style::SUB),
            ("删除", Style::STRIKE),
        ] {
            assert!(
                line.runs()
                    .any(|(s, style)| &line.text[s] == value && style.has(flag))
            );
        }
        let Block::Paragraph(active) = crate::reveal::reveal("H~2~O x^2^", Some(2), None, false)
        else {
            panic!()
        };
        assert_eq!(active.text, "H~2~O x2");
        assert_eq!(active.map.source(7), Some(8));
        let off = parse_with_options(
            "H~2~O x^2^",
            ParseOptions {
                super_sub: false,
                ..ParseOptions::default()
            },
        );
        let Block::Paragraph(line) = &off.blocks[0] else {
            panic!()
        };
        assert_eq!(line.text, "H~2~O x^2^");
    }

    #[test]
    fn compact_scripts_never_cross_literal_or_link_boundaries() {
        let source = "x^`abc`^ x^[a](url)^ x^$abc$^ https://a.test/x^2^ <https://b.test/H~2~O>";
        let doc = parse_with_options(source, ParseOptions::default());
        let Block::Paragraph(line) = &doc.blocks[0] else {
            panic!()
        };
        assert!(line.text.starts_with("x^abc^ x^a^ x^"), "{}", line.text);
        assert!(
            line.text
                .ends_with("https://a.test/x^2^ https://b.test/H~2~O")
        );
        assert!(
            !line
                .runs()
                .any(|(_, style)| style.has(Style::SUP) || style.has(Style::SUB))
        );
        let Block::Paragraph(active) = crate::reveal::reveal("x^`abc`^", Some(4), None, false)
        else {
            panic!()
        };
        assert_eq!(active.text, "x^`abc`^");
    }

    #[test]
    fn highlight_and_super_sub_and_strict_mode_toggle_cleanly() {
        let doc = parse_with_options("==高亮== ~2~ ^2^", ParseOptions::default());
        let Block::Paragraph(inline) = &doc.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(inline.runs().any(|(_, s)| s.has(Style::MARK)));
        assert!(inline.runs().any(|(_, s)| s.has(Style::SUB)));
        assert!(inline.runs().any(|(_, s)| s.has(Style::SUP)));

        let off = parse_with_options(
            "==高亮== ~2~ ^2^",
            ParseOptions {
                highlight: false,
                super_sub: false,
                ..ParseOptions::default()
            },
        );
        let Block::Paragraph(inline_off) = &off.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(inline_off.text.contains("==高亮=="));
        assert!(inline_off.text.contains("^2^"));
        assert!(
            inline_off
                .runs()
                .all(|(_, s)| !s.has(Style::MARK | Style::SUB | Style::SUP))
        );

        let strict_src = "==高亮== ^2^ ~2~ [[note]] %%note%% \\(a\\)";
        let strict = parse_with_options(
            strict_src,
            ParseOptions {
                strict_mode: true,
                ..ParseOptions::default()
            },
        );
        let Block::Paragraph(strict_inline) = &strict.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(strict_inline.links.is_empty());
        assert!(strict_inline.text.contains("==高亮=="));
        assert!(strict_inline.text.contains("%%note%%"));
        assert!(
            strict_inline
                .runs()
                .all(|(_, s)| !s.has(Style::MATH | Style::SUP | Style::SUB))
        );
    }

    #[test]
    fn math_switches_control_single_dollar_and_latex_delimiters() {
        let single_off = parse_with_options(
            "价格 $x$ 与 \\(y\\)\n\n$$\nz^2\n$$\n",
            ParseOptions {
                math_single_dollar: false,
                ..ParseOptions::default()
            },
        );
        let Block::Paragraph(p) = &single_off.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(p.text.contains("$x$"));
        assert!(
            p.runs()
                .any(|(r, s)| &p.text[r] == "y" && s.has(Style::MATH))
        );
        assert!(matches!(&single_off.blocks[1], Block::Math(t, _) if t == "z^2"));

        let latex_off = parse_with_options(
            "\\(x\\)\n\n\\[y\\]",
            ParseOptions {
                math_latex_delimiters: false,
                ..ParseOptions::default()
            },
        );
        assert!(
            latex_off
                .blocks
                .iter()
                .all(|b| !matches!(b, Block::Math(..)))
        );

        let all_off = parse_with_options(
            "$x$ \\(y\\)\n\n$$\nz^2\n$$",
            ParseOptions {
                math_enabled: false,
                ..ParseOptions::default()
            },
        );
        assert!(all_off.blocks.iter().all(|b| !matches!(b, Block::Math(..))));
    }
}
