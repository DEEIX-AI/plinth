//! `ThemeDraft` 的 `theme.toml` 双向序列化与标准解析校验导出。

use std::fmt::Write as _;

use crate::{
    CodeStyle, Diagnostics, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, ManifestError,
    QuoteStyle, TableStyle, Theme, parse_manifest, resolve_theme, validate,
};

use super::{
    ALERT_KEYS, BlockquoteDraft, CodeBlockDraft, EmDraft, HeadingDraft, HrDraft, InlineCodeDraft,
    LinkDraft, ListDraft, MarkDraft, StrongDraft, TableDraft, ThemeDraft,
};

fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c <= '\u{001F}' || c == '\u{007F}' => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl ThemeDraft {
    /// 导出严格符合 theme-v1 规范的 `theme.toml` 文本。
    pub fn to_toml(&self) -> String {
        let scheme = if self.dark { "dark" } else { "light" };
        let mut out = String::new();
        let _ = writeln!(out, "schema_version = 1");
        let _ = writeln!(out, "id = {}", toml_string(&self.id));
        let _ = writeln!(out, "name = {}", toml_string(&self.name));
        let _ = writeln!(out, "version = {}", toml_string(&self.version));
        if let Some(author) = self.author.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = writeln!(out, "author = {}", toml_string(author));
        }
        if let Some(desc) = self.description.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = writeln!(out, "description = {}", toml_string(desc));
        }
        let _ = writeln!(out, "color_scheme = {scheme:?}");
        if let Some(ansi) = &self.ansi {
            let _ = write!(out, "ansi = [");
            for (i, v) in ansi.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&toml_string(v));
            }
            out.push_str("]\n");
        }
        out.push('\n');

        let _ = writeln!(out, "[palette]");
        let _ = writeln!(out, "frame = {}", toml_string(&self.frame));
        let _ = writeln!(out, "card = {}", toml_string(&self.card));
        if let Some(v) = &self.popup {
            let _ = writeln!(out, "popup = {}", toml_string(v));
        }
        let _ = writeln!(out, "text = {}", toml_string(&self.text));
        let _ = writeln!(out, "text_muted = {}", toml_string(&self.text_muted));
        if let Some(v) = &self.text_dim {
            let _ = writeln!(out, "text_dim = {}", toml_string(v));
        }
        let _ = writeln!(out, "accent = {}", toml_string(&self.accent));
        if let Some(v) = &self.accent_fill {
            let _ = writeln!(out, "accent_fill = {}", toml_string(v));
        }
        if let Some(v) = &self.selection {
            let _ = writeln!(out, "selection = {}", toml_string(v));
        }
        if let Some(v) = &self.error {
            let _ = writeln!(out, "error = {}", toml_string(v));
        }
        if let Some(v) = &self.warning {
            let _ = writeln!(out, "warning = {}", toml_string(v));
        }
        if let Some(v) = self.tinted_tab {
            let _ = writeln!(out, "tinted_tab = {v}");
        }
        if let Some([a, b]) = &self.gutter {
            let _ = writeln!(out, "gutter = [{}, {}]", toml_string(a), toml_string(b));
        }
        if let Some([a, b, c, d]) = &self.git {
            let _ = writeln!(
                out,
                "git = [{}, {}, {}, {}]",
                toml_string(a),
                toml_string(b),
                toml_string(c),
                toml_string(d)
            );
        }

        if !self.chrome.is_empty() {
            let _ = writeln!(out, "\n[chrome]");
            for (k, v) in &self.chrome {
                let _ = writeln!(out, "{k} = {}", toml_string(v));
            }
        }

        if !self.syntax.is_empty() {
            let _ = writeln!(out, "\n[syntax]");
            for (k, v) in &self.syntax {
                let _ = writeln!(out, "{k} = {}", toml_string(v));
            }
        }

        let has_typo = [
            &self.ui_font,
            &self.ui_cjk_font,
            &self.body_font,
            &self.body_cjk_font,
            &self.heading_font,
            &self.heading_cjk_font,
            &self.mono_font,
            &self.mono_cjk_font,
            &self.emphasis_font,
        ]
        .iter()
        .any(|l| !l.is_empty())
            || self.font_size.is_some()
            || self.line_height.is_some()
            || self.letter_spacing.is_some()
            || self.paragraph_gap.is_some()
            || self.content_width.is_some();

        if has_typo {
            let _ = writeln!(out, "\n[typography]");
            for (key, list) in [
                ("ui_font", &self.ui_font),
                ("ui_cjk_font", &self.ui_cjk_font),
                ("body_font", &self.body_font),
                ("body_cjk_font", &self.body_cjk_font),
                ("heading_font", &self.heading_font),
                ("heading_cjk_font", &self.heading_cjk_font),
                ("mono_font", &self.mono_font),
                ("mono_cjk_font", &self.mono_cjk_font),
                ("emphasis_font", &self.emphasis_font),
            ] {
                if list.len() == 1 {
                    let _ = writeln!(out, "{key} = {}", toml_string(&list[0]));
                } else if !list.is_empty() {
                    let items: Vec<String> = list.iter().map(|s| toml_string(s)).collect();
                    let _ = writeln!(out, "{key} = [{}]", items.join(", "));
                }
            }
            if let Some(v) = self.font_size {
                let _ = writeln!(out, "font_size = {v:.1}");
            }
            if let Some(v) = self.line_height {
                let _ = writeln!(out, "line_height = {v:.3}");
            }
            if let Some(v) = self.letter_spacing {
                let _ = writeln!(out, "letter_spacing = {v:.3}");
            }
            if let Some(v) = self.paragraph_gap {
                let _ = writeln!(out, "paragraph_gap = {v:.2}");
            }
            if let Some(v) = self.content_width {
                let _ = writeln!(out, "content_width = {v}");
            }
        }

        self.write_elements(&mut out);

        for font in &self.bundled_fonts {
            let _ = writeln!(out, "\n[[fonts]]");
            let _ = writeln!(out, "family = {}", toml_string(&font.family));
            let _ = writeln!(out, "src = {}", toml_string(&font.src));
            if let Some(w) = font.weight {
                let _ = writeln!(out, "weight = {w}");
            }
            if let Some(italic) = font.italic {
                let _ = writeln!(
                    out,
                    "style = {:?}",
                    if italic { "italic" } else { "normal" }
                );
            }
            if let Some(license) = &font.license {
                let _ = writeln!(out, "license = {}", toml_string(license));
            }
        }

        out
    }

    fn write_elements(&self, out: &mut String) {
        if self.headings_weight.is_some()
            || self.headings_line_height.is_some()
            || self.headings_align.is_some()
            || self.headings_margin_top.is_some()
            || self.headings_margin_bottom.is_some()
            || self.headings_color.is_some()
        {
            let _ = writeln!(out, "\n[elements.headings]");
            if let Some(v) = self.headings_weight {
                let _ = writeln!(out, "weight = {v}");
            }
            if let Some(v) = self.headings_line_height {
                let _ = writeln!(out, "line_height = {v:.2}");
            }
            if let Some(a) = self.headings_align {
                let _ = writeln!(out, "align = {:?}", align_str(a));
            }
            if let Some(v) = self.headings_margin_top {
                let _ = writeln!(out, "margin_top = {v:.2}");
            }
            if let Some(v) = self.headings_margin_bottom {
                let _ = writeln!(out, "margin_bottom = {v:.2}");
            }
            if let Some(v) = &self.headings_color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        for (i, h) in self.headings.iter().enumerate() {
            if h == &HeadingDraft::default() {
                continue;
            }
            let _ = writeln!(out, "\n[elements.h{}]", i + 1);
            if let Some(v) = h.scale {
                let _ = writeln!(out, "scale = {v:.3}");
            }
            if let Some(v) = h.weight {
                let _ = writeln!(out, "weight = {v}");
            }
            if let Some(v) = h.line_height {
                let _ = writeln!(out, "line_height = {v:.2}");
            }
            if let Some(v) = h.margin_top {
                let _ = writeln!(out, "margin_top = {v:.2}");
            }
            if let Some(v) = h.margin_bottom {
                let _ = writeln!(out, "margin_bottom = {v:.2}");
            }
            if h.uppercase {
                let _ = writeln!(out, "uppercase = true");
            }
            if let Some(a) = h.align {
                let _ = writeln!(out, "align = {:?}", align_str(a));
            }
            if let Some(r) = h.rule {
                let _ = writeln!(out, "rule = {:?}", rule_str(r));
            }
            if let Some(v) = &h.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
            if let Some(v) = &h.rule_color {
                let _ = writeln!(out, "rule_color = {}", toml_string(v));
            }
        }

        if self.blockquote != BlockquoteDraft::default() {
            let _ = writeln!(out, "\n[elements.blockquote]");
            if let Some(v) = self.blockquote.style {
                let _ = writeln!(out, "style = {:?}", quote_str(v));
            }
            if let Some(v) = self.blockquote.bar_width {
                let _ = writeln!(out, "bar_width = {v:.1}");
            }
            if let Some(v) = self.blockquote.indent {
                let _ = writeln!(out, "indent = {v:.1}");
            }
            if let Some(v) = self.blockquote.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.blockquote.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
            if let Some(v) = &self.blockquote.bar_color {
                let _ = writeln!(out, "bar_color = {}", toml_string(v));
            }
            if let Some(v) = &self.blockquote.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
        }

        if self.inline_code != InlineCodeDraft::default() {
            let _ = writeln!(out, "\n[elements.inline_code]");
            if let Some(v) = self.inline_code.scale {
                let _ = writeln!(out, "scale = {v:.2}");
            }
            if let Some(v) = self.inline_code.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.inline_code.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
            if let Some(v) = &self.inline_code.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
            if let Some(v) = &self.inline_code.border {
                let _ = writeln!(out, "border = {}", toml_string(v));
            }
        }

        if self.code_block != CodeBlockDraft::default() {
            let _ = writeln!(out, "\n[elements.code_block]");
            if let Some(v) = self.code_block.style {
                let _ = writeln!(out, "style = {:?}", code_str(v));
            }
            if let Some(v) = self.code_block.scale {
                let _ = writeln!(out, "scale = {v:.2}");
            }
            if let Some(v) = self.code_block.line_height {
                let _ = writeln!(out, "line_height = {v:.2}");
            }
            if let Some(v) = self.code_block.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.code_block.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
            if let Some(v) = &self.code_block.border {
                let _ = writeln!(out, "border = {}", toml_string(v));
            }
        }

        if self.table != TableDraft::default() {
            let _ = writeln!(out, "\n[elements.table]");
            if let Some(v) = self.table.style {
                let _ = writeln!(out, "style = {:?}", table_str(v));
            }
            if let Some(v) = self.table.scale {
                let _ = writeln!(out, "scale = {v:.2}");
            }
            if let Some(v) = self.table.frame {
                let _ = writeln!(out, "frame = {v}");
            }
            if let Some(v) = self.table.padding_y {
                let _ = writeln!(out, "padding_y = {v:.2}");
            }
            if let Some(v) = self.table.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.table.header_bg {
                let _ = writeln!(out, "header_bg = {}", toml_string(v));
            }
            if let Some(v) = &self.table.header_color {
                let _ = writeln!(out, "header_color = {}", toml_string(v));
            }
            if let Some(v) = &self.table.stripe_bg {
                let _ = writeln!(out, "stripe_bg = {}", toml_string(v));
            }
            if let Some(v) = &self.table.border {
                let _ = writeln!(out, "border = {}", toml_string(v));
            }
            if let Some(v) = &self.table.line {
                let _ = writeln!(out, "line = {}", toml_string(v));
            }
        }

        if self.list != ListDraft::default() {
            let _ = writeln!(out, "\n[elements.list]");
            if let Some(v) = self.list.bullet {
                let _ = writeln!(out, "bullet = {:?}", bullet_str(v));
            }
            if let Some(v) = self.list.indent {
                let _ = writeln!(out, "indent = {v:.2}");
            }
            if let Some(v) = self.list.gap {
                let _ = writeln!(out, "gap = {v:.2}");
            }
            if let Some(v) = &self.list.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.hr != HrDraft::default() {
            let _ = writeln!(out, "\n[elements.hr]");
            if let Some(v) = self.hr.height {
                let _ = writeln!(out, "height = {v:.1}");
            }
            if let Some(v) = self.hr.margin {
                let _ = writeln!(out, "margin = {v:.2}");
            }
            if let Some(v) = &self.hr.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.link != LinkDraft::default() {
            let _ = writeln!(out, "\n[elements.link]");
            if let Some(v) = self.link.external_icon {
                let _ = writeln!(out, "external_icon = {v}");
            }
            if let Some(v) = self.link.underline {
                let label = match v {
                    LinkUnderline::Always => "always",
                    LinkUnderline::Hover => "hover",
                    LinkUnderline::None => "none",
                    LinkUnderline::Default => "hover",
                };
                let _ = writeln!(out, "underline = {label:?}");
            }
            if let Some(v) = &self.link.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.strong != StrongDraft::default() {
            let _ = writeln!(out, "\n[elements.strong]");
            if let Some(v) = self.strong.weight {
                let _ = writeln!(out, "weight = {v}");
            }
            if let Some(v) = &self.strong.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.em != EmDraft::default() {
            let _ = writeln!(out, "\n[elements.em]");
            if let Some(em_font) = self.em.em_font {
                let _ = writeln!(out, "style = {:?}", if em_font { "font" } else { "italic" });
            }
            if let Some(v) = &self.em.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.mark != MarkDraft::default() {
            let _ = writeln!(out, "\n[elements.mark]");
            if let Some(v) = &self.mark.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
            if let Some(v) = &self.mark.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.alerts.iter().any(Option::is_some) {
            let _ = writeln!(out, "\n[elements.alerts]");
            for (key, value) in ALERT_KEYS.iter().zip(&self.alerts) {
                if let Some(v) = value {
                    let _ = writeln!(out, "{key} = {}", toml_string(v));
                }
            }
        }
    }

    /// 经由标准 `theme.toml` 解析器与对比度诊断验证器生成所见即所得的预览主题与报告。
    ///
    /// # Errors
    ///
    /// 当当前草稿生成的 `theme.toml` 未通过结构校验或主题解析时返回 [`ManifestError`]。
    pub fn resolve(&self) -> Result<(Theme, Diagnostics), ManifestError> {
        let source = self.to_toml();
        let manifest = parse_manifest(&source)?;
        let theme = resolve_theme(manifest)?;
        let diagnostics = validate(&theme);
        Ok((theme, diagnostics))
    }
}

fn align_str(a: HeadingAlign) -> &'static str {
    match a {
        HeadingAlign::Left => "left",
        HeadingAlign::Center => "center",
    }
}

fn rule_str(r: HeadingRule) -> &'static str {
    match r {
        HeadingRule::None => "none",
        HeadingRule::Below => "below",
        HeadingRule::Double => "double",
        HeadingRule::LeftBar => "left_bar",
    }
}

fn quote_str(q: QuoteStyle) -> &'static str {
    match q {
        QuoteStyle::Bar => "bar",
        QuoteStyle::Plain => "plain",
        QuoteStyle::Tinted => "tinted",
    }
}

fn code_str(c: CodeStyle) -> &'static str {
    match c {
        CodeStyle::Flat => "flat",
        CodeStyle::Outline => "outline",
    }
}

fn table_str(t: TableStyle) -> &'static str {
    match t {
        TableStyle::Grid => "grid",
        TableStyle::Horizontal => "horizontal",
        TableStyle::Striped => "striped",
        TableStyle::GridStriped => "grid_striped",
    }
}

fn bullet_str(b: ListBullet) -> &'static str {
    match b {
        ListBullet::Disc => "disc",
        ListBullet::Dash => "dash",
        ListBullet::Square => "square",
        ListBullet::Twin => "twin",
    }
}
