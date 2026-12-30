//! 界面主题：深色、浅色两套配色，以及统一的字号、区域尺寸和圆角半径。
//!
//! 尺寸常量的单位均为逻辑像素。[`Palette`] 保存一套配色，[`ViewFonts`] 保存运行期的字号和行高；
//! 文件类型图标的记号和颜色由 [`file_kind`] 按文件名给出。

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod install;
mod kinds;
pub(crate) mod registry;
mod tokens;
mod workspace;
pub(crate) use tokens::{ShadowLevel, ShadowSpec, TintTier};
pub(crate) use workspace::{TreeSelectionStyle, WritingSurface};

pub use kinds::*;
pub use plinth_theme::{DiffShade, readable};

use std::borrow::Cow;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use plinth_config::BADGE_COLORS;
use plinth_core::text;
use plinth_render::Color;
use plinth_syntax::TokenKind;

use crate::icons::FileGlyph;

/// 同一次主题解析的不可变快照。绘制中借用，跨可变借用与导出时共享。
#[derive(Clone)]
pub struct Palette(Arc<ResolvedPalette>);

/// 选区工具栏在设置预览与正文中共用同一套尺寸和颜色。
pub(crate) struct SelectionToolbarStyle {
    pub background: Option<Color>,
    pub border: Option<Color>,
    pub icon: Color,
    pub hover: Color,
    pub active: Color,
    pub radius: f32,
    pub padding: f32,
    pub gap: f32,
    pub button: f32,
    pub icon_size: f32,
    pub shadow: bool,
}

/// 依赖当前主题、用户强调色和承载表面的配色缓存。
pub struct ResolvedPalette {
    pub(crate) selection_toolbar: SelectionToolbarStyle,
    pub(crate) base: plinth_theme::Palette,
    pub(crate) syntax_overrides: plinth_theme::SyntaxOverrides,
    pub(crate) checkbox_style: plinth_theme::CheckboxStyle,
    pub(crate) checkbox_colors: (Option<Color>, Option<Color>, Option<Color>),
    pub(crate) focus_dim: f32,
    pub(crate) control_radius: f32,
    pub(crate) tab_radius: f32,
    pub(crate) pill_tab_radius: f32,
    pub(crate) popup_radius: f32,
    pub(crate) bar_radius: f32,
    pub(crate) selection_radius: f32,
    pub(crate) card_shadow: plinth_theme::CardShadow,
    pub(crate) card_border_width: f32,
    pub(crate) card_border_explicit: bool,
    pub(crate) card_border_color: Option<Color>,
    pub(crate) surface_border_style: plinth_theme::BorderStyle,
    pub(crate) sidebar_border_width: Option<f32>,
    pub(crate) sidebar_shadow: Option<plinth_theme::CardShadow>,
    pub(crate) pane_divider_width: f32,
    pub(crate) window_frame: plinth_theme::WindowFrame,
    pub(crate) window_controls: plinth_theme::WindowControlsStyle,
    pub(crate) scrollbar_radius: Option<f32>,
    pub(crate) scrollbar_width: Option<f32>,
    pub(crate) surface_pattern: plinth_theme::SurfacePattern,
    pub(crate) surface_pattern_color: Color,
    pub(crate) surface_pattern_opacity: f32,
    pub(crate) surface_pattern_scale: Option<f32>,
    pub(crate) bevel_light: Color,
    pub(crate) bevel_dark: Color,
    pub(crate) mermaid_frame_radius: Option<f32>,
    pub(crate) mermaid_frame_border_width: f32,
    pub(crate) control_radius_explicit: bool,
    pub(crate) control_border_explicit: Option<Color>,
    tab_divider_explicit: bool,
    ui: plinth_cpui::Theme,
    pub(crate) sidebar: plinth_theme::SidebarColors,
    pub(crate) settings_sidebar: plinth_theme::SettingsSidebarStyle,
    pub(crate) sidebar_tabs: plinth_theme::ItemColors,
    pub(crate) shell_tabs: plinth_theme::ItemColors,
    pub(crate) popup_ui: plinth_cpui::Theme,
}

