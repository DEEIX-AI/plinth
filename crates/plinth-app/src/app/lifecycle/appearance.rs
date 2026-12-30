//! 外观：界面缩放、字体、字号和主题。

use super::*;

/// Theme choice, resolved active theme, live preview override, and theme registry.
pub struct ThemeState {
    /// Theme choice from config; `Auto` follows the system appearance.
    pub choice: ThemeChoice,
    /// Currently resolved active theme.
    pub(crate) active: std::sync::Arc<plinth_theme::Theme>,
    /// Temporary live preview theme from the theme mixer (cleared on close or theme change).
    pub(crate) preview: Option<std::sync::Arc<plinth_theme::Theme>>,
    /// Revision number of the live preview theme for syncing across windows.
    pub(crate) preview_rev: u64,
    /// Revision number of the active typography theme.
    pub(crate) rev: u64,
    /// Available themes registry.
    pub(crate) registry: crate::theme::registry::ThemeRegistry,
}

impl App {
    #[cfg(target_os = "linux")]
    pub(crate) fn refresh_portal_theme(&mut self) {
        if self.theme.choice == ThemeChoice::Auto
            && forced_theme(&self.theme.choice).is_none()
            && let Some(theme) = crate::portal::appearance::current()
        {
            self.set_theme(theme);
        }
    }

    /// 返回界面缩放倍数（配置中的 `ui.zoom` 除以 100，未设置时为 1）。
    ///
    /// 独立设置窗口固定保持 1.0，不随主界面缩放变化。
    pub(crate) fn zoom(&self) -> f32 {
        if self.settings.standalone {
            return 1.0;
        }
        f32::from(self.config.ui_zoom.unwrap_or(100)) / 100.0
    }

    /// 把界面缩放倍数交给渲染器和红绿灯；新窗口建好时与缩放改变时调用。
    pub(in crate::app) fn sync_zoom(&mut self) {
        let zoom = self.zoom();
        if let Some(renderer) = &mut self.frame.renderer {
            renderer.set_zoom(zoom);
        }
        #[cfg(target_os = "macos")]
        if let Some(lights) = &self.link.traffic_lights {
            lights.set_zoom(f64::from(zoom));
        }
        self.measure_fonts();
        self.ime.last_area = None;
    }

    /// 按配置应用界面缩放：整个窗口按新的倍数绘制，窗口的物理尺寸不变。
    ///
    /// 布局按新的逻辑尺寸重新计算，红绿灯随顶栏的高度重新摆放；编辑区首行不变，滚动位置只限制
    /// 回有效范围。
    pub(in crate::app) fn apply_zoom(&mut self) {
        self.sync_zoom();
        self.place_traffic_lights();
        self.relayout();
        self.clamp_scroll();
        self.request_redraw();
    }

    /// 按当前字号与渲染缩放比例重新测量字体度量；字号、字体或缩放比例变化后调用。
    pub(in crate::app) fn measure_fonts(&mut self) {
        let Some(renderer) = &self.frame.renderer else {
            return;
        };
        let scale = renderer.scale_factor();
        self.metrics.ui = renderer.metrics(FontKind::Ui, self.fonts.ui);
        self.metrics.mono = renderer
            .metrics(FontKind::Mono, self.fonts.code)
            .on_pixel_grid(scale);
        self.metrics.cell = self.metrics.mono.cell;
        self.metrics.terminal = renderer
            .metrics(FontKind::Terminal, self.fonts.terminal)
            .on_pixel_grid(scale);
        self.metrics.terminal_cell = self.metrics.terminal.cell;
    }

