//! `ThemeDraft` 的 `theme.toml` 双向序列化与标准解析校验导出。

use std::fmt::Write as _;

use crate::{
    CodeStyle, Diagnostics, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, ManifestError,
    QuoteStyle, TableStyle, Theme, parse_manifest, resolve_theme, validate,
};

use super::{ALERT_KEYS, ThemeDraft};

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
    /// 工作室源码视图。无法编码时只显示注释，保存、导出和预览使用 `try_to_toml`。
    pub fn to_toml(&self) -> String {
        self.try_to_toml()
            .unwrap_or_else(|err| format!("# {}", err.to_string().replace('\n', "\n# ")))
    }

    /// 新建主题直接导出组件声明，导入主题仅写回用户改过的字段。
    ///
    /// # Errors
    ///
    /// 表单无法转换为原格式时返回错误，禁止退回扁平布局覆盖源文件。
    pub fn try_to_toml(&self) -> Result<String, ManifestError> {
        match &self.components {
            None => Ok(self.write_fields(false)),
            Some(source) => source.export(self),
        }
    }

    fn write_components(&self, out: &mut String, include_defaults: bool) {
        if let Some(style) = self.layout.surface_border_style {
            let name = match style {
                crate::BorderStyle::Solid => "solid",
                crate::BorderStyle::Double => "double",
                crate::BorderStyle::Dashed => "dashed",
                crate::BorderStyle::BevelRaised => "bevel_raised",
                crate::BorderStyle::BevelSunken => "bevel_sunken",
            };
            let _ = writeln!(out, "[border]\nstyle = \"{name}\"");
        }
        let mut fields = String::new();
        macro_rules! field {
            ($path:literal, $value:expr) => {
                if let Some(value) = $value {
                    let _ = writeln!(fields, "{} = {value}", $path);
                }
            };
        }
        field!("editor.border_width", self.layout.card_border_width);
        field!("sidebar.border_width", self.layout.sidebar_border_width);
        field!("editor.radius", self.layout.surface_radius);
        field!("sidebar.radius", self.layout.sidebar_radius);
        field!("control.radius", self.layout.control_radius);
        field!("popup.radius", self.layout.popup_radius);
        field!("tab.radius", self.layout.tab_radius);
        field!("selection.radius", self.layout.selection_radius);
        field!("file_tree.selected.radius", self.layout.tree_radius);
        field!("scrollbar.radius", self.layout.scrollbar_radius);
        field!("inline_code.radius", self.inline_code.radius);
        field!("code_block.radius", self.code_block.radius);
        field!("table.radius", self.table.radius);
        let style = &self.extra_style;
        let defaults = crate::TypesetStyle::BUILTIN;
        if include_defaults || style.checkbox.radius != defaults.checkbox.radius {
            let _ = writeln!(fields, "checkbox.radius = {}", style.checkbox.radius);
        }
        if include_defaults || style.mark_radius != defaults.mark_radius {
            let _ = writeln!(fields, "mark.radius = {}", style.mark_radius);
        }
        if !fields.is_empty() {
            let _ = writeln!(out, "\n[components]");
            out.push_str(&fields);
        }
    }

    pub(super) fn write_fields(&self, include_defaults: bool) -> String {
        let scheme = if self.is_adaptive() {
            "auto"
        } else if self.dark {
            "dark"
        } else {
            "light"
        };
        let mut out = String::new();
        let _ = writeln!(out, "schema_version = 2");
        let _ = writeln!(out, "id = {}", toml_string(&self.id));
        let _ = writeln!(out, "name = {}", toml_string(&self.name));
        let _ = writeln!(out, "version = {}", toml_string(&self.version));
        if let Some(key) = &self.file_icon_theme {
            let _ = writeln!(out, "file_icon_theme = {}", toml_string(key));
        }
        if let Some(author) = self.author.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = writeln!(out, "author = {}", toml_string(author));
        }
        if let Some(desc) = self.description.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = writeln!(out, "description = {}", toml_string(desc));
        }
        let _ = writeln!(out, "color_scheme = {scheme:?}");
        if let Some(other) = self.alternate.as_deref() {
            let (light, dark) = if self.dark {
                (other, self)
            } else {
                (self, other)
            };
            light.write_variant(&mut out, "light.");
            dark.write_variant(&mut out, "dark.");
        } else {
            self.write_variant(&mut out, "");
        }
        self.write_components(&mut out, include_defaults);
        if self.layout != crate::ThemeLayout::default() {
            let _ = writeln!(out, "\n[layout]");
            macro_rules! fields {
                ($($name:ident),+ $(,)?) => {
                    $(if let Some(v) = self.layout.$name {
                        let _ = writeln!(out, "{} = {v}", stringify!($name));
                    })+
                };
            }
            fields!(
                surface_inset,
                surface_gap,
                sidebar_inset,
                tree_selection_inset,
                tree_selection_shadow,
                tree_icons,
                tree_row_height,
                tabs_inside,
                page_padding,
                selection_toolbar_radius,
                selection_toolbar_padding,
                selection_toolbar_gap,
                selection_toolbar_button_size,
                selection_toolbar_icon_size,
                selection_toolbar_shadow,
                status_height,
                pane_divider_width,
                scrollbar_width,
                surface_pattern_opacity,
                surface_pattern_scale
            );
            if let Some([t, r, b, l]) = self.layout.surface_insets {
                let _ = writeln!(out, "surface_insets = [{t}, {r}, {b}, {l}]");
            }
            if let Some(frame) = self.layout.window_frame {
                let name = match frame {
                    crate::WindowFrame::Islands => "islands",
                    crate::WindowFrame::Docked => "docked",
                    crate::WindowFrame::Classic => "classic",
                };
                let _ = writeln!(out, "window_frame = \"{name}\"");
            }
            if let Some(density) = self.layout.density {
                let name = match density {
                    crate::ChromeDensity::Compact => "compact",
                    crate::ChromeDensity::Comfortable => "comfortable",
                    crate::ChromeDensity::Spacious => "spacious",
                };
                let _ = writeln!(out, "density = \"{name}\"");
            }
            let write_shadow = |out: &mut String, key: &str, shadow: crate::CardShadow| match shadow
            {
                crate::CardShadow::None => {
                    let _ = writeln!(out, "{key} = \"none\"");
                }
                crate::CardShadow::Subtle => {
                    let _ = writeln!(out, "{key} = \"subtle\"");
                }
                crate::CardShadow::Elevated => {
                    let _ = writeln!(out, "{key} = \"elevated\"");
                }
                crate::CardShadow::Custom(s) => {
                    let mut parts = vec![format!("x = {}", s.x), format!("y = {}", s.y)];
                    if s.blur != 0.0 {
                        parts.push(format!("blur = {}", s.blur));
                    }
                    if let Some(c) = s.color {
                        parts.push(format!("color = {}", toml_string(&crate::format_color(c))));
                    }
                    let _ = writeln!(out, "{key} = {{ {} }}", parts.join(", "));
                }
            };
            if let Some(shadow) = self.layout.card_shadow {
                write_shadow(&mut out, "card_shadow", shadow);
            }
            if let Some(shadow) = self.layout.sidebar_shadow {
                write_shadow(&mut out, "sidebar_shadow", shadow);
            }
            if let Some(tab_style) = self.layout.tab_style {
                let name = match tab_style {
                    crate::ThemeTabStyle::Joined => "joined",
                    crate::ThemeTabStyle::Pill => "pill",
                };
                let _ = writeln!(out, "tab_style = \"{name}\"");
            }
            if let Some(minimap) = self.layout.outline_minimap {
                let name = match minimap {
                    crate::OutlineMinimap::Auto => "auto",
                    crate::OutlineMinimap::Hidden => "hidden",
                };
                let _ = writeln!(out, "outline_minimap = \"{name}\"");
            }
            if let Some(pattern) = self.layout.surface_pattern {
                let name = match pattern {
                    crate::SurfacePattern::None => "none",
                    crate::SurfacePattern::Dots => "dots",
                    crate::SurfacePattern::Grid => "grid",
                    crate::SurfacePattern::Ruled => "ruled",
                    crate::SurfacePattern::Grain => "grain",
                    crate::SurfacePattern::Scanlines => "scanlines",
                };
                let _ = writeln!(out, "surface_pattern = \"{name}\"");
            }
            if let Some(controls) = self.layout.window_controls {
                let name = match controls {
                    crate::WindowControlsStyle::Macos => "macos",
                    crate::WindowControlsStyle::Monochrome => "monochrome",
                    crate::WindowControlsStyle::Classic => "classic",
                    crate::WindowControlsStyle::Hidden => "hidden",
                };
                let _ = writeln!(out, "window_controls = \"{name}\"");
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
            &self.math_font,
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
                ("math_font", &self.math_font),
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

        self.write_elements(&mut out, "", true, !self.is_adaptive());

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

    fn write_variant(&self, out: &mut String, prefix: &str) {
        if !prefix.is_empty() {
            let _ = writeln!(out, "\n[{}]", prefix.trim_end_matches('.'));
        }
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

        let _ = writeln!(out, "[{prefix}palette]");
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

        if self.backdrop.is_some() || self.backdrop_image.is_some() {
            let _ = writeln!(out, "\n[{prefix}palette.backdrop]");
            if let Some(bg) = self.backdrop {
                let [start, mid, end] = bg.stops.map(super::format_color);
                let _ = writeln!(out, "stops = [{start:?}, {mid:?}, {end:?}]");
                let _ = writeln!(
                    out,
                    "angle = {}\nmiddle = {}\nreach = {}",
                    bg.angle, bg.middle, bg.reach
                );
                if let Some(glow) = bg.glow {
                    let _ = writeln!(out, "glow = {:?}", super::format_color(glow));
                }
            }
            if let Some(img) = &self.backdrop_image {
                let fit = match img.fit {
                    crate::BackdropFit::Cover => "cover",
                    crate::BackdropFit::Tile => "tile",
                    crate::BackdropFit::Stretch => "stretch",
                };
                let _ = writeln!(out, "image = {}", toml_string(&img.src));
                let _ = writeln!(out, "image_opacity = {}", img.opacity);
                let _ = writeln!(out, "image_fit = \"{fit}\"");
            }
        }
        if !self.chrome.is_empty() {
            let _ = writeln!(out, "\n[{prefix}chrome]");
            for (k, v) in &self.chrome {
                let _ = writeln!(out, "{k} = {}", toml_string(v));
            }
        }

        if !self.syntax.is_empty() || !self.syntax_styles.is_empty() {
            let _ = writeln!(out, "\n[{prefix}syntax]");
            let mut keys: std::collections::BTreeSet<&str> =
                self.syntax.keys().map(String::as_str).collect();
            for (idx, name) in crate::SyntaxOverrides::TOKEN_NAMES.iter().enumerate() {
                let st = self.syntax_styles.style(idx);
                if st.bold || st.italic {
                    keys.insert(name);
                }
            }
            for k in keys {
                let st = crate::SyntaxOverrides::index_of(k)
                    .map(|idx| self.syntax_styles.style(idx))
                    .unwrap_or_default();
                let color_str = self.syntax.get(k);
                if st.bold || st.italic {
                    let mut parts = Vec::new();
                    if let Some(c) = color_str {
                        parts.push(format!("color = {}", toml_string(c)));
                    }
                    if st.bold {
                        parts.push("bold = true".to_owned());
                    }
                    if st.italic {
                        parts.push("italic = true".to_owned());
                    }
                    let _ = writeln!(out, "{k} = {{ {} }}", parts.join(", "));
                } else if let Some(c) = color_str {
                    let _ = writeln!(out, "{k} = {}", toml_string(c));
                }
            }
        }

        if !prefix.is_empty() {
            self.write_elements(out, prefix, false, true);
        }
    }

    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    fn write_elements(&self, out: &mut String, prefix: &str, geometry: bool, colors: bool) {
        // 单色包的几何和颜色在同一张表中。自适应包只共享几何，各自写入元素色。
        let mut section =
            |name: &str, inks: &[(&str, &Option<String>)], metrics: &dyn Fn(&mut String)| {
                let start = out.len();
                let _ = writeln!(out, "\n[{prefix}elements.{name}]");
                let header = out.len();
                if geometry {
                    metrics(out);
                }
                if colors {
                    for (key, value) in inks {
                        if let Some(v) = value {
                            let _ = writeln!(out, "{key} = {}", toml_string(v));
                        }
                    }
                }
                if out.len() == header {
                    out.truncate(start);
                }
            };
        let write_border_style = |out: &mut String, style: crate::BorderStyle| {
            if style != crate::BorderStyle::Solid {
                let name = match style {
                    crate::BorderStyle::Solid => "solid",
                    crate::BorderStyle::Double => "double",
                    crate::BorderStyle::Dashed => "dashed",
                    crate::BorderStyle::BevelRaised => "bevel_raised",
                    crate::BorderStyle::BevelSunken => "bevel_sunken",
                };
                let _ = writeln!(out, "border_style = \"{name}\"");
            }
        };
        let write_box_shadow = |out: &mut String, shadow: Option<crate::BoxShadow>| {
            if let Some(s) = shadow {
                let mut parts = vec![format!("x = {}", s.x), format!("y = {}", s.y)];
                if s.blur != 0.0 {
                    parts.push(format!("blur = {}", s.blur));
                }
                if let Some(c) = s.color {
                    parts.push(format!("color = {}", toml_string(&super::format_color(c))));
                }
                let _ = writeln!(out, "shadow = {{ {} }}", parts.join(", "));
            }
        };
        let es = &self.extra_style;
        let ec = &self.extra_colors;
        let def = crate::TypesetStyle::BUILTIN;
        section("headings", &[("color", &self.headings_color)], &|out| {
            if let Some(v) = self.headings_letter_spacing {
                let _ = writeln!(out, "letter_spacing = {v}");
            }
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
        });
        for (i, h) in self.headings.iter().enumerate() {
            let eh = &es.headings[i];
            let dh = &def.headings[i];
            let h_bg = ec.heading_bgs[i].map(super::format_color);
            let h_border = ec.heading_borders[i].map(super::format_color);
            let h_badge_c = ec.heading_badge_colors[i].map(super::format_color);
            let h_badge_bg = ec.heading_badge_bgs[i].map(super::format_color);
            section(
                &format!("h{}", i + 1),
                &[
                    ("color", &h.color),
                    ("rule_color", &h.rule_color),
                    ("bg", &h_bg),
                    ("border", &h_border),
                    ("badge_color", &h_badge_c),
                    ("badge_bg", &h_badge_bg),
                ],
                &|out| {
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
                    if eh.font != dh.font {
                        let _ = writeln!(out, "font = {:?}", heading_font_str(eh.font));
                    }
                    if let Some(v) = h.letter_spacing {
                        let _ = writeln!(out, "letter_spacing = {v}");
                    }
                    if let Some(v) = eh.rule_width {
                        let _ = writeln!(out, "rule_width = {v:.2}");
                    }
                    if eh.border_width != dh.border_width {
                        let _ = writeln!(out, "border_width = {:.2}", eh.border_width);
                    }
                    write_border_style(out, eh.border_style);
                    write_box_shadow(out, eh.shadow);
                    if eh.radius != dh.radius {
                        let _ = writeln!(out, "radius = {:.1}", eh.radius);
                    }
                    if eh.padding_x != dh.padding_x {
                        let _ = writeln!(out, "padding_x = {:.2}", eh.padding_x);
                    }
                    if eh.padding_y != dh.padding_y {
                        let _ = writeln!(out, "padding_y = {:.2}", eh.padding_y);
                    }
                    if eh.badge != dh.badge {
                        let _ = writeln!(out, "badge = {:?}", heading_badge_str(eh.badge));
                    }
                    if let Some(v) = eh.badge_height {
                        let _ = writeln!(out, "badge_height = {v:.2}");
                    }
                    if eh.badge_radius != dh.badge_radius {
                        let _ = writeln!(out, "badge_radius = {:.1}", eh.badge_radius);
                    }
                },
            );
        }
        section("paragraph", &[], &|out| {
            if let Some(v) = es.first_line_indent {
                let _ = writeln!(out, "first_line_indent = {v}");
            }
            if let Some(v) = es.focus_dim {
                let _ = writeln!(out, "focus_dim = {v:.2}");
            }
        });
        let bq_border = ec.quote_border.map(super::format_color);
        section(
            "blockquote",
            &[
                ("color", &self.blockquote.color),
                ("bar_color", &self.blockquote.bar_color),
                ("bg", &self.blockquote.bg),
                ("border", &bq_border),
            ],
            &|out| {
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
                if es.quote_border_width != def.quote_border_width {
                    let _ = writeln!(out, "border_width = {:.2}", es.quote_border_width);
                }
                write_border_style(out, es.quote_border_style);
                write_box_shadow(out, es.quote_shadow);
                if let Some(v) = es.quote_padding_x {
                    let _ = writeln!(out, "padding_x = {v:.2}");
                }
                if let Some(v) = es.quote_padding_y {
                    let _ = writeln!(out, "padding_y = {v:.2}");
                }
                if let Some(v) = es.quote_margin_top {
                    let _ = writeln!(out, "margin_top = {v:.2}");
                }
                if let Some(v) = es.quote_margin_bottom {
                    let _ = writeln!(out, "margin_bottom = {v:.2}");
                }
            },
        );
        let co_bg = ec.callout_bg.map(super::format_color);
        let co_border = ec.callout_border.map(super::format_color);
        section(
            "callout",
            &[("bg", &co_bg), ("border", &co_border)],
            &|out| {
                let c = &es.callout;
                let dc = &def.callout;
                if c.style != dc.style {
                    let name = match c.style {
                        crate::CalloutStyle::Tinted => "tinted",
                        crate::CalloutStyle::Outline => "outline",
                        crate::CalloutStyle::Bar => "bar",
                        crate::CalloutStyle::Rule => "rule",
                        crate::CalloutStyle::Bevel => "bevel",
                    };
                    let _ = writeln!(out, "style = \"{name}\"");
                }
                if let Some(v) = c.radius {
                    let _ = writeln!(out, "radius = {v:.1}");
                }
                if c.border_width != dc.border_width {
                    let _ = writeln!(out, "border_width = {:.2}", c.border_width);
                }
                if let Some(v) = c.bar_width {
                    let _ = writeln!(out, "bar_width = {v:.1}");
                }
                write_border_style(out, c.border_style);
                write_box_shadow(out, c.shadow);
            },
        );
        let fm_bg = ec.frontmatter_bg.map(super::format_color);
        let fm_border = ec.frontmatter_border.map(super::format_color);
        section(
            "frontmatter",
            &[("bg", &fm_bg), ("border", &fm_border)],
            &|out| {
                let f = &es.frontmatter;
                let df = &def.frontmatter;
                if f.style != df.style {
                    let name = match f.style {
                        crate::FrontmatterStyle::Pill => "pill",
                        crate::FrontmatterStyle::Minimal => "minimal",
                        crate::FrontmatterStyle::Table => "table",
                        crate::FrontmatterStyle::Raw => "raw",
                        crate::FrontmatterStyle::Hidden => "hidden",
                    };
                    let _ = writeln!(out, "style = \"{name}\"");
                }
                if let Some(v) = f.radius {
                    let _ = writeln!(out, "radius = {v:.1}");
                }
                if f.border_width != df.border_width {
                    let _ = writeln!(out, "border_width = {:.2}", f.border_width);
                }
                if f.bool_style != df.bool_style {
                    let name = match f.bool_style {
                        crate::FrontmatterBoolStyle::Switch => "switch",
                        crate::FrontmatterBoolStyle::Checkbox => "checkbox",
                        crate::FrontmatterBoolStyle::Text => "text",
                    };
                    let _ = writeln!(out, "bool_style = \"{name}\"");
                }
                write_border_style(out, f.border_style);
            },
        );
        section(
            "inline_code",
            &[
                ("color", &self.inline_code.color),
                ("bg", &self.inline_code.bg),
                ("border", &self.inline_code.border),
            ],
            &|out| {
                if let Some(v) = self.inline_code.scale {
                    let _ = writeln!(out, "scale = {v:.2}");
                }
                if es.inline_code_border_width != def.inline_code_border_width {
                    let _ = writeln!(out, "border_width = {:.2}", es.inline_code_border_width);
                }
                if let Some(v) = es.inline_code_padding_x {
                    let _ = writeln!(out, "padding_x = {v:.2}");
                }
                if let Some(v) = es.inline_code_padding_y {
                    let _ = writeln!(out, "padding_y = {v:.2}");
                }
            },
        );
        let c_gutter = ec.code_gutter.map(super::format_color);
        let c_gutter_div = ec.code_gutter_divider.map(super::format_color);
        let c_lang = ec.code_lang.map(super::format_color);
        let c_head = ec.code_header_bg.map(super::format_color);
        section(
            "code_block",
            &[
                ("bg", &self.code_block.bg),
                ("border", &self.code_block.border),
                ("gutter_color", &c_gutter),
                ("gutter_divider", &c_gutter_div),
                ("lang_color", &c_lang),
                ("header_bg", &c_head),
            ],
            &|out| {
                if let Some(v) = self.code_block.style {
                    let _ = writeln!(out, "style = {:?}", code_str(v));
                }
                if let Some(v) = self.code_block.scale {
                    let _ = writeln!(out, "scale = {v:.2}");
                }
                if let Some(v) = self.code_block.line_height {
                    let _ = writeln!(out, "line_height = {v:.2}");
                }
                if es.code_border_width != def.code_border_width {
                    let _ = writeln!(out, "border_width = {:.2}", es.code_border_width);
                }
                write_border_style(out, es.code_border_style);
                write_box_shadow(out, es.code_shadow);
                if es.code_letter_spacing != def.code_letter_spacing {
                    let _ = writeln!(out, "letter_spacing = {:.3}", es.code_letter_spacing);
                }
                if let Some(v) = es.code_padding_x {
                    let _ = writeln!(out, "padding_x = {v:.2}");
                }
                if let Some(v) = es.code_padding_y {
                    let _ = writeln!(out, "padding_y = {v:.2}");
                }
                if let Some(v) = es.code_margin_top {
                    let _ = writeln!(out, "margin_top = {v:.2}");
                }
                if let Some(v) = es.code_margin_bottom {
                    let _ = writeln!(out, "margin_bottom = {v:.2}");
                }
                if es.code_header_style != def.code_header_style {
                    let _ = writeln!(
                        out,
                        "header_style = {:?}",
                        code_header_str(es.code_header_style)
                    );
                }
            },
        );
        section(
            "table",
            &[
                ("header_bg", &self.table.header_bg),
                ("header_color", &self.table.header_color),
                ("stripe_bg", &self.table.stripe_bg),
                ("border", &self.table.border),
                ("line", &self.table.line),
            ],
            &|out| {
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
                if es.table_font != def.table_font {
                    let _ = writeln!(out, "font = {:?}", table_font_str(es.table_font));
                }
                if es.table_line_height != def.table_line_height {
                    let _ = writeln!(out, "line_height = {:.2}", es.table_line_height);
                }
                if let Some(v) = es.table_padding_x {
                    let _ = writeln!(out, "padding_x = {v:.2}");
                }
                if let Some(v) = es.table_header_weight {
                    let _ = writeln!(out, "header_weight = {v}");
                }
                if es.table_header_uppercase {
                    let _ = writeln!(out, "header_uppercase = true");
                }
                if es.table_outer_border_width != def.table_outer_border_width {
                    let _ = writeln!(
                        out,
                        "outer_border_width = {:.2}",
                        es.table_outer_border_width
                    );
                }
                write_border_style(out, es.table_border_style);
                write_box_shadow(out, es.table_shadow);
                if es.table_header_border_width != def.table_header_border_width {
                    let _ = writeln!(
                        out,
                        "header_border_width = {:.2}",
                        es.table_header_border_width
                    );
                }
                if es.table_inner_border_width != def.table_inner_border_width {
                    let _ = writeln!(
                        out,
                        "inner_border_width = {:.2}",
                        es.table_inner_border_width
                    );
                }
                if let Some(v) = es.table_margin_top {
                    let _ = writeln!(out, "margin_top = {v:.2}");
                }
                if let Some(v) = es.table_margin_bottom {
                    let _ = writeln!(out, "margin_bottom = {v:.2}");
                }
            },
        );
        let l_ordered_c = ec.list_ordered_marker.map(super::format_color);
        section(
            "list",
            &[("color", &self.list.color), ("ordered_color", &l_ordered_c)],
            &|out| {
                if let Some(bullets) = es.list_bullets {
                    let items: Vec<_> = bullets
                        .iter()
                        .map(|b| format!("{:?}", bullet_str(*b)))
                        .collect();
                    let _ = writeln!(out, "bullets = [{}]", items.join(", "));
                } else if let Some(v) = self.list.bullet {
                    let _ = writeln!(out, "bullet = {:?}", bullet_str(v));
                }
                if let Some(v) = self.list.indent {
                    let _ = writeln!(out, "indent = {v:.2}");
                }
                if let Some(v) = self.list.gap {
                    let _ = writeln!(out, "gap = {v:.2}");
                }
                if es.list_bullet_size != def.list_bullet_size {
                    let _ = writeln!(out, "bullet_size = {:.2}", es.list_bullet_size);
                }
                if let Some(v) = es.list_line_height {
                    let _ = writeln!(out, "line_height = {v:.2}");
                }
                if let Some(v) = es.list_letter_spacing {
                    let _ = writeln!(out, "letter_spacing = {v:.3}");
                }
                if let Some(v) = es.list_margin_top {
                    let _ = writeln!(out, "margin_top = {v:.2}");
                }
                if let Some(v) = es.list_margin_bottom {
                    let _ = writeln!(out, "margin_bottom = {v:.2}");
                }
                if es.list_ordered_font != def.list_ordered_font {
                    let _ = writeln!(
                        out,
                        "ordered_font = {:?}",
                        list_num_font_str(es.list_ordered_font)
                    );
                }
                if let Some(v) = es.list_ordered_weight {
                    let _ = writeln!(out, "ordered_weight = {v}");
                }
                if es.list_ordered_scale != def.list_ordered_scale {
                    let _ = writeln!(out, "ordered_scale = {:.2}", es.list_ordered_scale);
                }
                if es.list_ordered_format != def.list_ordered_format {
                    let _ = writeln!(
                        out,
                        "ordered_format = {:?}",
                        list_num_fmt_str(es.list_ordered_format)
                    );
                }
            },
        );
        let cb_border = ec.checkbox_border.map(super::format_color);
        let cb_fill = ec.checkbox_fill.map(super::format_color);
        let cb_check = ec.checkbox_check.map(super::format_color);
        let cb_done = ec.checkbox_done_text.map(super::format_color);
        section(
            "checkbox",
            &[
                ("border", &cb_border),
                ("fill", &cb_fill),
                ("check_color", &cb_check),
                ("done_color", &cb_done),
            ],
            &|out| {
                if es.checkbox.size != def.checkbox.size {
                    let _ = writeln!(out, "size = {:.2}", es.checkbox.size);
                }
                if let Some(v) = es.checkbox.done_strike {
                    let _ = writeln!(out, "done_strike = {v}");
                }
            },
        );
        section("hr", &[("color", &self.hr.color)], &|out| {
            if let Some(v) = self.hr.height {
                let _ = writeln!(out, "height = {v:.1}");
            }
            if let Some(v) = self.hr.margin {
                let _ = writeln!(out, "margin = {v:.2}");
            }
        });
        section("link", &[("color", &self.link.color)], &|out| {
            if let Some(v) = self.link.external_icon {
                let _ = writeln!(out, "external_icon = {v}");
            }
            if let Some(v) = self.link.underline {
                let label = match v {
                    LinkUnderline::Always => "always",
                    LinkUnderline::Hover => "hover",
                    LinkUnderline::None => "none",
                    LinkUnderline::Default => "always",
                };
                let _ = writeln!(out, "underline = {label:?}");
            }
        });
        section(
            "wikilink",
            &[
                ("color", &self.wikilink.color),
                ("bg", &self.wikilink.bg),
                ("border", &self.wikilink.border),
                ("hover_bg", &self.wikilink.hover_bg),
            ],
            &|out| {
                if let Some(v) = self.wikilink.style {
                    let _ = writeln!(out, "style = {:?}", wikilink_str(v));
                }
                if let Some(v) = self.wikilink.radius {
                    let _ = writeln!(out, "radius = {v:.1}");
                }
                if let Some(v) = self.wikilink.border_width {
                    let _ = writeln!(out, "border_width = {v:.2}");
                }
                if let Some(v) = es.wikilink_padding_x {
                    let _ = writeln!(out, "padding_x = {v:.2}");
                }
                if let Some(v) = es.wikilink_padding_y {
                    let _ = writeln!(out, "padding_y = {v:.2}");
                }
            },
        );
        let sm = ec.syntax_marker.map(super::format_color);
        section("syntax_marker", &[("color", &sm)], &|_| {});
        section("strong", &[("color", &self.strong.color)], &|out| {
            if let Some(v) = self.strong.weight {
                let _ = writeln!(out, "weight = {v}");
            }
        });
        section("em", &[("color", &self.em.color)], &|out| {
            if let Some(em_font) = self.em.em_font {
                let _ = writeln!(out, "style = {:?}", if em_font { "font" } else { "italic" });
            }
        });
        section(
            "mark",
            &[("bg", &self.mark.bg), ("color", &self.mark.color)],
            &|out| {
                if let Some(v) = es.mark_padding_x {
                    let _ = writeln!(out, "padding_x = {v:.2}");
                }
                if let Some(v) = es.mark_padding_y {
                    let _ = writeln!(out, "padding_y = {v:.2}");
                }
            },
        );
        let mc = &ec.mermaid;
        let mm_colors: Vec<(&str, Option<String>)> = [
            ("node_fill", mc.node_fill.map(super::format_color)),
            ("node_border", mc.node_border.map(super::format_color)),
            ("node_text", mc.node_text.map(super::format_color)),
            ("head_fill", mc.head_fill.map(super::format_color)),
            ("edge_color", mc.edge_color.map(super::format_color)),
            (
                "edge_label_color",
                mc.edge_label_color.map(super::format_color),
            ),
            ("group_fill", mc.group_fill.map(super::format_color)),
            ("group_border", mc.group_border.map(super::format_color)),
            ("group_title", mc.group_title.map(super::format_color)),
            ("note_fill", mc.note_fill.map(super::format_color)),
            ("note_border", mc.note_border.map(super::format_color)),
        ]
        .into_iter()
        .collect();
        let mm_ink_refs: Vec<(&str, &Option<String>)> =
            mm_colors.iter().map(|(k, v)| (*k, v)).collect();
        let mt_c = ec.math.color.map(super::format_color);
        let mt_bg = ec.math.bg.map(super::format_color);
        let mt_bd = ec.math.border.map(super::format_color);
        section(
            "math",
            &[("color", &mt_c), ("bg", &mt_bg), ("border", &mt_bd)],
            &|out| {
                let m = &es.math;
                let dm = &def.math;
                if m.scale != dm.scale {
                    let _ = writeln!(out, "scale = {:.2}", m.scale);
                }
                if m.rule_thickness != dm.rule_thickness {
                    let _ = writeln!(out, "rule_thickness = {:.3}", m.rule_thickness);
                }
                if let Some(a) = m.align {
                    let _ = writeln!(
                        out,
                        "align = {:?}",
                        match a {
                            crate::MathAlign::Center => "center",
                            crate::MathAlign::Left => "left",
                        }
                    );
                }
                if m.border_width != dm.border_width {
                    let _ = writeln!(out, "border_width = {:.2}", m.border_width);
                }
                write_border_style(out, m.border_style);
                write_box_shadow(out, m.shadow);
                if m.radius != dm.radius {
                    let _ = writeln!(out, "radius = {:.1}", m.radius);
                }
                if m.padding_x != dm.padding_x {
                    let _ = writeln!(out, "padding_x = {:.2}", m.padding_x);
                }
                if m.padding_y != dm.padding_y {
                    let _ = writeln!(out, "padding_y = {:.2}", m.padding_y);
                }
                if let Some(v) = m.margin_top {
                    let _ = writeln!(out, "margin_top = {v:.2}");
                }
                if let Some(v) = m.margin_bottom {
                    let _ = writeln!(out, "margin_bottom = {v:.2}");
                }
            },
        );
        section("mermaid", &mm_ink_refs, &|out| {
            let m = &es.mermaid;
            let dm = &def.mermaid;
            if m.preset != dm.preset {
                let _ = writeln!(out, "style = {:?}", mermaid_preset_str(m.preset));
            }
            if m.font_scale != dm.font_scale {
                let _ = writeln!(out, "font_scale = {:.3}", m.font_scale);
            }
            if m.node_radius != dm.node_radius {
                let _ = writeln!(out, "node_radius = {:.1}", m.node_radius);
            }
            if m.round_radius != dm.round_radius {
                let _ = writeln!(out, "round_radius = {:.1}", m.round_radius);
            }
            if m.group_radius != dm.group_radius {
                let _ = writeln!(out, "group_radius = {:.1}", m.group_radius);
            }
            if let Some(v) = m.frame_radius {
                let _ = writeln!(out, "frame_radius = {v:.1}");
            }
            if m.frame_border_width != dm.frame_border_width {
                let _ = writeln!(out, "frame_border_width = {:.2}", m.frame_border_width);
            }
            if m.edge_width != dm.edge_width {
                let _ = writeln!(out, "edge_width = {:.2}", m.edge_width);
            }
            if m.edge_thick != dm.edge_thick {
                let _ = writeln!(out, "edge_thick = {:.2}", m.edge_thick);
            }
            if let Some(v) = m.margin_top {
                let _ = writeln!(out, "margin_top = {v:.2}");
            }
            if let Some(v) = m.margin_bottom {
                let _ = writeln!(out, "margin_bottom = {v:.2}");
            }
        });
        // `mermaid.palette` 和 `alerts` 在闭包结束后写入，避免与 `section` 争用 `out`。
        if colors {
            let pal = mc.custom_palette();
            if !pal.is_empty() {
                let items: Vec<_> = pal
                    .iter()
                    .map(|c| toml_string(&super::format_color(*c)))
                    .collect();
                let header = format!("\n[{prefix}elements.mermaid]\n");
                if let Some(pos) = out.rfind(&header) {
                    let line_end = out[pos + header.len()..]
                        .find("\n[")
                        .map_or(out.len(), |rel| pos + header.len() + rel);
                    out.insert_str(line_end, &format!("palette = [{}]\n", items.join(", ")));
                } else {
                    let _ = writeln!(out, "{header}palette = [{}]", items.join(", "));
                }
            }
        }
        if colors && self.alerts.iter().any(Option::is_some) {
            let _ = writeln!(out, "\n[{prefix}elements.alerts]");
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
        Self::resolve_source(&self.try_to_toml()?)
    }

    /// 从工作室已生成的文本构建预览，避免再次导出。
    ///
    /// # Errors
    ///
    /// 清单未通过结构校验或主题解析时返回错误。
    pub fn resolve_source(source: &str) -> Result<(Theme, Diagnostics), ManifestError> {
        let manifest = parse_manifest(source)?;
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
        ListBullet::Ring => "ring",
        ListBullet::Diamond => "diamond",
        ListBullet::None => "none",
    }
}

fn heading_font_str(f: crate::HeadingFont) -> &'static str {
    match f {
        crate::HeadingFont::Heading => "heading",
        crate::HeadingFont::Body => "body",
        crate::HeadingFont::Mono => "mono",
    }
}

fn heading_badge_str(b: crate::HeadingBadge) -> &'static str {
    match b {
        crate::HeadingBadge::None => "none",
        crate::HeadingBadge::Prefix => "prefix",
        crate::HeadingBadge::Gutter => "gutter",
    }
}