impl std::ops::Deref for Palette {
    type Target = ResolvedPalette;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::Deref for ResolvedPalette {
    type Target = plinth_theme::Palette;

    fn deref(&self) -> &Self::Target {
        &self.base
    }
}

impl Palette {
    pub(crate) fn resolve(
        base: plinth_theme::Palette,
        variant: &plinth_theme::ThemeVariant,
        layout: &plinth_theme::ThemeLayout,
    ) -> Self {
        let control_radius = layout.control_radius.map_or(RADIUS_ROW, f32::from);
        let tab_radius = layout.tab_radius.map_or(8.0, f32::from);
        let pill_tab_radius = layout.tab_radius.map_or(7.0, f32::from);
        let popup_radius = layout.popup_radius.map_or(RADIUS_CARD, f32::from);
        let bar_radius = layout.popup_radius.map_or(RADIUS_BAR, f32::from);
        let selection_radius = layout.selection_radius.map_or(RADIUS_SELECTION, f32::from);
        let (control_height, panel_pad) = match layout.density {
            Some(plinth_theme::ChromeDensity::Compact) => (26.0, 12.0),
            Some(plinth_theme::ChromeDensity::Spacious) => (32.0, 20.0),
            Some(plinth_theme::ChromeDensity::Comfortable) | None => {
                (SETTINGS_CONTROL_H, SETTINGS_PAD)
            }
        };
        let mut ui = plinth_cpui::Theme {
            control_height,
            icon_button_size: BUTTON,
            dialog_button_width: DIALOG_BUTTON_W,
            row_radius: control_radius,
            card_radius: layout.popup_radius.map_or(SETTINGS_CARD_RADIUS, f32::from),
            panel_pad,
            ..plinth_cpui::Theme::from_palette(&base)
        };
        // 仅在主题显式声明 `[chrome]` 对应键时覆盖默认中性表面，保持内置主题纯白卡片与细线外观不变。
        if variant.has_chrome_override("group_bg") {
            ui.surface = base.group_bg;
        }
        if variant.has_chrome_override("group_border") {
            ui.surface_border = base.group_border;
        }
        if variant.has_chrome_override("separator") {
            ui.divider = base.separator;
        }
        let has_control_bg = variant.has_chrome_override("control_bg");
        if has_control_bg {
            ui.controls.secondary.normal =
                plinth_theme::ColorPair::on(ui.surface, base.control_bg, base.text);
        }
        let mut popup_controls = base.control_colors(base.popup_bg.over(base.editor_surface()));
        if has_control_bg {
            popup_controls.secondary.normal =
                plinth_theme::ColorPair::on(base.popup_bg, base.control_bg, base.text);
        }
        let control_border_explicit = variant
            .has_chrome_override("control_border")
            .then_some(base.control_border);
        let tab_divider_explicit = variant.has_chrome_override("tab_divider");
        let button = layout
            .selection_toolbar_button_size
            .map_or(BUTTON, f32::from);
        let icon = variant.selection_toolbar_icon.unwrap_or(base.text_muted);
        Self(Arc::new(ResolvedPalette {
            selection_toolbar: SelectionToolbarStyle {
                background: variant.selection_toolbar_bg,
                border: variant.selection_toolbar_border,
                icon,
                hover: variant.selection_toolbar_icon_hover.unwrap_or(icon),
                active: variant.selection_toolbar_icon_active.unwrap_or(base.accent),
                radius: layout
                    .selection_toolbar_radius
                    .map_or(RADIUS_POPUP, f32::from),
                padding: layout.selection_toolbar_padding.map_or(4.0, f32::from),
                gap: layout.selection_toolbar_gap.map_or(4.0, f32::from),
                button,
                icon_size: layout
                    .selection_toolbar_icon_size
                    .map_or(14.0, f32::from)
                    .min(button),
                shadow: layout.selection_toolbar_shadow.unwrap_or(true),
            },
            sidebar: variant.workspace_colors(layout, &base),
            settings_sidebar: variant.settings_sidebar_style(layout, &base),
            sidebar_tabs: base.tab_colors(base.sidebar_bg.over(base.frame_bg)),
            shell_tabs: base.tab_colors(base.writing_shell_bg().over(base.frame_bg)),
            popup_ui: plinth_cpui::Theme {
                controls: popup_controls,
                ..ui
            },
            base,
            syntax_overrides: variant.syntax_overrides,
            checkbox_style: variant.style.checkbox,
            checkbox_colors: (
                variant.colors.checkbox_border,
                variant.colors.checkbox_fill,
                variant.colors.checkbox_check,
            ),
            focus_dim: variant.style.focus_dim.unwrap_or(FOCUS_DIM),
            control_radius,
            tab_radius,
            pill_tab_radius,
            popup_radius,
            bar_radius,
            selection_radius,
            card_shadow: layout.card_shadow.unwrap_or_default(),
            card_border_width: layout.card_border_width.unwrap_or(1.0),
            card_border_explicit: variant.card_border.is_some()
                || layout.card_border_width.is_some()
                || layout.surface_border_style.is_some(),
            card_border_color: variant.card_border.or_else(|| {
                (layout.card_border_width.is_some() || layout.surface_border_style.is_some())
                    .then_some(base.border)
            }),
            surface_border_style: layout.surface_border_style.unwrap_or_default(),
            sidebar_border_width: layout.sidebar_border_width,
            sidebar_shadow: layout.sidebar_shadow,
            pane_divider_width: layout.pane_divider_width.unwrap_or(1.0),
            window_frame: layout.window_frame.unwrap_or_default(),
            window_controls: layout.window_controls.unwrap_or_default(),
            scrollbar_radius: layout.scrollbar_radius.map(f32::from),
            scrollbar_width: layout.scrollbar_width.map(f32::from),
            surface_pattern: layout.surface_pattern.unwrap_or_default(),
            surface_pattern_color: variant.surface_pattern_color.unwrap_or(base.text),
            surface_pattern_opacity: layout.surface_pattern_opacity.unwrap_or(if base.dark {
                0.08
            } else {
                0.06
            }),
            surface_pattern_scale: layout.surface_pattern_scale,
            bevel_light: variant
                .bevel_light
                .unwrap_or_else(|| Color::hex(0xffffff).alpha(if base.dark { 0.22 } else { 0.85 })),
            bevel_dark: variant
                .bevel_dark
                .unwrap_or_else(|| Color::hex(0x000000).alpha(if base.dark { 0.55 } else { 0.35 })),
            mermaid_frame_radius: variant.style.mermaid.frame_radius,
            mermaid_frame_border_width: variant.style.mermaid.frame_border_width,
            control_radius_explicit: layout.control_radius.is_some(),
            control_border_explicit,
            tab_divider_explicit,
            ui,
        }))
    }