    /// 按配置应用新的字号（逻辑像素）。
    ///
    /// 行高、可见行数和行号栏宽度随之变化；滚动位置限制回有效范围，并滚动到光标可见。终端的
    /// 行列数在下一次排版后随之变化。
    pub(in crate::app) fn apply_font_sizes(&mut self) {
        self.fonts = ViewFonts::of(&self.config);
        self.measure_fonts();

        self.clamp_scroll();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    /// 返回配置中的代码字体、界面字体、正文/标题字体和终端字体的列表；未配置时使用主题默认或
    /// 渲染层的系统字体路径表。终端字体与代码字体相同时不重复加载。
    pub(in crate::app) fn font_specs(&self) -> [Vec<FontSpec>; 12] {
        self.font_specs_for_theme(&self.theme.active)
    }

    /// 由候选主题和用户显式设置取预览或应用所需的字体（含 CJK 优先列表与数学字体）。
    pub(crate) fn font_specs_for_theme(&self, theme: &plinth_theme::Theme) -> [Vec<FontSpec>; 12] {
        let fonts = &theme.fonts;
        let themed = |names: &[String], emphasis: bool| {
            plinth_render::theme_font_specs(fonts, names, emphasis)
        };
        let preview_active = self.theme.preview.is_some();
        let terminal = configured_fonts(&self.config.terminal_font);
        let override_slot = |base: Vec<FontSpec>, custom: &Option<String>| {
            if !preview_active && custom.is_some() {
                let mut names = configured_fonts(custom);
                for spec in base {
                    if !names.contains(&spec) {
                        names.push(spec);
                    }
                }
                names
            } else {
                base
            }
        };
        let (editor, mono_cjk) =
            if preview_active && (!fonts.mono.is_empty() || !fonts.mono_cjk.is_empty()) {
                (themed(&fonts.mono, false), themed(&fonts.mono_cjk, false))
            } else if self.config.editor_font.is_some() {
                (configured_fonts(&self.config.editor_font), Vec::new())
            } else {
                (themed(&fonts.mono, false), themed(&fonts.mono_cjk, false))
            };
        let editor = override_slot(editor, &self.config.editor_latin_font);
        let mono_cjk = override_slot(mono_cjk, &self.config.editor_cjk_font);
        let terminal = if terminal == editor {
            Vec::new()
        } else {
            terminal
        };
        let ui = if preview_active && (!fonts.ui.is_empty() || !fonts.ui_cjk.is_empty()) {
            let mut specs = themed(&fonts.ui, false);
            specs.extend(themed(&fonts.ui_cjk, false));
            specs
        } else if self.config.ui_font.is_some() {
            configured_fonts(&self.config.ui_font)
        } else {
            let mut specs = themed(&fonts.ui, false);
            specs.extend(themed(&fonts.ui_cjk, false));
            specs
        };
        let (body, body_cjk) =
            if preview_active && (!fonts.body.is_empty() || !fonts.body_cjk.is_empty()) {
                (themed(&fonts.body, false), themed(&fonts.body_cjk, false))
            } else if self.config.markdown_body_font.is_some() {
                (
                    configured_fonts(&self.config.markdown_body_font),
                    Vec::new(),
                )
            } else {
                (themed(&fonts.body, false), themed(&fonts.body_cjk, false))
            };
        let body = override_slot(body, &self.config.markdown_latin_font);
        let body_cjk = override_slot(body_cjk, &self.config.markdown_cjk_font);
        let (heading, heading_cjk) =
            if preview_active && (!fonts.heading.is_empty() || !fonts.heading_cjk.is_empty()) {
                (
                    themed(&fonts.heading, false),
                    themed(&fonts.heading_cjk, false),
                )
            } else if self.config.markdown_heading_font.is_some() {
                (
                    configured_fonts(&self.config.markdown_heading_font),
                    Vec::new(),
                )
            } else if !preview_active
                && (self.config.markdown_latin_font.is_some()
                    || self.config.markdown_body_font.is_some())
            {
                // 空的标题链由渲染器按正文回退，字号与字重仍按标题级别计算。
                (Vec::new(), Vec::new())
            } else {
                (
                    themed(&fonts.heading, false),
                    themed(&fonts.heading_cjk, false),
                )
            };
        let heading_cjk = if !preview_active && self.config.markdown_cjk_font.is_some() {
            Vec::new()
        } else {
            heading_cjk
        };
        [
            editor,
            ui,
            body,
            terminal,
            heading,
            themed(&fonts.emphasis, true),
            body_cjk,
            heading_cjk,
            mono_cjk,
            themed(&fonts.math, false),
            override_slot(Vec::new(), &self.config.ui_latin_font),
            override_slot(Vec::new(), &self.config.ui_cjk_font),
        ]
    }

    /// 返回全部文字的字重（固定为常规 400）。
    pub(in crate::app) fn font_weight(&self) -> u16 {
        Config::FONT_WEIGHT
    }

    /// 判断当前生效的正文字体是否原生支持「偏细」(350) 字重。
    pub(crate) fn body_supports_light(&self) -> bool {
        if let Some(renderer) = self.frame.renderer.as_ref() {
            let supported = renderer.font_system().body_supports_light();
            self.frame.body_supports_light.set(supported);
            supported
        } else {
            self.frame.body_supports_light.get()
        }
    }

    /// 返回生效的正文字重覆盖（`350` / `450`；默认 `400` 或字体不支持 `350` 时返回 `None`）。
    pub(crate) fn markdown_body_weight(&self) -> Option<u16> {
        match self.config.markdown_font_weight {
            Some(400) | None => None,
            Some(w) if w < 400 && !self.body_supports_light() => None,
            Some(w) => Some(w),
        }
    }

    /// 返回 Markdown 编辑器正文基准字号（逻辑像素）。
    ///
    /// 未设置时跟随主题默认字号（或源码字号按比例推导）。
    pub(crate) fn markdown_base_size(&self) -> f32 {
        if self.config.markdown_custom_font_size != Some(false)
            && let Some(px) = self.config.markdown_font_size
        {
            return px
                .clamp(
                    *Config::MARKDOWN_FONT_SIZE_RANGE.start(),
                    *Config::MARKDOWN_FONT_SIZE_RANGE.end(),
                )
                .round();
        }
        self.theme_variant().style.font_size.unwrap_or_else(|| {
            (self.fonts.code * crate::app::preview::markdown::laid::BASE_RATIO).round()
        })
    }

    /// 返回 Markdown 正文行高倍数；未设置时使用主题默认。
    pub(crate) fn markdown_line_height(&self) -> f32 {
        self.config
            .markdown_line_height
            .unwrap_or(self.theme_variant().style.line_height)
    }

    /// 当前是否处于写作工作区的全宽 Markdown 源码模式（启用居中阅读栏、稀疏行号与舒适行距）。
    pub(crate) fn writing_markdown_source(&self) -> bool {
        self.writing_workspace()
            && self.editor.active().is_some_and(|doc| {
                doc.shows_text()
                    && doc.diff.is_none()
                    && doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                    && doc.preview_mode() == plinth_editor::PreviewMode::Source
            })
    }

    /// 文档 `doc` 是否启用 Markdown 源码语法降噪与行内/块级字形增强（含全宽源码与分栏左侧）。
    pub(crate) fn markdown_source_styled(&self, doc: &plinth_editor::Document) -> bool {
        self.writing_workspace()
            && doc.diff.is_none()
            && doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
    }

    /// 返回当前文本编辑区的有效行高（逻辑像素）。
    ///
    /// 写作工作区全宽 Markdown 源码模式下适度放宽行高以提升长文可读性，其余视图保持
    /// `self.fonts.line_height` 不变。
    pub(crate) fn editor_line_height(&self) -> f32 {
        if self.writing_markdown_source() {
            let ratio = self.markdown_line_height().clamp(1.72, 2.0);
            (self.fonts.code * ratio)
                .round()
                .max(self.fonts.line_height)
        } else {
            self.fonts.line_height
        }
    }

    /// 当前源码编辑区的行号显示模式（默认稀疏显示并在悬停行号栏时显影）。
    pub(crate) fn line_numbers_mode(&self) -> plinth_config::LineNumbers {
        self.config.line_numbers.unwrap_or_default()
    }

    /// 设置源码编辑区行号显示模式并写回配置。
    pub(in crate::app) fn set_line_numbers_mode(&mut self, mode: plinth_config::LineNumbers) {
        self.config.line_numbers = Some(mode);
        self.motion.gutter_hover_fade = None;
        self.motion.gutter_hover_line = None;
        self.relayout();
        self.save_config();
        self.request_redraw();
    }

    /// 在开启（默认稀疏）与关闭之间切换源码行号显示。
    pub(in crate::app) fn toggle_line_numbers(&mut self) {
        let next = if self.line_numbers_mode() == plinth_config::LineNumbers::Off {
            plinth_config::LineNumbers::Sparse
        } else {
            plinth_config::LineNumbers::Off
        };
        self.set_line_numbers_mode(next);
    }

    /// 返回当前文本编辑区行级背景带（当前行高亮、跳转脉冲、代码块/Frontmatter 卡片、粘滞悬停）
    /// 的水平与垂直边界，全宽 Markdown 源码模式下收窄至居中阅读栏。
    pub(crate) fn editor_row_band(&self, y: f32, height: f32) -> Rect {
        let editor = self.layout.editor;
        if self.writing_markdown_source() {
            let left = (self.layout.text.x - 4.0).max(editor.x + 6.0);
            let right = (self.layout.text.right() - SCROLLBAR_HIT + 6.0).min(editor.right() - 6.0);
            Rect::new(left, y, (right - left).max(0.0), height)
        } else {
            Rect::new(editor.x + 6.0, y, (editor.w - 12.0).max(0.0), height)
        }
    }

    pub(crate) fn markdown_column(&self, area: Rect) -> crate::layout::ReadingColumn {
        crate::layout::ReadingColumn::compute(
            area,
            self.markdown_content_width(),
            self.theme.active.layout.page_padding,
        )
    }

    /// 返回 Markdown 编辑窗口正文最大宽度（逻辑像素）；未设置时兼容旧配置或使用主题默认。
    pub(crate) fn markdown_content_width(&self) -> f32 {
        if let Some(px) = self.config.markdown_content_width {
            return f32::from(px);
        }
        if self.config.markdown_text_width.is_none()
            && let Some(width) = self.theme_variant().style.content_width
        {
            return width.into();
        }
        match self.config.markdown_text_width.unwrap_or_default() {
            plinth_config::TextWidth::Narrow => crate::app::preview::markdown::laid::NARROW_WIDTH,
            plinth_config::TextWidth::Standard => crate::app::preview::markdown::laid::MAX_WIDTH,
            plinth_config::TextWidth::Wide => crate::app::preview::markdown::laid::WIDE_WIDTH,
            plinth_config::TextWidth::Full => f32::MAX,
        }
    }

    /// 返回 Markdown 正文字间距（em）；未设置时使用主题默认。
    pub(crate) fn markdown_letter_spacing(&self) -> f32 {
        self.config
            .markdown_letter_spacing
            .unwrap_or(self.theme_variant().style.letter_spacing)
    }

    /// 返回 Markdown 段落间距（em）；未设置时使用主题默认。
    pub(crate) fn markdown_paragraph_gap(&self) -> f32 {
        self.config
            .markdown_paragraph_spacing
            .unwrap_or(self.theme_variant().style.paragraph_gap)
    }

    /// 返回顶层纯文本段落首行缩进（字符 / `em`，0–8，默认 0 关闭；未设置时跟随主题）。
    pub(crate) fn markdown_first_line_indent(&self) -> u8 {
        self.config
            .markdown_first_line_indent
            .or(self.theme_variant().style.first_line_indent)
            .unwrap_or(0)
            .min(8)
    }

    /// 返回 Markdown 正文段落方向（`Auto` / `Ltr` / `Rtl`）。
    pub(crate) fn markdown_text_direction(&self) -> plinth_config::TextDirection {
        self.config.markdown_text_direction.unwrap_or_default()
    }

    /// 设置 Markdown 正文段落方向并写回配置。
    pub(in crate::app) fn set_markdown_text_direction(
        &mut self,
        direction: plinth_config::TextDirection,
    ) {
        self.config.markdown_text_direction = Some(direction);
        self.save_config();
        self.request_redraw();
    }

    /// 设置 Markdown 行高并写回配置；`None` 表示自动（跟随主题）。
    pub(in crate::app) fn set_markdown_line_height(&mut self, value: Option<f32>) {
        self.config.markdown_line_height = value;
        if self.writing_markdown_source() {
            self.clamp_scroll();
        }
        self.save_config();
        self.request_redraw();
    }

    /// 设置 Markdown 字间距并写回配置；`None` 表示自动（跟随主题）。
    pub(in crate::app) fn set_markdown_letter_spacing(&mut self, value: Option<f32>) {
        self.config.markdown_letter_spacing = value;
        self.save_config();
        self.request_redraw();
    }

    /// 设置 Markdown 正文字体大小并写回配置；`None` 表示自动（跟随主题）。
    pub(in crate::app) fn set_markdown_font_size(&mut self, value: Option<f32>) {
        self.config.markdown_custom_font_size = None;
        self.config.markdown_font_size = value;
        self.save_config();
        self.request_redraw();
    }

    /// 设置 Markdown 编辑窗口内容宽度并写回配置；`None` 表示自动（跟随主题）。
    pub(in crate::app) fn set_markdown_content_width(&mut self, value: Option<u16>) {
        self.config.markdown_content_width = value;
        self.config.markdown_text_width = None;
        if self.writing_markdown_source() {
            self.relayout();
        }
        self.save_config();
        self.request_redraw();
    }

    /// 设置 Markdown 正文宽度档位（窄 / 标准 / 宽 / 全宽），清除像素覆盖并写回配置。
    pub(in crate::app) fn set_markdown_text_width(&mut self, width: plinth_config::TextWidth) {
        self.config.markdown_content_width = None;
        self.config.markdown_text_width = Some(width);
        if self.writing_markdown_source() {
            self.relayout();
        }
        self.save_config();
        self.request_redraw();
    }

    /// 将 Markdown 编辑窗口内容宽度设为全宽（100%）并写回配置。
    pub(in crate::app) fn set_markdown_content_width_full(&mut self) {
        self.set_markdown_text_width(plinth_config::TextWidth::Full);
    }

    /// 设置 Markdown 段落间距并写回配置；`None` 表示自动（跟随主题）。
    pub(in crate::app) fn set_markdown_paragraph_spacing(&mut self, value: Option<f32>) {
        self.config.markdown_paragraph_spacing = value;
        self.save_config();
        self.request_redraw();
    }

    /// 设置 Markdown 顶层纯文本段落首行缩进字符数并写回配置。
    pub(in crate::app) fn set_markdown_first_line_indent(&mut self, chars: u8) {
        self.config.markdown_first_line_indent = Some(chars.min(8));
        self.save_config();
        self.request_redraw();
    }

    /// 切换底部状态栏显示并写回配置。
    pub(in crate::app) fn toggle_status_bar(&mut self) {
        let current = self.status_bar_mode();
        let next = if current == plinth_config::StatusBarMode::Hidden {
            self.status
                .last_visible_mode
                .filter(|&m| m != plinth_config::StatusBarMode::Hidden)
                .unwrap_or(plinth_config::StatusBarMode::Floating)
        } else {
            self.status.last_visible_mode = Some(current);
            plinth_config::StatusBarMode::Hidden
        };
        self.set_status_bar_mode(next);
    }

    /// 设置状态栏显示模式（隐藏 / 底部通栏 / 悬浮胶囊）并兼容旧 `editor.statusBar` 配置。
    pub(in crate::app) fn set_status_bar_mode(&mut self, mode: plinth_config::StatusBarMode) {
        if mode != plinth_config::StatusBarMode::Hidden {
            self.status.last_visible_mode = Some(mode);
        }
        if mode != plinth_config::StatusBarMode::Floating {
            self.hits
                .status
                .retain(|hit| !matches!(hit, crate::app::hits::StatusHit::Capsule));
        }
        self.config.status_bar_mode = Some(mode);
        self.config.status_bar = Some(mode != plinth_config::StatusBarMode::Hidden);
        self.save_config();
        self.relayout();
        self.request_redraw();
    }

    /// 恢复状态栏的全部外观、显示内容、字数统计与日期格式为默认值。
    pub(in crate::app) fn reset_status_bar_defaults(&mut self) {
        self.config.status_bar_mode = None;
        self.config.status_bar = None;
        self.config.status_bar_show_position = None;
        self.config.status_bar_show_save_state = None;
        self.config.status_bar_show_spell_check = None;
        self.config.status_bar_show_encoding = None;
        self.config.status_bar_show_words = None;
        self.config.status_bar_show_lines = None;
        self.config.status_bar_show_read_time = None;
        self.config.status_bar_show_backlinks = None;
        self.config.status_bar_show_modified = None;
        self.config.status_bar_show_created = None;
        self.config.status_bar_show_focus = None;
        self.config.status_bar_show_typewriter = None;
        self.config.status_bar_show_text_direction = None;
        self.config.status_bar_show_selection = None;
        self.config.status_bar_date_format = None;
        self.config.status_bar_auto_fade = None;
        self.config.ui_word_count_unit = None;
        self.status.last_visible_mode = None;
        self.save_config();
        self.relayout();
        self.request_redraw();
    }

    /// 返回状态栏设置（模式、显示内容、字数单位、日期格式、自动淡出）是否全部处于默认状态。
    pub(crate) fn status_bar_is_default(&self) -> bool {
        let default_mode = if matches!(
            self.effective_layout_preset(),
            plinth_config::LayoutPreset::Workbench
        ) {
            plinth_config::StatusBarMode::Floating
        } else {
            plinth_config::StatusBarMode::Hidden
        };
        self.status_bar_mode() == default_mode
            && !self.status_bar_show_position()
            && self.status_bar_show_save_state()
            && !self.status_bar_show_spell_check()
            && !self.status_bar_show_encoding()
            && self.status_bar_show_words()
            && !self.status_bar_show_lines()
            && self.status_bar_show_read_time()
            && !self.status_bar_show_backlinks()
            && !self.status_bar_show_modified()
            && !self.status_bar_show_created()
            && !self.status_bar_show_focus()
            && !self.status_bar_show_typewriter()
            && !self.status_bar_show_text_direction()
            && self.status_bar_show_selection()
            && !self.status_bar_auto_fade()
            && self.status_bar_date_format() == plinth_config::StatusBarDateFormat::default()
            && self.word_count_unit() == plinth_config::WordCountUnit::Words
    }

    /// 应用主题选择：`Auto` 交由系统决定，`Dark`、`Light` 固定为指定外观。
    pub(in crate::app) fn apply_theme(&mut self, choice: ThemeChoice) {
        self.theme.choice = choice;
        // 同步窗口外观：系统菜单、提示框和面板按窗口外观显示深浅，需与界面配色一致。
        if let Some(window) = &self.window.handle {
            window.set_theme(forced_theme(&choice));
        }

        match choice {
            ThemeChoice::Auto => {
                // 改为跟随系统：先查询一次当前外观，此后系统切换外观时会收到 `ThemeChanged`。
                #[cfg(target_os = "linux")]
                if let Some(theme) =
                    forced_theme(&choice).or_else(crate::portal::appearance::current)
                {
                    self.set_theme(theme);
                    return;
                }
                let dark = self
                    .window
                    .handle
                    .as_ref()
                    .and_then(|w| w.theme())
                    .map_or(self.palette.dark, |theme| theme != Theme::Light);
                self.set_theme(if dark { Theme::Dark } else { Theme::Light });
            }
            ThemeChoice::Dark => self.set_theme(Theme::Dark),
            ThemeChoice::Light => self.set_theme(Theme::Light),
        }
    }

    /// 返回为某个外观配置的主题 ID。
    pub(crate) fn configured_theme(&self, dark: bool) -> Option<&str> {
        let id = if dark {
            self.config.dark_theme.as_deref()
        } else {
            self.config.light_theme.as_deref()
        };
        id.filter(|id| *id != "same-as-light")
    }

    /// 选择对应外观的配色和排版数据；若存在匹配的临时随机预览主题则优先应用。
    pub(in crate::app) fn select_theme(&mut self, dark: bool) {
        let chosen = self
            .theme
            .preview
            .as_ref()
            .filter(|preview| preview.variant(dark).is_some())
            .cloned()
            .unwrap_or_else(|| self.theme.registry.with_overlays(self.preset_theme(dark)));
        let Some(variant) = chosen.variant(dark) else {
            return;
        };
        let effective = self.palette_for_preset(&chosen.meta.id, variant.palette);
        if self.palette.dark != dark
            || self.palette.base != effective
            || self.theme.active.as_ref() != chosen.as_ref()
        {
            self.palette = Palette::resolve(effective, variant, &chosen.layout);
            self.theme.active = chosen;
            self.theme.rev = self.theme.rev.wrapping_add(1);
            self.preview.markdown.memo = plinth_typeset::Memo::default();
            #[cfg(not(target_arch = "wasm32"))]
            self.sync_backdrop_image(false);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[allow(
        clippy::disallowed_methods,
        reason = "theme backdrop images are validated local assets inside the theme directory"
    )]
    pub(in crate::app) fn sync_backdrop_image(&mut self, force: bool) {
        const MAX_BYTES: u64 = 4 * 1024 * 1024;
        const MAX_EDGE: u32 = 1920;
        let path = self
            .theme
            .active
            .variant(self.palette.dark)
            .and_then(|v| v.backdrop_image.as_ref())
            .and_then(|img| img.path.clone());
        let Some(path) = path else {
            self.frame.backdrop_image = None;
            return;
        };
        if !force
            && self
                .frame
                .backdrop_image
                .as_ref()
                .is_some_and(|(cached, _)| cached == &path)
        {
            return;
        }
        let decoded = std::fs::metadata(&path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_BYTES)
            .and_then(|_| std::fs::read(&path).ok())
            .filter(|bytes| bytes.len() as u64 <= MAX_BYTES)
            .and_then(|bytes| plinth_preview::image::decode_bytes(&bytes).ok())
            .map(|px| {
                let edge = px.width.max(px.height);
                if edge > MAX_EDGE {
                    let scale = MAX_EDGE as f32 / edge as f32;
                    let w = ((px.width as f32 * scale).round() as u32).max(1);
                    let h = ((px.height as f32 * scale).round() as u32).max(1);
                    plinth_preview::image::resize(&px, w, h)
                } else {
                    px
                }
            });
        self.frame.backdrop_image = Some((path, decoded));
    }

    /// 采用另一窗口传来的随机预览主题并刷新当前外观。
    pub(crate) fn adopt_theme_preview(
        &mut self,
        preview: Option<std::sync::Arc<plinth_theme::Theme>>,
    ) {
        self.theme.preview = preview;
        self.set_theme(if self.palette.dark {
            Theme::Dark
        } else {
            Theme::Light
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_backdrop_image(true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn reload_themes(&mut self) {
        let errors = self.theme.registry.reload();
        for (_, error) in &errors {
            eprintln!("{error}");
        }
        if let Some(id) = self.configured_theme(self.palette.dark)
            && let Some((_, error)) = errors
                .iter()
                .find(|(failed, _)| failed.as_deref() == Some(id))
        {
            self.flash(plinth_i18n::t!(
                "settings-theme-reload-failed",
                error = error
            ));
            return;
        }
        let old_font_rev = self.font_rev;
        self.set_theme(if self.palette.dark {
            Theme::Dark
        } else {
            Theme::Light
        });
        self.sync_backdrop_image(true);
        // 字体文件可能在路径不变的情况下被替换。
        if self.font_rev == old_font_rev
            && !self.theme.active.fonts.assets.is_empty()
            && let Err(error) = self.apply_fonts()
        {
            self.flash(error);
        }
    }

    /// Markdown 元素样式。
    pub(crate) fn theme_variant(&self) -> &plinth_theme::ThemeVariant {
        self.theme
            .active
            .variant(self.palette.dark)
            .expect("active theme always has a matching variant")
    }

    /// 切到 `theme`：换成对应的主题，终端跟着换配色，并重新摆放标题栏按钮。
    pub(in crate::app) fn set_theme(&mut self, theme: Theme) {
        let previous = std::sync::Arc::clone(&self.theme.active);
        self.select_theme(theme == Theme::Dark);
        if previous.fonts != self.theme.active.fonts
            && let Err(error) = self.apply_fonts()
        {
            self.flash(error);
        }
        if previous.layout != self.theme.active.layout {
            self.relayout();
        }
        self.terminal_theme_changed();

        if let Some(renderer) = &mut self.frame.renderer {
            renderer.set_background(self.palette.frame_bg);
        }

        self.place_traffic_lights();
        self.request_redraw();
    }

    /// 按配置重新加载字体并刷新度量。
    ///
    /// # Errors
    ///
    /// 渲染层无法使用配置的字体时，返回面向用户的错误说明。
    pub(in crate::app) fn apply_fonts(&mut self) -> Result<(), String> {
        let [
            mono,
            ui,
            body,
            terminal,
            heading,
            emphasis,
            body_cjk,
            heading_cjk,
            mono_cjk,
            math,
            ui_latin,
            ui_cjk,
        ] = self.font_specs();
        let set = plinth_render::FontSet {
            mono: &mono,
            ui: &ui,
            body: &body,
            terminal: &terminal,
            heading: &heading,
            emphasis: &emphasis,
            body_cjk: &body_cjk,
            heading_cjk: &heading_cjk,
            mono_cjk: &mono_cjk,
            math: &math,
            ui_latin: &ui_latin,
            ui_cjk: &ui_cjk,
        };
        let weight = self.font_weight();

        if let Some(renderer) = &mut self.frame.renderer
            && renderer.set_fonts(set, weight).is_err()
        {
            return Err(plinth_i18n::t!("workspace-font-unusable").to_owned());
        }

        self.font_external_locale = plinth_i18n::external_locale();
        self.font_rev = self.font_rev.wrapping_add(1);
        let _ = self.body_supports_light();
        self.preview.markdown.memo = plinth_typeset::Memo::default();
        self.apply_font_sizes();
        Ok(())
    }
}

/// 把配置层的段落方向枚举映射为排版层的文字方向。
pub(crate) fn to_typeset_text_direction(
    direction: plinth_config::TextDirection,
) -> plinth_typeset::TextDirection {
    match direction {
        plinth_config::TextDirection::Auto => plinth_typeset::TextDirection::Auto,
        plinth_config::TextDirection::Ltr => plinth_typeset::TextDirection::Ltr,
        plinth_config::TextDirection::Rtl => plinth_typeset::TextDirection::Rtl,
    }
}

/// 把配置中以逗号分隔的字体名或字体文件路径转成 `FontSpec` 的列表，按书写顺序。
///
/// 未配置或只有空白时返回空列表，使用渲染层的默认字体。
pub(in crate::app) fn configured_fonts(configured: &Option<String>) -> Vec<FontSpec> {
    let requests = resolve_font_list(configured.as_deref());
    let spec = |request| match request {
        plinth_config::FontRequest::Name(name) => FontSpec::Name(name),
        plinth_config::FontRequest::Path(path) => FontSpec::Path(path),
    };
    requests.into_iter().map(spec).collect()
}

/// 配置的字体列表中第一个不可用的字体，及其写法和原因；都可用或未配置时返回 `None`。
pub(in crate::app) fn unusable_font(
    configured: &Option<String>,
) -> Option<(FontSpec, String, FontError)> {
    configured_fonts(configured).into_iter().find_map(|spec| {
        let error = spec.check().err()?;
        let name = match &spec {
            FontSpec::Name(name) => name.clone(),
            FontSpec::Path(path) => path.display().to_string(),
        };
        Some((spec, name, error))
    })
}

/// 返回启动时固定给窗口的主题。
///
/// 配置中的设置优先，其次读取环境变量 `PLINTH_THEME=dark|light`；都没有时返回 `None`，由系统
/// 决定（窗口跟随系统外观，切换时会收到 `ThemeChanged`）。
pub(in crate::app) fn forced_theme(choice: &ThemeChoice) -> Option<Theme> {
    match choice {
        ThemeChoice::Dark => Some(Theme::Dark),
        ThemeChoice::Light => Some(Theme::Light),
        ThemeChoice::Auto => match std::env::var("PLINTH_THEME").as_deref() {
            Ok("dark") => Some(Theme::Dark),
            Ok("light") => Some(Theme::Light),
            _ => None,
        },
    }
}
