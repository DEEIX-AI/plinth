//! Markdown 解析与方言特性开关配置。

use pulldown_cmark::Options;

/// 控制单次 Markdown 文档解析与实时揭示启用哪些扩展语法。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParseOptions {
    /// 将普通单换行直接视为可见换行（否则按 `CommonMark` 规则折叠软换行）。
    pub preserve_line_breaks: bool,
    /// 严格 `CommonMark` / GFM 模式：关闭高亮、上下标、Wiki 双链、`%%` 注释与 LaTeX `\(...\)`/`\[...\]`。
    pub strict_mode: bool,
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
            | Options::ENABLE_GFM
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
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
    use crate::{Block, Style, paragraph, parse_with_options};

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

    #[test]
    fn wiki_links_footnotes_callouts_and_bullet_marker_respect_options() {
        let callout_off = parse_with_options(
            "> [!NOTE]\n> 提示内容",
            ParseOptions {
                callouts: false,
                ..ParseOptions::default()
            },
        );
        assert!(matches!(&callout_off.blocks[0], Block::Quote(None, _)));

        let wiki_off = parse_with_options(
            "见 [[页面]]",
            ParseOptions {
                wiki_links: false,
                ..ParseOptions::default()
            },
        );
        let Block::Paragraph(p) = &wiki_off.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(p.links.is_empty());

        let fn_off = parse_with_options(
            "正文[^1]\n\n[^1]: 脚注",
            ParseOptions {
                footnotes: false,
                ..ParseOptions::default()
            },
        );
        assert!(
            fn_off
                .blocks
                .iter()
                .all(|b| !matches!(b, Block::Footnote(..)))
        );

        for bullet in ['-', '*', '+'] {
            let lines = paragraph::change_with_bullet(&["条目"], paragraph::Kind::Bullet, bullet);
            assert_eq!(lines[0].text, format!("{bullet} 条目"));
        }
    }

    #[test]
    fn emoji_autolink_toc_and_fenced_math_respect_options() {
        use super::super::{Block, parse_with_options};

        let emoji_off = parse_with_options(
            ":tada:",
            ParseOptions {
                emoji: false,
                ..ParseOptions::default()
            },
        );
        let Block::Paragraph(p) = &emoji_off.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(p.text, ":tada:");

        let autolink_off = parse_with_options(
            "Visit https://example.com today",
            ParseOptions {
                autolink: false,
                ..ParseOptions::default()
            },
        );
        let Block::Paragraph(p) = &autolink_off.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(p.links.is_empty());

        let toc_off = parse_with_options(
            "[TOC]\n\n# Heading\n",
            ParseOptions {
                toc: false,
                ..ParseOptions::default()
            },
        );
        assert!(!toc_off.has_toc);
        assert!(matches!(&toc_off.blocks[0], Block::Paragraph(p) if p.text == "[TOC]"));

        let math_off = parse_with_options(
            "```math\nx^2\n```\n\n```latex\ny^2\n```",
            ParseOptions {
                math_enabled: false,
                ..ParseOptions::default()
            },
        );
        assert!(matches!(
            &math_off.blocks[0],
            Block::Code { lang, .. } if lang == "math"
        ));
        assert!(matches!(
            &math_off.blocks[1],
            Block::Code { lang, .. } if lang == "latex"
        ));
    }
}