    pub(crate) fn checkbox_paint(&self) -> plinth_typeset::paint::CheckboxPaint {
        let (border, fill, check) = self.checkbox_colors;
        plinth_typeset::paint::CheckboxPaint {
            radius: self.checkbox_style.radius,
            fill: fill.unwrap_or(self.accent),
            mark: check.unwrap_or(self.text_on_accent),
            border: border.unwrap_or_else(|| self.text_muted.alpha(0.6)),
            background: self.editor_bg,
        }
    }

    pub(crate) fn for_dark(dark: bool) -> &'static Self {
        fn default_palette(dark: bool) -> Palette {
            let theme = &plinth_theme::builtin_themes()[0];
            let variant = theme
                .variant(dark)
                .expect("default theme has both variants");
            Palette::resolve(variant.palette, variant, &theme.layout)
        }
        static DARK: LazyLock<Palette> = LazyLock::new(|| default_palette(true));
        static LIGHT: LazyLock<Palette> = LazyLock::new(|| default_palette(false));
        if dark { &DARK } else { &LIGHT }
    }

    /// 返回查找匹配高亮装饰的稳定配色指纹，供装饰层增量缓存判定主题是否变化。
    pub fn search_decoration_fingerprint(&self) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        for c in [self.search_match, self.search_current] {
            for ch in [c.r, c.g, c.b, c.a] {
                ch.to_bits().hash(&mut h);
            }
        }
        h.finish()
    }

    /// 根据是否为当前聚焦匹配项，返回查找高亮装饰应使用的背景色。
    pub fn search_decoration_color(&self, is_current: bool) -> Color {
        if is_current {
            self.search_current
        } else {
            self.search_match
        }
    }

    /// 借用主题切换时已解析的通用控件配色。
    pub(crate) fn cpui_theme(&self) -> &plinth_cpui::Theme {
        &self.ui
    }

    pub(crate) fn controls(&self) -> &plinth_theme::ControlColors {
        &self.ui.controls
    }

    /// 只需要绘制背景的装饰层也复用可见性校正后的悬停色。
    pub(crate) fn hover_fill(&self) -> Color {
        self.controls().ghost.hover.background
    }

    /// 按当前布局实际选用的底色取对应的标签状态。
    pub(crate) fn tabs_on(&self, surface: Color) -> &plinth_theme::ItemColors {
        if surface == self.editor_bg {
            &self.ui.controls.tab
        } else if surface == self.sidebar_bg {
            &self.sidebar_tabs
        } else {
            &self.shell_tabs
        }
    }

    /// 返回用于声明式浮动卡片的阴影与 1 像素细边配置。
    pub(crate) fn card_frame(&self) -> plinth_cpui::CardFrame {
        plinth_cpui::CardFrame {
            shadow: self.shadow,
            border_base: self.popup_bg,
            border: self.popup_border,
        }
    }

    /// 返回写作者次级边栏 / 窗口外壳底色：若主题 `top_bar_bg != frame_bg` 则直接沿用，否则
    /// 确保窗口底色相对编辑区纸面 `editor_bg` 拉开足够明度差，让浮起卡片与圆角底栏轮廓清晰可辨。
    pub(crate) fn secondary_bg(&self) -> Color {
        self.writing_shell_bg()
    }

    /// 返回未选中标签之间的竖线分隔符颜色，叠在 `tab_strip_bg` 之上。
    pub(crate) fn tab_strip_divider(&self) -> Color {
        if self.tab_divider_explicit {
            return self.tab_divider;
        }
        let ink = if self.dark {
            Color::hex(0xFFFFFF)
        } else {
            Color::hex(0x000000)
        };
        ink.alpha(if self.dark { 0.075 } else { 0.065 })
    }

    /// 侧栏列表在失焦或按钮处于激活态时的克制中性底色（基于透明墨色叠加，在 `frame_bg` 上不过分抢眼）。
    pub(crate) fn sidebar_selected(&self) -> Color {
        let ink = if self.dark {
            Color::hex(0xFFFFFF)
        } else {
            Color::hex(0x000000)
        };
        ink.alpha(if self.dark { 0.09 } else { 0.062 })
    }

    /// 侧栏列表在拥有键盘焦点时的强调色浅底。
    pub(crate) fn sidebar_selected_focused(&self) -> Color {
        self.accent_fill.alpha(if self.dark { 0.28 } else { 0.14 })
    }

    /// 贴边纸面、活页标签、状态栏分隔线与空侧栏描边使用的极淡 `1 px` 轮廓色。
    pub(crate) fn chrome_border(&self) -> Color {
        let ink = if self.dark {
            Color::hex(0xFFFFFF)
        } else {
            Color::hex(0x000000)
        };
        ink.alpha(if self.dark { 0.09 } else { 0.07 })
    }

    /// 浮起主编辑卡片与胶囊活页标签外沿的轮廓色；优先使用主题显式声明的 `card_border`。
    pub(crate) fn floating_card_border(&self) -> Color {
        if let Some(explicit) = self.card_border_color {
            return explicit;
        }
        let ink = if self.dark {
            Color::hex(0xFFFFFF)
        } else {
            Color::hex(0x000000)
        };
        ink.alpha(if self.dark { 0.085 } else { 0.058 })
    }

    /// 写作状态微胶囊的高斯柔影颜色。
    pub(crate) fn floating_pill_shadow(&self, alpha: f32) -> Color {
        Color::hex(0x000000).alpha((if self.dark { 0.18 } else { 0.032 }) * alpha)
    }

    /// 写作状态微胶囊的外沿 `1 px` 描边颜色。
    pub(crate) fn floating_pill_border(&self) -> Color {
        let ink = if self.dark {
            Color::hex(0xFFFFFF)
        } else {
            Color::hex(0x000000)
        };
        ink.alpha(if self.dark { 0.085 } else { 0.062 })
    }

    /// 顶栏、侧栏工具条与文档操作区静息状态下的克制中性图标色（悬停或激活时抬升为 `self.text`）。
    pub(crate) fn chrome_icon(&self) -> Color {
        let ink = if self.dark {
            Color::hex(0xFFFFFF)
        } else {
            Color::hex(0x000000)
        };
        ink.alpha(if self.dark { 0.50 } else { 0.46 })
    }
}

