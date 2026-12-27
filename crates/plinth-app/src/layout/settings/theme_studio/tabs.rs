//! 主题工作室 6 个分页的布局与表单行构造（配方、界面 UI、色彩、字体排版、文档元素、源码）。

use plinth_i18n::t;
use plinth_render::Rect;
use plinth_theme::{
    CHROME_KEYS, CodeStyle, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, QuoteStyle,
    STYLE_PRESETS, SYNTAX_KEYS, TableStyle, ThemeDimension,
};

use super::super::*;
use super::{BAR_H, COMPACT_ROW_H, GRID_CARD_H, SectionBuilder, StudioRow};
use crate::app::settings::theme_studio::{
    ThemeStudioChoice, ThemeStudioField, ThemeStudioMetric, ThemeStudioSection, font_slot_labels,
};

impl SectionBuilder<'_> {
    pub(super) fn build_recipes(&mut self) {
        self.heading(t!("settings-studio-section-layers"));
        self.card(|this, count| {
            for dim in ThemeDimension::ALL {
                this.sep(count);
                let row = Rect::new(this.x, *this.y, this.group_w, COMPACT_ROW_H);
                let reroll_w = (this.measure_small(t!("settings-studio-reroll")) + 16.0).max(48.0);
                let lock_label = if this.studio.locks.is_locked(dim) {
                    t!("settings-studio-locked")
                } else {
                    t!("settings-studio-lock")
                };
                let lock_w = (this.measure_small(lock_label) + 16.0).max(48.0);
                let reroll = Rect::new(
                    row.right() - SETTINGS_INSET - reroll_w,
                    row.y + (COMPACT_ROW_H - 24.0) / 2.0,
                    reroll_w,
                    24.0,
                );
                let lock = Rect::new(reroll.x - 6.0 - lock_w, reroll.y, lock_w, 24.0);
                this.rows.push(StudioRow::Layer {
                    dim,
                    row,
                    lock,
                    reroll,
                    title: dim.label(this.zh).to_owned(),
                    summary: this.studio.draft.layer_summary(dim, this.zh),
                    locked: this.studio.locks.is_locked(dim),
                });
                *this.y += COMPACT_ROW_H;
            }
        });

        self.heading(t!("settings-studio-section-builtins"));
        self.card(|this, _| {
            let entries = plinth_theme::builtin_themes();
            let cols = 3usize;
            let pad = 10.0;
            let gap = 8.0;
            let cell_w =
                ((this.group_w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32).max(80.0);
            let mut items = Vec::new();
            let start_y = *this.y + pad;
            for (i, entry) in entries.iter().enumerate() {
                let palette = &entry
                    .variant(this.studio.draft.dark)
                    .expect("adaptive preset")
                    .palette;
                let col = i % cols;
                let row_idx = i / cols;
                let rx = this.x + pad + col as f32 * (cell_w + gap);
                let ry = start_y + row_idx as f32 * (GRID_CARD_H + gap);
                let active = this
                    .studio
                    .draft
                    .card
                    .eq_ignore_ascii_case(&plinth_theme::format_color(palette.editor_bg))
                    && this
                        .studio
                        .draft
                        .accent
                        .eq_ignore_ascii_case(&plinth_theme::format_color(palette.accent));
                items.push((
                    i,
                    Rect::new(rx, ry, cell_w, GRID_CARD_H),
                    entry.meta.name.clone(),
                    palette.editor_bg,
                    palette.accent,
                    active,
                ));
            }
            let total_rows = entries.len().div_ceil(cols);
            *this.y = start_y
                + total_rows as f32 * GRID_CARD_H
                + total_rows.saturating_sub(1) as f32 * gap
                + pad;
            this.rows.push(StudioRow::BuiltinGrid { items });
        });

        self.heading(t!("settings-studio-section-styles"));
        self.card(|this, _| {
            let cols = 3usize;
            let pad = 10.0;
            let gap = 8.0;
            let cell_w =
                ((this.group_w - pad * 2.0 - gap * (cols as f32 - 1.0)) / cols as f32).max(80.0);
            let mut items = Vec::new();
            let start_y = *this.y + pad;
            for (i, preset) in STYLE_PRESETS.iter().enumerate() {
                let col = i % cols;
                let row_idx = i / cols;
                let rx = this.x + pad + col as f32 * (cell_w + gap);
                let ry = start_y + row_idx as f32 * (GRID_CARD_H + gap);
                let name = if this.zh {
                    preset.name_zh
                } else {
                    preset.name_en
                };
                let desc = if this.zh {
                    preset.desc_zh
                } else {
                    preset.desc_en
                };
                let active = this.studio.draft.blockquote.style == Some(preset.style.quote)
                    && this.studio.draft.code_block.style == Some(preset.style.code)
                    && this.studio.draft.table.style == Some(preset.style.table);
                items.push((
                    preset.id,
                    Rect::new(rx, ry, cell_w, GRID_CARD_H),
                    name.to_owned(),
                    desc.to_owned(),
                    active,
                ));
            }
            let total_rows = STYLE_PRESETS.len().div_ceil(cols);
            *this.y = start_y
                + total_rows as f32 * GRID_CARD_H
                + total_rows.saturating_sub(1) as f32 * gap
                + pad;
            this.rows.push(StudioRow::StyleGrid { items });
        });

        self.heading(t!("settings-studio-meta-heading"));
        self.card(|this, count| {
            this.add_text_field(count, ThemeStudioField::MetaName, "My Theme", false);
            this.add_text_field(count, ThemeStudioField::MetaId, "custom.my-theme", false);
            this.add_text_field(count, ThemeStudioField::MetaAuthor, "Author", true);
            this.add_text_field(count, ThemeStudioField::MetaDesc, "Description", true);
        });
    }

    /// 「界面 UI」专属分页：覆盖窗口外框、顶栏/侧栏/状态栏、标签、控件卡片、弹窗与编辑器骨骼。
    pub(super) fn build_interface(&mut self) {
        self.heading(t!("settings-studio-ui-heading"));

        // 1. 窗口框架与区域底色
        let frame_count = [0usize, 1, 2, 3, 4, 5]
            .iter()
            .filter(|&&i| {
                CHROME_KEYS
                    .get(i)
                    .is_some_and(|k| this_has_chrome(self.studio, k))
            })
            .count()
            + usize::from(self.studio.draft.tinted_tab.is_some())
            + 1;
        self.card(|this, count| {
            this.section_toggle_row(
                ThemeStudioSection::UiFrame,
                t!("settings-studio-ui-frame"),
                format!("{frame_count} tokens"),
            );
            *count += 1;
            if this.studio.is_section_expanded(ThemeStudioSection::UiFrame) {
                this.add_color_field(count, ThemeStudioField::PaletteFrame, "#RRGGBB", false);
                for idx in [0usize, 1, 2, 3, 4, 5] {
                    this.add_color_field(count, ThemeStudioField::Chrome(idx), "auto", true);
                }
                let tinted = this.studio.draft.tinted_tab.unwrap_or(true);
                this.add_choice(
                    count,
                    ThemeStudioChoice::TintedTab,
                    t!("settings-studio-tinted-tab"),
                    if tinted {
                        if this.zh { "开启 · Tinted" } else { "On" }.to_owned()
                    } else {
                        if this.zh { "关闭 · Flat" } else { "Off" }.to_owned()
                    },
                );
            }
        });

        // 2. 卡片、按钮控件与弹出层
        let ctrl_keys = [6usize, 7, 8, 9, 10, 11, 12, 13, 14, 19, 20, 21, 31, 32, 33];
        let ctrl_custom = ctrl_keys
            .iter()
            .filter(|&&i| {
                CHROME_KEYS
                    .get(i)
                    .is_some_and(|k| this_has_chrome(self.studio, k))
            })
            .count()
            + usize::from(self.studio.draft.popup.is_some());
        self.card(|this, count| {
            this.section_toggle_row(
                ThemeStudioSection::UiControls,
                t!("settings-studio-ui-controls"),
                format!("{ctrl_custom} / {}", ctrl_keys.len() + 1),
            );
            *count += 1;
            if this
                .studio
                .is_section_expanded(ThemeStudioSection::UiControls)
            {
                this.add_color_field(count, ThemeStudioField::PalettePopup, "auto", true);
                for idx in ctrl_keys {
                    this.add_color_field(count, ThemeStudioField::Chrome(idx), "auto", true);
                }
            }
        });

        // 3. 交互状态、行号栏、Git 与编辑区微件
        let ed_keys = [
            15usize, 16, 17, 18, 22, 23, 24, 25, 26, 27, 28, 29, 30, 34, 35, 36,
        ];
        let ed_custom = ed_keys
            .iter()
            .filter(|&&i| {
                CHROME_KEYS
                    .get(i)
                    .is_some_and(|k| this_has_chrome(self.studio, k))
            })
            .count();
        self.card(|this, count| {
            this.section_toggle_row(
                ThemeStudioSection::UiEditor,
                t!("settings-studio-ui-editor"),
                format!("{ed_custom} / {}", ed_keys.len() + 7),
            );
            *count += 1;
            if this
                .studio
                .is_section_expanded(ThemeStudioSection::UiEditor)
            {
                this.add_color_field(count, ThemeStudioField::PaletteSelection, "auto", true);
                for idx in ed_keys {
                    this.add_color_field(count, ThemeStudioField::Chrome(idx), "auto", true);
                }
                for field in [
                    ThemeStudioField::PaletteGutterNormal,
                    ThemeStudioField::PaletteGutterCurrent,
                    ThemeStudioField::PaletteGitModified,
                    ThemeStudioField::PaletteGitAdded,
                    ThemeStudioField::PaletteGitDeleted,
                    ThemeStudioField::PaletteGitConflict,
                ] {
                    this.add_color_field(count, field, "auto", true);
                }
            }
        });
    }

    pub(super) fn build_colors(&mut self) {
        self.heading(t!("settings-studio-section-palette"));
        self.card(|this, count| {
            if let Some(bg) = this.studio.draft.backdrop {
                for i in 0..bg.stops.len() + usize::from(bg.glow.is_some()) {
                    this.add_color_field(
                        count,
                        ThemeStudioField::BackdropStop(i),
                        "#RRGGBB",
                        false,
                    );
                }
            }
            for (field, placeholder, allow_reset) in [
                (ThemeStudioField::PaletteCard, "#RRGGBB", false),
                (ThemeStudioField::PaletteText, "#RRGGBB", false),
                (ThemeStudioField::PaletteTextMuted, "#RRGGBB", false),
                (ThemeStudioField::PaletteTextDim, "auto", true),
                (ThemeStudioField::PaletteAccent, "#RRGGBB", false),
                (ThemeStudioField::PaletteAccentFill, "auto", true),
                (ThemeStudioField::PaletteError, "auto", true),
                (ThemeStudioField::PaletteWarning, "auto", true),
            ] {
                this.add_color_field(count, field, placeholder, allow_reset);
            }
        });

        self.card(|this, count| {
            this.section_toggle_row(
                ThemeStudioSection::Syntax,
                t!("settings-studio-section-syntax"),
                format!("{} / {}", this.studio.draft.syntax.len(), SYNTAX_KEYS.len()),
            );
            *count += 1;
            if this.studio.is_section_expanded(ThemeStudioSection::Syntax) {
                for i in 0..SYNTAX_KEYS.len() {
                    this.add_color_field(count, ThemeStudioField::Syntax(i), "auto", true);
                }
            }
        });

        self.card(|this, count| {
            this.section_toggle_row(
                ThemeStudioSection::Alerts,
                t!("settings-studio-section-alerts"),
                format!(
                    "{} / 5",
                    this.studio
                        .draft
                        .alerts
                        .iter()
                        .filter(|a| a.is_some())
                        .count()
                ),
            );
            *count += 1;
            if this.studio.is_section_expanded(ThemeStudioSection::Alerts) {
                for i in 0..5 {
                    this.add_color_field(count, ThemeStudioField::Alert(i), "auto", true);
                }
            }
        });

        self.card(|this, count| {
            this.section_toggle_row(
                ThemeStudioSection::Ansi,
                t!("settings-studio-section-ansi"),
                if this.studio.draft.ansi.is_some() {
                    "16 / 16".to_owned()
                } else {
                    "auto".to_owned()
                },
            );
            *count += 1;
            if this.studio.is_section_expanded(ThemeStudioSection::Ansi) {
                for i in 0..16 {
                    this.add_color_field(count, ThemeStudioField::Ansi(i), "auto", true);
                }
            }
        });
    }

    pub(super) fn build_typography(&mut self) {
        let labels = font_slot_labels();
        let descs_zh = [
            "窗口标题、菜单、侧栏与设置面板西文主字体",
            "界面微件与设置面板中文显示字体",
            "Markdown 渲染正文西文阅读字体",
            "Markdown 渲染正文中文阅读字体",
            "H1–H6 各级标题西文字体",
            "H1–H6 各级标题中文字体",
            "源代码编辑区、行内代码与代码块等宽字体",
            "等宽代码块中的中文回落字体",
            "用于 *强调* 文本的楷体/特色衬线字体",
        ];
        let descs_en = [
            "UI chrome, tabs, sidebar, and settings labels",
            "CJK fallback font for interface controls",
            "Rendered Markdown Latin body prose font",
            "Rendered Markdown CJK body prose font",
            "H1–H6 Markdown Latin heading font",
            "H1–H6 Markdown CJK heading font",
            "Editor, inline code, and fenced blocks monospace",
            "CJK fallback inside monospace code blocks",
            "Special font for *emphasized* spans (e.g. Kai)",
        ];

        self.heading(t!("settings-studio-ui-fonts"));
        self.card(|this, count| {
            for slot in [0usize, 1, 6, 7] {
                this.add_font_link(
                    count,
                    slot,
                    labels[slot],
                    if this.zh {
                        descs_zh[slot]
                    } else {
                        descs_en[slot]
                    },
                    t!("settings-font-follow-theme"),
                );
            }
        });

        self.heading(t!("settings-studio-section-fonts"));
        self.card(|this, count| {
            for slot in [2usize, 3, 4, 5, 8] {
                this.add_font_link(
                    count,
                    slot,
                    labels[slot],
                    if this.zh {
                        descs_zh[slot]
                    } else {
                        descs_en[slot]
                    },
                    t!("settings-font-follow-theme"),
                );
            }
        });

        self.heading(t!("settings-studio-section-metrics"));
        self.card(|this, count| {
            let d = &this.studio.draft;
            this.add_stepper(
                count,
                ThemeStudioMetric::FontSize,
                t!("settings-markdown-font-size"),
                format!("{:.1} px", d.font_size.unwrap_or(16.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::LineHeight,
                t!("settings-line-height"),
                format!("{:.2}", d.line_height.unwrap_or(1.5)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ParagraphGap,
                t!("settings-paragraph-spacing"),
                format!("{:.2} em", d.paragraph_gap.unwrap_or(0.8)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::LetterSpacing,
                t!("settings-letter-spacing"),
                format!("{:.3} em", d.letter_spacing.unwrap_or(0.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ContentWidth,
                t!("settings-content-width"),
                format!("{} px", d.content_width.unwrap_or(720)),
            );
        });
    }

    pub(super) fn build_elements(&mut self) {
        self.build_heading_elements();

        self.heading(t!("settings-studio-section-quote"));
        self.card(|this, count| {
            let q = &this.studio.draft.blockquote;
            let zh = this.zh;
            let txt = |zh_s: &'static str, en_s: &'static str| if zh { zh_s } else { en_s };
            this.add_choice(
                count,
                ThemeStudioChoice::QuoteStyle,
                txt("引用风格", "Quote Style"),
                match q.style.unwrap_or(QuoteStyle::Bar) {
                    QuoteStyle::Bar => txt("竖线", "Bar"),
                    QuoteStyle::Plain => txt("无框", "Plain"),
                    QuoteStyle::Tinted => txt("浅底卡片", "Tinted"),
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::QuoteBarWidth,
                txt("竖线宽度", "Bar Width"),
                format!("{:.1} px", q.bar_width.unwrap_or(3.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::QuoteIndent,
                txt("左侧缩进", "Indent"),
                format!("{:.0} px", q.indent.unwrap_or(20.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::QuoteRadius,
                txt("圆角半径", "Radius"),
                format!("{:.1} px", q.radius.unwrap_or(4.0)),
            );
            this.add_color_field(count, ThemeStudioField::QuoteColor, "$text_muted", true);
            this.add_color_field(count, ThemeStudioField::QuoteBarColor, "$border", true);
            this.add_color_field(count, ThemeStudioField::QuoteBg, "auto", true);
        });

        self.build_code_elements();
        self.build_table_list_elements();

        self.heading(t!("settings-studio-section-inline"));
        self.card(|this, count| {
            let d = &this.studio.draft;
            let zh = this.zh;
            let txt = |zh_s: &'static str, en_s: &'static str| if zh { zh_s } else { en_s };
            this.add_choice(
                count,
                ThemeStudioChoice::LinkUnderline,
                txt("链接下划线", "Link Underline"),
                match d.link.underline.unwrap_or(LinkUnderline::Default) {
                    LinkUnderline::Default | LinkUnderline::Always => txt("始终显示", "Always"),
                    LinkUnderline::Hover => txt("悬停显示", "On Hover"),
                    LinkUnderline::None => txt("不显示", "None"),
                }
                .to_owned(),
            );
            this.add_color_field(count, ThemeStudioField::LinkColor, "$accent", true);
            this.add_choice(
                count,
                ThemeStudioChoice::WikilinkStyle,
                txt("双链样式", "Wikilink Style"),
                match d
                    .wikilink
                    .style
                    .unwrap_or(plinth_theme::WikilinkStyle::Button)
                {
                    plinth_theme::WikilinkStyle::Button => txt("按钮", "Button"),
                    plinth_theme::WikilinkStyle::Pill => txt("胶囊", "Pill"),
                    plinth_theme::WikilinkStyle::Text => txt("纯文本", "Text"),
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::WikilinkRadius,
                txt("双链圆角", "Wikilink Radius"),
                format!("{:.1} px", d.wikilink.radius.unwrap_or(5.0)),
            );
            this.add_color_field(count, ThemeStudioField::WikilinkColor, "auto", true);
            this.add_color_field(count, ThemeStudioField::WikilinkBg, "auto", true);
            this.add_color_field(count, ThemeStudioField::WikilinkBorder, "auto", true);
            this.add_color_field(count, ThemeStudioField::WikilinkHoverBg, "auto", true);
            this.add_stepper(
                count,
                ThemeStudioMetric::StrongWeight,
                txt("粗体字重", "Bold Weight"),
                format!("{}", d.strong.weight.unwrap_or(700)),
            );
            this.add_color_field(count, ThemeStudioField::StrongColor, "$text", true);
            this.add_choice(
                count,
                ThemeStudioChoice::EmStyle,
                txt("斜体样式", "Emphasis Style"),
                if d.em.em_font.unwrap_or(false) {
                    txt("强调字体", "Em Font")
                } else {
                    txt("斜体", "Italic")
                }
                .to_owned(),
            );
            this.add_color_field(count, ThemeStudioField::EmColor, "$text", true);
            this.add_color_field(count, ThemeStudioField::MarkBg, "auto", true);
            this.add_color_field(count, ThemeStudioField::MarkColor, "$text", true);
        });
    }

    fn build_heading_elements(&mut self) {
        self.heading(t!("settings-studio-section-headings"));
        self.card(|this, _| {
            let labels = [
                t!("settings-studio-heading-all").to_owned(),
                "H1".to_owned(),
                "H2".to_owned(),
                "H3".to_owned(),
                "H4".to_owned(),
                "H5".to_owned(),
                "H6".to_owned(),
            ];
            let pad = 8.0;
            let gap = 6.0;
            let bw = ((this.group_w - pad * 2.0 - gap * 6.0) / 7.0).max(32.0);
            let rects: Vec<(usize, Rect, String)> = labels
                .into_iter()
                .enumerate()
                .map(|(i, label)| {
                    (
                        i,
                        Rect::new(
                            this.x + pad + i as f32 * (bw + gap),
                            *this.y + 8.0,
                            bw,
                            26.0,
                        ),
                        label,
                    )
                })
                .collect();
            *this.y += 42.0;
            this.rows.push(StudioRow::HeadingBar { rects });
        });

        let lvl = self.studio.selected_heading;
        self.card(|this, count| {
            let d = &this.studio.draft;
            let zh = this.zh;
            let txt = |zh_s: &'static str, en_s: &'static str| if zh { zh_s } else { en_s };
            if lvl == 0 {
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsWeight,
                    txt("字重", "Weight"),
                    format!("{}", d.headings_weight.unwrap_or(600)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsLineHeight,
                    txt("行高", "Line Height"),
                    format!("{:.2}", d.headings_line_height.unwrap_or(1.25)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsMarginTop,
                    txt("上边距", "Top Margin"),
                    format!("{:.2} em", d.headings_margin_top.unwrap_or(1.25)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingsMarginBottom,
                    txt("下边距", "Bottom Margin"),
                    format!("{:.2} em", d.headings_margin_bottom.unwrap_or(0.4)),
                );
                this.add_choice(
                    count,
                    ThemeStudioChoice::HeadingsAlign,
                    txt("对齐方式", "Alignment"),
                    match d.headings_align.unwrap_or(HeadingAlign::Left) {
                        HeadingAlign::Left => txt("左对齐", "Left"),
                        HeadingAlign::Center => txt("居中", "Center"),
                    }
                    .to_owned(),
                );
                this.add_color_field(count, ThemeStudioField::HeadingsColor, "$text", true);
            } else {
                let idx = lvl - 1;
                let h = &d.headings[idx];
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingScale(idx),
                    txt("字号倍率", "Size Scale"),
                    format!("{:.2}x", h.scale.unwrap_or(1.5)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingWeight(idx),
                    txt("字重", "Weight"),
                    format!("{}", h.weight.or(d.headings_weight).unwrap_or(600)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingLineHeight(idx),
                    txt("行高", "Line Height"),
                    format!(
                        "{:.2}",
                        h.line_height.or(d.headings_line_height).unwrap_or(1.25)
                    ),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingMarginTop(idx),
                    txt("上边距", "Top Margin"),
                    format!("{:.2} em", h.margin_top.unwrap_or(1.2)),
                );
                this.add_stepper(
                    count,
                    ThemeStudioMetric::HeadingMarginBottom(idx),
                    txt("下边距", "Bottom Margin"),
                    format!("{:.2} em", h.margin_bottom.unwrap_or(0.4)),
                );
                this.add_choice(
                    count,
                    ThemeStudioChoice::HeadingAlign(idx),
                    txt("对齐方式", "Alignment"),
                    match h.align.unwrap_or(HeadingAlign::Left) {
                        HeadingAlign::Left => txt("左对齐", "Left"),
                        HeadingAlign::Center => txt("居中", "Center"),
                    }
                    .to_owned(),
                );
                this.add_choice(
                    count,
                    ThemeStudioChoice::HeadingRule(idx),
                    txt("装饰线", "Rule"),
                    match h.rule.unwrap_or(HeadingRule::None) {
                        HeadingRule::None => txt("无", "None"),
                        HeadingRule::Below => txt("下划线", "Underline"),
                        HeadingRule::Double => txt("双下划线", "Double"),
                        HeadingRule::LeftBar => txt("左竖线", "Left Bar"),
                    }
                    .to_owned(),
                );
                this.add_color_field(count, ThemeStudioField::HeadingColor(idx), "$text", true);
                this.add_color_field(
                    count,
                    ThemeStudioField::HeadingRuleColor(idx),
                    "$border",
                    true,
                );
            }
        });
    }

    fn build_code_elements(&mut self) {
        self.heading(t!("settings-studio-section-code"));
        self.card(|this, count| {
            let ic = &this.studio.draft.inline_code;
            let cb = &this.studio.draft.code_block;
            let zh = this.zh;
            let txt = |zh_s: &'static str, en_s: &'static str| if zh { zh_s } else { en_s };
            this.add_choice(
                count,
                ThemeStudioChoice::CodeStyle,
                txt("代码块风格", "Code Block Style"),
                match cb.style.unwrap_or(CodeStyle::Flat) {
                    CodeStyle::Flat => txt("平铺", "Flat"),
                    CodeStyle::Outline => txt("描边", "Outline"),
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::CodeScale,
                txt("代码块字号倍率", "Code Block Scale"),
                format!("{:.2}x", cb.scale.unwrap_or(0.85)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::CodeLineHeight,
                txt("代码块行高", "Code Block Line Height"),
                format!("{:.2}", cb.line_height.unwrap_or(1.45)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::CodeRadius,
                txt("代码块圆角", "Code Block Radius"),
                format!("{:.1} px", cb.radius.unwrap_or(6.0)),
            );
            this.add_color_field(count, ThemeStudioField::CodeBg, "auto", true);
            this.add_color_field(count, ThemeStudioField::CodeBorder, "$border", true);
            this.add_stepper(
                count,
                ThemeStudioMetric::InlineCodeScale,
                txt("行内代码倍率", "Inline Code Scale"),
                format!("{:.2}x", ic.scale.unwrap_or(0.85)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::InlineCodeRadius,
                txt("行内代码圆角", "Inline Code Radius"),
                format!("{:.1} px", ic.radius.unwrap_or(4.0)),
            );
            this.add_color_field(count, ThemeStudioField::InlineCodeColor, "$text", true);
            this.add_color_field(count, ThemeStudioField::InlineCodeBg, "auto", true);
            this.add_color_field(count, ThemeStudioField::InlineCodeBorder, "$border", true);
        });
    }

    fn build_table_list_elements(&mut self) {
        self.heading(t!("settings-studio-section-table-list"));
        self.card(|this, count| {
            let tb = &this.studio.draft.table;
            let ls = &this.studio.draft.list;
            let hr = &this.studio.draft.hr;
            let zh = this.zh;
            let txt = |zh_s: &'static str, en_s: &'static str| if zh { zh_s } else { en_s };
            this.add_choice(
                count,
                ThemeStudioChoice::TableStyle,
                txt("表格样式", "Table Style"),
                match tb.style.unwrap_or(TableStyle::Grid) {
                    TableStyle::Grid => txt("网格", "Grid"),
                    TableStyle::Horizontal => txt("横线", "Horizontal"),
                    TableStyle::Striped => txt("斑马纹", "Striped"),
                    TableStyle::GridStriped => txt("网格斑马纹", "Grid Striped"),
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::TableScale,
                txt("表格字号倍率", "Table Scale"),
                format!("{:.2}x", tb.scale.unwrap_or(0.88)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::TableRadius,
                txt("表格圆角", "Table Radius"),
                format!("{:.1} px", tb.radius.unwrap_or(6.0)),
            );
            this.add_color_field(count, ThemeStudioField::TableHeaderBg, "auto", true);
            this.add_color_field(count, ThemeStudioField::TableHeaderColor, "$text", true);
            this.add_color_field(count, ThemeStudioField::TableStripeBg, "auto", true);
            this.add_color_field(count, ThemeStudioField::TableBorder, "$border", true);
            this.add_color_field(count, ThemeStudioField::TableLine, "$border", true);
            this.add_choice(
                count,
                ThemeStudioChoice::ListBullet,
                txt("列表符号", "List Marker"),
                match ls.bullet.unwrap_or(ListBullet::Disc) {
                    ListBullet::Disc => txt("圆点", "Disc"),
                    ListBullet::Dash => txt("短横", "Dash"),
                    ListBullet::Square => txt("方块", "Square"),
                    ListBullet::Twin => plinth_i18n::t!("settings-studio-bullet-twin"),
                    ListBullet::Ring => plinth_i18n::t!("settings-studio-bullet-ring"),
                    ListBullet::Diamond => plinth_i18n::t!("settings-studio-bullet-diamond"),
                    ListBullet::None => plinth_i18n::t!("settings-studio-bullet-none"),
                }
                .to_owned(),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ListIndent,
                txt("列表缩进", "List Indent"),
                format!("{:.2} em", ls.indent.unwrap_or(2.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::ListGap,
                txt("列表项间距", "List Item Gap"),
                format!("{:.2} em", ls.gap.unwrap_or(0.25)),
            );
            this.add_color_field(count, ThemeStudioField::ListColor, "$accent", true);
            this.add_stepper(
                count,
                ThemeStudioMetric::HrHeight,
                txt("分割线粗细", "Divider Thickness"),
                format!("{:.1} px", hr.height.unwrap_or(2.0)),
            );
            this.add_stepper(
                count,
                ThemeStudioMetric::HrMargin,
                txt("分割线边距", "Divider Margin"),
                format!("{:.2} em", hr.margin.unwrap_or(1.2)),
            );
            this.add_color_field(count, ThemeStudioField::HrColor, "$border", true);
        });
    }

    pub(super) fn build_source(&mut self, body_bottom: f32) {
        let label = if self.studio.source_copy {
            t!("settings-theme-copy-preview")
        } else {
            t!("settings-studio-source-apply")
        };
        let apply_w = (self.measure_small(label) + 20.0).max(74.0);
        let sync_w = (self.measure_small(t!("settings-studio-source-sync")) + 20.0).max(88.0);
        let apply_btn = Rect::new(self.x, *self.y, apply_w, BAR_H);
        let sync_btn = (!self.studio.source_copy)
            .then(|| Rect::new(apply_btn.right() + 8.0, *self.y, sync_w, BAR_H));
        let open_btn = (!self.studio.source_copy && !cfg!(target_arch = "wasm32")).then(|| {
            let w = (self.measure_small(t!("settings-studio-open-editor")) + 20.0).max(84.0);
            Rect::new(self.x + self.group_w - w, *self.y, w, BAR_H)
        });
        *self.y += BAR_H + 8.0;

        let has_diag =
            self.studio.source_error.is_some() || !self.studio.diagnostics_errors.is_empty();
        let diag_rect = has_diag.then(|| {
            let r = Rect::new(self.x, *self.y, self.group_w, 34.0);
            *self.y += 42.0;
            r
        });

        let avail = (body_bottom - *self.y - SETTINGS_BOTTOM).max(240.0);
        let editor_card = Rect::new(self.x, *self.y, self.group_w, avail);
        let editor_rect = editor_card.inset(10.0, 10.0);
        self.cards.push(editor_card);
        self.rows.push(StudioRow::Source {
            apply_btn,
            sync_btn,
            open_btn,
            editor_card,
            editor_rect,
            diag_rect,
        });
        *self.y += avail + SETTINGS_GROUP_GAP;
    }
}

fn this_has_chrome(
    studio: &crate::app::settings::theme_studio::ThemeStudioState,
    key: &str,
) -> bool {
    studio.draft.chrome.contains_key(key)
}