fn code_header_str(h: crate::CodeHeaderStyle) -> &'static str {
    match h {
        crate::CodeHeaderStyle::Default => "default",
        crate::CodeHeaderStyle::None => "none",
        crate::CodeHeaderStyle::Label => "label",
        crate::CodeHeaderStyle::Bar => "bar",
        crate::CodeHeaderStyle::MacDots => "mac_dots",
    }
}

fn table_font_str(f: crate::TableFont) -> &'static str {
    match f {
        crate::TableFont::Body => "body",
        crate::TableFont::Mono => "mono",
    }
}

fn list_num_font_str(f: crate::ListNumberFont) -> &'static str {
    match f {
        crate::ListNumberFont::Body => "body",
        crate::ListNumberFont::Mono => "mono",
        crate::ListNumberFont::Heading => "heading",
    }
}

fn list_num_fmt_str(f: crate::ListNumberFormat) -> &'static str {
    match f {
        crate::ListNumberFormat::Dot => "dot",
        crate::ListNumberFormat::Paren => "paren",
        crate::ListNumberFormat::ZeroPad => "zero_pad",
    }
}

fn wikilink_str(s: crate::WikilinkStyle) -> &'static str {
    match s {
        crate::WikilinkStyle::Button => "button",
        crate::WikilinkStyle::Pill => "pill",
        crate::WikilinkStyle::Text => "text",
    }
}

fn mermaid_preset_str(p: crate::MermaidPreset) -> &'static str {
    match p {
        crate::MermaidPreset::Clean => "clean",
        crate::MermaidPreset::Outline => "outline",
        crate::MermaidPreset::Filled => "filled",
    }
}