/// 徽章文字最多占用的显示列数（显示列）。
///
/// 徽章宽 20 逻辑像素，默认字号下两个半角字符两侧各留约 3 逻辑像素；全角字符占两列，
/// 因此只显示一个。
const BADGE_CELLS: usize = 2;

/// 项目徽章：项目名开头的字母或数字，以及最近列表为该目录选定的颜色。
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectBadge {
    /// 徽章上显示的字符（字母转为大写），不超过 [`BADGE_CELLS`] 个显示列；项目名中没有字母或
    /// 数字时为「W」。
    pub initials: String,
    /// 徽章底色。
    pub background: Color,
    /// 徽章文字颜色。
    pub text: Color,
}

impl Palette {
    /// 返回名为 `name`、颜色序号为 `color`（`State::badge_color`）的项目徽章。
    ///
    /// 颜色序号对 `BADGE_COLORS` 取余后选色。徽章文字从项目名的字母和数字中依次选取，
    /// 至下一个字符超出 [`BADGE_CELLS`] 为止：半角字符取两个，全角字符取一个。
    pub fn project_badge(&self, name: &str, color: usize) -> ProjectBadge {
        let mut cells = 0;
        let initials: String = name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_uppercase)
            .take_while(|&c| {
                cells += text::char_cells(c, 0, 1);
                cells <= BADGE_CELLS
            })
            .collect();
        let (background, text) = self.badges[color % BADGE_COLORS];

        ProjectBadge {
            initials: if initials.is_empty() {
                "W".to_owned()
            } else {
                initials
            },
            background,
            text,
        }
    }

    /// 返回语法标记 `kind` 对应的颜色。
    pub fn token(&self, kind: TokenKind) -> Color {
        self.token_style(kind).0
    }

    /// 返回语法标记 `kind` 对应的颜色和粗斜体样式。
    pub fn token_style(&self, kind: TokenKind) -> (Color, plinth_render::Faux) {
        use plinth_theme::SyntaxField;
        let field = match kind {
            TokenKind::Text => SyntaxField::Text,
            TokenKind::Keyword => SyntaxField::Keyword,
            TokenKind::Builtin => SyntaxField::Builtin,
            TokenKind::Type => SyntaxField::Type,
            TokenKind::String => SyntaxField::String,
            TokenKind::Escape => SyntaxField::Escape,
            TokenKind::Number => SyntaxField::Number,
            TokenKind::Comment => SyntaxField::Comment,
            TokenKind::Function => SyntaxField::Function,
            TokenKind::Decorator => SyntaxField::Decorator,
            TokenKind::Property => SyntaxField::Property,
            TokenKind::Variable => SyntaxField::Variable,
            TokenKind::Tag => SyntaxField::Tag,
            TokenKind::Attribute => SyntaxField::Attribute,
            TokenKind::Heading => SyntaxField::Heading,
            TokenKind::Emphasis => SyntaxField::Emphasis,
            TokenKind::Strong => SyntaxField::Strong,
            TokenKind::Link => SyntaxField::Link,
            TokenKind::Inserted => SyntaxField::Inserted,
            TokenKind::Deleted => SyntaxField::Deleted,
            TokenKind::Warning => SyntaxField::Warning,
        };
        let ov = self.syntax_overrides.entries[field as usize];
        (
            field.color(&self.base, &self.syntax_overrides),
            plinth_render::Faux {
                bold: ov.bold,
                italic: ov.italic,
                weight: None,
            },
        )
    }

    /// 返回文件类型图标：纸面上的记号表示大类，颜色表示语言；浅色配色使用较深的颜色。
    pub fn file_icon(&self, name: &str) -> (FileGlyph, Color) {
        let (glyph, [dark, light]) = file_kind(name);
        (glyph, Color::hex(if self.dark { dark } else { light }))
    }
}

// 字号与行高（逻辑像素，下同）。上方的常量是默认值；运行时以 `ViewFonts` 为准，
// 字号可以在配置中修改。
/// 界面字体的默认字号。
pub const UI_FONT: f32 = 13.0;
/// 界面次要文字的默认字号。
pub const UI_FONT_SMALL: f32 = 12.0;
/// 项目名首字母徽章的默认字号。
pub const INITIALS_FONT: f32 = 10.0;
/// 编辑区代码的默认字号。
///
/// 比界面字号小 1 像素：代码的行距由 [`LINE_HEIGHT_RATIO`] 决定，字号放小后一屏多出几行，
/// 代码也不显得拥挤。
pub const CODE_FONT: f32 = 12.0;

/// 行高与字号的比值：13 号字配 20 的行高。
///
/// 编辑区的行高按字号等比缩放，使字号变化后行距的比例不变；默认 12 号字的行高是 18。
pub const LINE_HEIGHT_RATIO: f32 = 20.0 / 13.0;

/// 运行期的字号和行高（逻辑像素）。
///
/// 界面上每处文字都用这里的值，不直接使用上方的默认常量。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewFonts {
    /// 界面字体（文件树、标签、状态栏）。
    pub ui: f32,
    /// 界面的次要文字（路径、说明、快捷键提示）。
    pub ui_small: f32,
    /// 项目名首字母徽章。
    pub initials: f32,
    /// 编辑区代码。
    pub code: f32,
    /// 编辑区行高；行号与坐标的换算以该值为准。
    pub line_height: f32,
    /// 终端的字号。
    pub terminal: f32,
    /// 终端的行高，算法与编辑区行高相同。
    pub terminal_line_height: f32,
}

impl ViewFonts {
    /// 按编辑区字号 `code`、界面字号 `ui` 和终端字号 `terminal` 算出整套度量。
    ///
    /// 行高取整到整像素：否则基线会落在半像素位置，相邻两行字形的浓淡不一致。
    ///
    /// 次要文字和徽章与界面字号保持固定的差值（与默认值相同），下限分别为 8 像素和 7 像素。
    /// 不按比例缩放：界面字号为 14 时按比例算出 12.92，字形落不到整像素上，笔画发虚，
    /// 看起来和其他文字粗细不一。
    pub fn new(code: f32, ui: f32, terminal: f32) -> ViewFonts {
        let line_height = |size: f32| (size * LINE_HEIGHT_RATIO).round().max(8.0);
        ViewFonts {
            ui,
            ui_small: (ui - (UI_FONT - UI_FONT_SMALL)).max(8.0),
            initials: (ui - (UI_FONT - INITIALS_FONT)).max(7.0),
            code,
            line_height: line_height(code),
            terminal,
            terminal_line_height: line_height(terminal),
        }
    }

    /// 按 `config` 中的字号算出整套度量，未设置的用默认字号。
    ///
    /// 终端字号与编辑区字号互不影响：终端未设置时用编辑区的默认字号 [`CODE_FONT`]，不随编辑区
    /// 字号变化。
    pub fn of(config: &plinth_config::Config) -> ViewFonts {
        Self::with_ui_default(config, UI_FONT)
    }

    /// 主题提供界面默认字号。用户设置优先，窗口缩放另行处理。
    pub(crate) fn for_variant(
        config: &plinth_config::Config,
        variant: &plinth_theme::ThemeVariant,
    ) -> Self {
        let size = variant
            .declared_styles
            .as_ref()
            .and_then(|s| s.ui_size)
            .map_or(UI_FONT, |size| f32::from(size.value));
        Self::with_ui_default(config, size)
    }

    fn with_ui_default(config: &plinth_config::Config, ui: f32) -> Self {
        Self::new(
            config.editor_size.unwrap_or(CODE_FONT),
            config.ui_size.unwrap_or(ui),
            config.terminal_size.unwrap_or(CODE_FONT),
        )
    }
}

impl Default for ViewFonts {
    fn default() -> Self {
        ViewFonts::new(CODE_FONT, UI_FONT, CODE_FONT)
    }
}

// 区域尺寸（逻辑像素）：按三档字号下的界面比例调参得出。
/// 顶栏高度：红绿灯、侧栏开关和标签都在这一行。
pub const TOP_BAR: f32 = 40.0;
/// 窗口边缘到侧栏、编辑区的留白；采用贴边紧凑线框布局。
pub const ISLAND_MARGIN: f32 = 0.0;
/// 贴边模式下编辑区与终端面板之间的 `1 px` 分隔缝。
pub const TERMINAL_GAP: f32 = 1.0;
/// 顶栏下边缘的纵坐标：卡片上方的留白加顶栏高度。
pub const TOP_BAR_END: f32 = ISLAND_MARGIN + TOP_BAR;
/// 外置标签栏模式（连体 / 胶囊）下顶栏下边缘的纵坐标：紧凑收敛至 `36 px`。
pub const OUTER_TAB_BAR_END: f32 = 36.0;
/// 连体标签贴住卡片上沿，顶部空隙不计入标签的可见高度。
pub const JOINED_TAB_INSET: f32 = 4.0;
/// 书签底边的反圆角。平铺时两侧都要留出完整的弧线。
pub(crate) const TAB_FLARE_RADIUS: f32 = 7.0;
/// 侧栏开关按钮宽度：与单行按钮同宽（`28 × 28 px`）。
pub const SIDEBAR_TRIGGER_W: f32 = BUTTON;
/// 写作顶栏中侧栏开关与标签栏之间的间距，随开关一起展开。
pub const SIDEBAR_TRIGGER_GAP: f32 = 6.0;
/// 状态栏高度（为写作模式右下角悬浮微胶囊保留上下呼吸留白）。
pub const STATUS_HEIGHT: f32 = 28.0;
/// 侧栏第二行（项目、分支和当前视图的工具）的高度。
pub const SIDEBAR_HEADER: f32 = 32.0;
/// 侧栏里上下相邻两块（第二行的按钮、输入框、「提交」按钮）之间看得见的间距，各个视图统一。
pub const SIDEBAR_GAP: f32 = 8.0;
/// 第二行下面第一块的纵向偏移（相对第二行下沿）：第二行里的按钮都是 `BUTTON_SMALL` 高、上下
/// 居中，下面已经留了 4，再加 4 正好是 `SIDEBAR_GAP`。
pub const SIDEBAR_FIRST: f32 = SIDEBAR_GAP - (SIDEBAR_HEADER - BUTTON_SMALL) / 2.0;
/// 输入框、按钮到下方列表的间距：列表行自带上下留白（24 高的行里内容约 16），
/// 因此只留一半，视觉上与 `SIDEBAR_GAP` 相等。
///
/// 文件树紧接在第二行下方，间距也是该值。
pub const SIDEBAR_LIST_GAP: f32 = SIDEBAR_GAP / 2.0;
/// 侧栏的默认宽度。
pub const DEFAULT_PANEL_WIDTH: f32 = 260.0;
/// 写作工作区首次打开和双击分隔条时使用的宽度。
pub const DEFAULT_WRITING_PANEL_WIDTH: f32 = 230.0;
/// 侧栏拖拽和恢复已保存宽度时的下限，给工作区名称、搜索和新建按钮留出空间。
pub const MIN_PANEL_WIDTH: f32 = 180.0;
/// 窗口宽度窄于该阈值时自动收起停靠侧栏，并在写作工作区中将侧栏按钮切换为浮动圆角 Sheet 模式。
pub const SIDEBAR_AUTO_HIDE_WIDTH: f32 = 720.0;
/// 右侧边栏拖拽和恢复已保存宽度时的下限。
pub const MIN_RIGHT_PANEL_WIDTH: f32 = 220.0;
/// 右侧边栏的默认宽度。
pub const DEFAULT_RIGHT_PANEL_WIDTH: f32 = 264.0;
/// 右侧边栏宽度上限。
pub const MAX_RIGHT_PANEL_WIDTH: f32 = 560.0;
/// 窗口宽度窄于该阈值时优先自动收起右侧停靠边栏，并在写作工作区中转为浮动圆角 Sheet 模式。
pub const RIGHT_SIDEBAR_AUTO_HIDE_WIDTH: f32 = 900.0;
/// 专注模式中光标所在段落以外的内容的不透明度：文字仍能看清，又明显淡于正在写的段落。
pub const FOCUS_DIM: f32 = 0.35;
/// 文件树一行的高度。
pub const TREE_ROW: f32 = 24.0;
/// 文件树每一级缩进的宽度。
pub const TREE_INDENT: f32 = 16.0;
/// 标签的高度（编辑区和终端面板的标签同高），与侧栏「文件 / 搜索 / 提交」分段控件的底槽
/// 同高（每段 22，上下各留 2）。
pub const TAB_HEIGHT: f32 = 26.0;
/// 标签之间的间距。
pub const TAB_GAP: f32 = 4.0;
/// 第一个文件标签离标签栏左边的距离（逻辑像素），与标签上下的留白相同。
pub const TAB_INSET: f32 = (TOP_BAR - TAB_HEIGHT) / 2.0;
/// 标签的最大宽度。
///
/// 标签宽度贴合文件名，文件名更长时截短；所有标签放不下时横向滚动。
pub const TAB_WIDTH_MAX: f32 = 180.0;
/// 标签的最小宽度：文件名很短时也不窄于该宽度，留出足够的点击范围。
pub const TAB_WIDTH_MIN: f32 = 80.0;
/// 查找条、跳转条（单行）的高度。
pub const BAR_HEIGHT: f32 = 36.0;

// 按钮尺寸：只有 `BUTTON`、`BUTTON_SMALL` 和 `TOGGLE_W`（宽度）三种，圆角均为 `RADIUS_ROW`。
/// 顶栏上的按钮（侧栏开关、「文件 / 搜索」、新建标签）和设置卡片的关闭按钮。
pub const BUTTON: f32 = 28.0;
/// 工具栏、查找条、列表行上的图标按钮。
pub const BUTTON_SMALL: f32 = 24.0;
/// 查找选项开关（Aa、ab、.*）和「过滤」按钮的宽度；图标有两个字符宽，因此比 `BUTTON_SMALL` 宽，
/// 高度与 `BUTTON_SMALL` 相同。
pub const TOGGLE_W: f32 = 26.0;
/// 并排的按钮之间的间距。
pub const BUTTON_GAP: f32 = 2.0;
/// 预览缩放组与独立按钮之间的间距。
pub const VIEWER_GAP: f32 = 6.0;

// 圆角半径（逻辑像素）
/// 列表行和按钮的圆角半径。
pub const RADIUS_ROW: f32 = 6.0;
/// 标签的圆角半径，与侧栏分段控件的底槽相同。
pub const RADIUS_TAB: f32 = RADIUS_ROW + 2.0;
/// 菜单、悬停提示、改动卡片这类贴着内容弹出的小浮层的圆角半径。
pub const RADIUS_POPUP: f32 = RADIUS_ROW + 2.0;
/// 查找条、跳转条、右上角的提醒这类浮动单行条的圆角半径。
pub const RADIUS_BAR: f32 = 10.0;
/// 设置等较大的浮动卡片的圆角半径（逻辑像素）。
pub const RADIUS_CARD: f32 = 12.0;
/// 侧栏、编辑区两张卡片的圆角半径。
pub const RADIUS_ISLAND: f32 = 10.0;
/// 写作工作区浮起编辑卡片与窗口边缘之间的留白（逻辑像素）。
pub const CARD_MARGIN: f32 = 8.0;
/// 文本选区的圆角半径。
pub const RADIUS_SELECTION: f32 = 4.0;

// 编辑区内部
/// 行号栏左右两侧的留白（逻辑像素）。
pub const GUTTER_PADDING: f32 = 18.0;
/// 文本区左侧的留白（逻辑像素）。
pub const TEXT_PAD: f32 = 8.0;
/// 仅在有内容经过固定边缘时绘制。滚动复用的安全区域必须避开这段渐变。
pub(crate) const SCROLL_VEIL: f32 = 14.0;

/// 滚动条可点击、可拖动区域的宽度（逻辑像素），从区域的右边缘（水平滚动条为下边缘）向内计算。
pub const SCROLLBAR_HIT: f32 = 12.0;
/// 缩略图中一行的高度（逻辑像素）。
pub const MINIMAP_ROW: f32 = 2.0;
/// 滚动条滑块的活动范围在轨道两端各让出的距离（逻辑像素）：滑块贴着卡片的边，到头时不能
/// 伸出卡片的圆角（圆角半径 10，离边 1 像素处要往里收约 6 像素）。
pub const SCROLLBAR_END: f32 = 6.0;
/// 滚动条滑块的粗细（逻辑像素）。
pub const SCROLLBAR_THUMB: f32 = 6.0;
/// 悬停或拖动滚动条时滑块向内加宽后的粗细（逻辑像素），仍在 `SCROLLBAR_HIT` 热区内。
pub const SCROLLBAR_THUMB_ACTIVE: f32 = 9.0;
/// 滑块离卡片边缘的距离（逻辑像素）：紧贴着卡片的右边（水平滚动条是下边），只留一线。
pub const SCROLLBAR_INSET: f32 = 1.0;
/// 鼠标悬停在按钮上多久后显示提示（毫秒）。
///
/// 指针停留约 0.4 s 后出现，扫过按钮时不弹出。
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(400);
/// 提示已显示后离开按钮时保留「热切换」状态的宽限时长（毫秒）。
///
/// 在此窗口内滑过相邻按钮之间的空隙或移动到另一枚带提示的按钮时，无需重新等待 [`TOOLTIP_DELAY`]。
pub const TOOLTIP_WARM_WINDOW: Duration = Duration::from_millis(350);
/// 悬停提示的最大宽度（逻辑像素，含内边距）。
///
/// 较长的路径和说明在此宽度内折行，提示保持易读的行长，也不会横跨整个窗口；窗口更窄时以窗口
/// 宽度为准。
pub const TOOLTIP_MAX_WIDTH: f32 = 700.0;

// 设置浮层（⌘,）的尺寸（逻辑像素），取自调参，按各页内容在默认字号下无滚动条放下校准。浮层
// 分左右两栏：左侧是分类栏，
// 右侧是一页，分几组，每行一项：名称在左，控件靠右。
/// 设置卡片的宽度；换页时不变，窗口放不下时缩小，内容滚动。
pub const SETTINGS_W: f32 = 720.0;
/// 设置卡片的高度；换页时不变，窗口放不下时缩小，内容滚动。
pub const SETTINGS_H: f32 = 520.0;
/// 独立设置窗口的默认宽度。
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
pub const SETTINGS_WINDOW_W: f32 = 720.0;
/// 独立设置窗口的默认高度。
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
pub const SETTINGS_WINDOW_H: f32 = 750.0;
/// 设置卡片与窗口四周至少保留的距离。
pub const SETTINGS_MARGIN: f32 = 32.0;
/// 左侧分类栏的宽度。
pub const SETTINGS_NAV_W: f32 = 180.0;
/// 分类栏中每一项的高度。
pub const SETTINGS_NAV_ROW: f32 = 28.0;
/// 右侧顶部标题行（「外观」「通用」等大标题和关闭按钮）的高度。
pub const SETTINGS_HEADER: f32 = 50.0;
/// 组与右栏左右边缘的距离；行内的名称和控件再向内缩进 `SETTINGS_INSET`。
pub const SETTINGS_PAD: f32 = 24.0;
/// 行内名称和控件相对组边缘的内缩距离。
pub const SETTINGS_INSET: f32 = 16.0;
/// 两组之间的间距。
pub const SETTINGS_GROUP_GAP: f32 = 28.0;
/// 最后一组下方的留白。
pub const SETTINGS_BOTTOM: f32 = 24.0;
/// 一行的高度（名称下方没有说明文字时）。
pub const SETTINGS_ROW: f32 = 46.0;
/// 名称下方还有一行说明文字时的行高。
pub const SETTINGS_ROW_TALL: f32 = 62.0;
/// 文字、图标类控件（菜单的值、字体名、数值步进、版本号）的底色在可见内容右侧留出的边距。
///
/// 可见内容的右缘与组内分隔线的右端对齐，开关、分段控件、按钮这类有底色的控件右缘也对齐到
/// 该处；悬停底色因此比可见内容向右多出这段边距。
pub const SETTINGS_GLYPH_PAD: f32 = 8.0;
/// 说明文字折成多行时，每多一行增加的行高：说明文字的行距。
pub const SETTINGS_DESC_LINE: f32 = 18.0;
/// 说明文字最多折成的行数；更窄时最后一行在末尾截短。
pub const SETTINGS_DESC_LINES: usize = 3;

/// 设置页卡片圆角半径（逻辑像素），统一普通分组、Sync、Keys 与扩展卡片。
pub const SETTINGS_CARD_RADIUS: f32 = 10.0;
/// 组上方标题行的高度（含与组之间的间距）。
pub const SETTINGS_TITLE: f32 = 28.0;
/// 控件的高度。
pub const SETTINGS_CONTROL_H: f32 = 28.0;
/// 下拉菜单触发器文字左侧的内边距。
pub const SETTINGS_POPUP_INSET: f32 = 10.0;
/// 下拉菜单触发器为箭头和文字到箭头的间距预留的宽度。
pub const SETTINGS_POPUP_ARROW_W: f32 = 16.0;
/// 设置行右侧的文本输入框和链接控件的宽度。
pub const SETTINGS_FIELD_W: f32 = 192.0;
/// 设置行右侧按钮的最小宽度（按文字自适应加宽）。
pub const SETTINGS_BUTTON_MIN_W: f32 = 68.0;
/// 设置行右侧按钮（「检查更新」）的默认宽度。
pub const SETTINGS_BUTTON_W: f32 = 96.0;
/// 加减控件中单个按钮的宽度。
pub const SETTINGS_STEP_W: f32 = 28.0;
/// 加减控件中数值区域的宽度。
pub const SETTINGS_VALUE_W: f32 = 64.0;
/// 开关的宽度。
pub const SETTINGS_SWITCH_W: f32 = 34.0;
/// 开关的高度。
pub const SETTINGS_SWITCH_H: f32 = 20.0;
/// 分段控件每一段的最小宽度（逻辑像素）。
pub const SETTINGS_SEGMENT_MIN_W: f32 = 44.0;
/// 分段控件每一段的水平内边距（逻辑像素）。
pub const SETTINGS_SEGMENT_PAD_X: f32 = 10.0;

// 对话框尺寸，单位为逻辑像素。
/// 提醒卡片的宽度上限，窗口较窄时随可用空间缩小。
pub const DIALOG_W: f32 = 460.0;
/// 表单中标签和输入控件共用的行高。
pub const DIALOG_FIELD_H: f32 = 24.0;
/// 标签列与输入控件之间的水平间距。
pub const DIALOG_LABEL_GAP: f32 = 12.0;
/// 输入区域左右两侧的内边距。
pub const DIALOG_FIELD_INSET: f32 = 10.0;
/// 相邻表单行之间的垂直间距。
pub const DIALOG_GAP: f32 = 10.0;
/// 对话框底部按钮的默认宽度。
pub const DIALOG_BUTTON_W: f32 = 72.0;

/// 「快捷键」页标题行中搜索框的宽度（逻辑像素）。
pub const KEYS_SEARCH_W: f32 = 220.0;
/// 搜索框右端「录制按键」按钮的边长（逻辑像素）：上下各离搜索框边缘 3。
pub const KEYS_RECORD: f32 = SETTINGS_CONTROL_H - 6.0;
/// 「快捷键」页列表一行的高度（逻辑像素），与普通设置行对齐。
pub const KEYS_ROW: f32 = SETTINGS_ROW;
/// 「快捷键」页右侧等宽快捷键胶囊的宽度（逻辑像素）。
pub const KEYS_CAPSULE_W: f32 = 148.0;
/// 「快捷键」页右侧等宽快捷键胶囊的高度（逻辑像素）。
pub const KEYS_CAPSULE_H: f32 = SETTINGS_CONTROL_H;
/// 「快捷键」页右侧等宽快捷键胶囊的圆角半径（逻辑像素）。
pub const KEYS_CAPSULE_RADIUS: f32 = 7.0;
/// 「快捷键」页修改快捷键时按钮与胶囊高度（逻辑像素）。
pub const KEYS_FIELD_H: f32 = 26.0;
/// 「快捷键」页存在冲突或纯打字键警告时展开后的行高（逻辑像素）。
pub const KEYS_EDIT_H: f32 = KEYS_ROW + 38.0;

/// 快速打开面板的宽度（逻辑像素）；列表中要放下「路径 + 文件名」，比查找条宽。
pub const PICKER_WIDTH: f32 = 620.0;

/// 红绿灯第一个按钮距窗口左边缘的距离（逻辑像素）：紧凑贴近窗口左上角。
pub const TRAFFIC_LIGHT_LEFT: f32 = ISLAND_MARGIN + 12.0;
/// 红绿灯相邻按钮之间的紧凑中心步距（逻辑像素）。
pub const TRAFFIC_LIGHT_SPACING: f32 = 20.0;
/// 红绿灯右端（最后一个按钮的右边缘）距窗口左边缘的距离（逻辑像素）的默认值：按钮边长 14、
/// 步距 20，即 `TRAFFIC_LIGHT_LEFT + TRAFFIC_LIGHT_SPACING × 2 + 14`。
///
/// 窗口创建后按系统实际摆放的位置更新（[`crate::layout::set_traffic_lights_end`]）。非 macOS
/// 没有红绿灯，为 0。
pub const TRAFFIC_LIGHTS_END: f32 = if cfg!(any(target_os = "macos", target_arch = "wasm32")) {
    TRAFFIC_LIGHT_LEFT + TRAFFIC_LIGHT_SPACING * 2.0 + 14.0
} else {
    0.0
};
/// 红绿灯与右侧第一个图标之间的距离（逻辑像素，按两者可见的边缘计算）。
pub const LIGHTS_GAP: f32 = 12.0;
