//! 外观页「主题工作室」二级页面状态机、Token 读写作与颜色选择器状态。

pub(crate) mod actions;
pub(crate) mod meta;

use std::sync::Arc;

use plinth_i18n::t;
use plinth_theme::{
    CHROME_KEYS, Rgba, SYNTAX_KEYS, StylePresetId, ThemeDimension, ThemeDraft, ThemeLocks,
    format_color, parse_color_literal,
};

use crate::field::{Direction, TextField};
use crate::layout::Setting;

/// 主题工作室顶部分页标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeStudioTab {
    #[default]
    Recipes,
    Interface,
    Colors,
    Typography,
    Elements,
    Source,
}

impl ThemeStudioTab {
    /// 全部 6 个分页，顺序与顶部分段条一致。
    pub const ALL: [Self; 6] = [
        Self::Recipes,
        Self::Interface,
        Self::Colors,
        Self::Typography,
        Self::Elements,
        Self::Source,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Recipes => 0,
            Self::Interface => 1,
            Self::Colors => 2,
            Self::Typography => 3,
            Self::Elements => 4,
            Self::Source => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Recipes => t!("settings-studio-tab-recipes"),
            Self::Interface => t!("settings-studio-tab-interface"),
            Self::Colors => t!("settings-studio-tab-colors"),
            Self::Typography => t!("settings-studio-tab-typography"),
            Self::Elements => t!("settings-studio-tab-elements"),
            Self::Source => t!("settings-studio-tab-source"),
        }
    }
}

/// 可折叠的高级 Token 分组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeStudioSection {
    UiFrame,
    UiControls,
    UiEditor,
    Syntax,
    Alerts,
    Ansi,
}

/// 主题工作室中所有支持内联文本/色值编辑的字段键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeStudioField {
    MetaName,
    MetaId,
    MetaAuthor,
    MetaDesc,
    PaletteFrame,
    PaletteCard,
    PalettePopup,
    PaletteText,
    PaletteTextMuted,
    PaletteTextDim,
    BackdropStop(usize),
    PaletteAccent,
    PaletteAccentFill,
    PaletteSelection,
    PaletteError,
    PaletteWarning,
    PaletteGutterNormal,
    PaletteGutterCurrent,
    PaletteGitModified,
    PaletteGitAdded,
    PaletteGitDeleted,
    PaletteGitConflict,
    Chrome(usize),
    Syntax(usize),
    Alert(usize),
    Ansi(usize),
    FontSlot(usize),
    HeadingsColor,
    HeadingColor(usize),
    HeadingRuleColor(usize),
    QuoteColor,
    QuoteBarColor,
    QuoteBg,
    InlineCodeColor,
    InlineCodeBg,
    InlineCodeBorder,
    CodeBg,
    CodeBorder,
    TableHeaderBg,
    TableHeaderColor,
    TableStripeBg,
    TableBorder,
    TableLine,
    ListColor,
    HrColor,
    LinkColor,
    WikilinkColor,
    WikilinkBg,
    WikilinkBorder,
    WikilinkHoverBg,
    StrongColor,
    EmColor,
    MarkBg,
    MarkColor,
}

impl ThemeStudioField {
    /// 该字段是否代表一个可通过拾色器调节的颜色值。
    pub const fn is_color(self) -> bool {
        !matches!(
            self,
            Self::MetaName | Self::MetaId | Self::MetaAuthor | Self::MetaDesc | Self::FontSlot(_)
        )
    }
}

/// 主题工作室中支持步进器 (`-`/`+`) 调节的数值项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeStudioMetric {
    FontSize,
    LineHeight,
    ParagraphGap,
    LetterSpacing,
    ContentWidth,
    HeadingsWeight,
    HeadingsLineHeight,
    HeadingsMarginTop,
    HeadingsMarginBottom,
    HeadingScale(usize),
    HeadingWeight(usize),
    HeadingLineHeight(usize),
    HeadingMarginTop(usize),
    HeadingMarginBottom(usize),
    QuoteBarWidth,
    QuoteIndent,
    QuoteRadius,
    InlineCodeScale,
    InlineCodeRadius,
    CodeScale,
    CodeLineHeight,
    CodeRadius,
    TableScale,
    TableRadius,
    ListIndent,
    ListGap,
    HrHeight,
    HrMargin,
    WikilinkRadius,
    StrongWeight,
}

/// 主题工作室中支持循环切换的枚举项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeStudioChoice {
    TintedTab,
    HeadingsAlign,
    HeadingAlign(usize),
    HeadingRule(usize),
    QuoteStyle,
    CodeStyle,
    TableStyle,
    ListBullet,
    LinkUnderline,
    WikilinkStyle,
    EmStyle,
}

/// 拾色器中支持拖动的颜色通道维度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioColorChannel {
    /// 二维饱和度/明度色域面 (`S × V`)。
    Sv,
    /// 色相条 (`0°..360°`)。
    Hue,
    /// 透明度滑条 (`0.0..1.0`)。
    Alpha,
}

/// 悬浮拾色器弹窗状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorPickerState {
    pub field: ThemeStudioField,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub a: f32,
}

/// 主题工作室二级页面内的交互控件标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeStudioPart {
    Tab(ThemeStudioTab),
    Shuffle,
    Save,
    Reset,
    SetPolarity(bool),
    OpenInEditor,
    ToggleLock(ThemeDimension),
    RerollLayer(ThemeDimension),
    BuiltinPreset(usize),
    StylePreset(StylePresetId),
    ToggleSection(ThemeStudioSection),
    SelectHeading(usize),
    SwatchToggle(ThemeStudioField),
    FieldEdit(ThemeStudioField),
    FieldReset(ThemeStudioField),
    PickerSv,
    PickerHue,
    PickerAlpha,
    PickerSemantic(usize),
    PickerSwatch(usize),
    PickerClose,
    PickerBody,
    MetricStep(ThemeStudioMetric, i8),
    ChoiceCycle(ThemeStudioChoice),
    FontOpen(usize),
    SourceEditor,
    SourceApply,
    SourceSync,
}

/// 「主题工作室」二级页面状态。
#[derive(Debug)]
pub struct ThemeStudioState {
    pub draft: ThemeDraft,
    pub baseline: ThemeDraft,
    pub tab: ThemeStudioTab,
    pub locks: ThemeLocks,
    pub seed: u64,
    pub selected_heading: usize,
    pub expand_ui_frame: bool,
    pub expand_ui_controls: bool,
    pub expand_ui_editor: bool,
    pub expand_syntax: bool,
    pub expand_alerts: bool,
    pub expand_ansi: bool,
    pub color_picker: Option<ColorPickerState>,
    pub editing: Option<(ThemeStudioField, TextField)>,
    pub field_error: Option<String>,
    /// 从内置主题打开的源码页只创建新副本，不更新任何已安装的包。
    pub source_copy: bool,
    pub source_editor: TextField,
    pub source_dirty: bool,
    pub source_error: Option<String>,
    pub preview_theme: Option<Arc<plinth_theme::Theme>>,
    pub diagnostics_errors: Vec<String>,
    pub diagnostics_warnings: Vec<String>,
    pub return_scroll: f32,
    pub return_selected: Option<Setting>,
}

impl ThemeStudioState {
    pub fn new(
        draft: ThemeDraft,
        seed: u64,
        return_scroll: f32,
        return_selected: Option<Setting>,
    ) -> Self {
        let toml = draft.to_toml();
        let baseline = draft.clone();
        let mut source_editor = TextField::with_text(&toml, true);
        source_editor.move_to_edge(Direction::Backward, false);
        Self {
            draft,
            baseline,
            tab: ThemeStudioTab::Recipes,
            locks: ThemeLocks::default(),
            seed,
            selected_heading: 0,
            expand_ui_frame: true,
            expand_ui_controls: true,
            expand_ui_editor: false,
            expand_syntax: true,
            expand_alerts: false,
            expand_ansi: false,
            color_picker: None,
            editing: None,
            field_error: None,
            source_copy: false,
            source_editor,
            source_dirty: false,
            source_error: None,
            preview_theme: None,
            diagnostics_errors: Vec::new(),
            diagnostics_warnings: Vec::new(),
            return_scroll,
            return_selected,
        }
    }

    pub fn is_section_expanded(&self, section: ThemeStudioSection) -> bool {
        match section {
            ThemeStudioSection::UiFrame => self.expand_ui_frame,
            ThemeStudioSection::UiControls => self.expand_ui_controls,
            ThemeStudioSection::UiEditor => self.expand_ui_editor,
            ThemeStudioSection::Syntax => self.expand_syntax,
            ThemeStudioSection::Alerts => self.expand_alerts,
            ThemeStudioSection::Ansi => self.expand_ansi,
        }
    }

    pub fn toggle_section(&mut self, section: ThemeStudioSection) {
        match section {
            ThemeStudioSection::UiFrame => self.expand_ui_frame = !self.expand_ui_frame,
            ThemeStudioSection::UiControls => self.expand_ui_controls = !self.expand_ui_controls,
            ThemeStudioSection::UiEditor => self.expand_ui_editor = !self.expand_ui_editor,
            ThemeStudioSection::Syntax => self.expand_syntax = !self.expand_syntax,
            ThemeStudioSection::Alerts => self.expand_alerts = !self.expand_alerts,
            ThemeStudioSection::Ansi => self.expand_ansi = !self.expand_ansi,
        }
    }

    /// 刷新 `theme.toml` 编辑器文本并将光标归位到文档开头，避免自动全选或滚到底部。
    pub fn set_source_toml(&mut self, toml: &str) {
        if self.source_editor.text() == toml {
            self.source_editor.move_to_edge(Direction::Backward, false);
            return;
        }
        let mut editor = TextField::with_text(toml, true);
        editor.move_to_edge(Direction::Backward, false);
        self.source_editor = editor;
    }

    /// 读取字段当前显式存储的字符串值（若为派生默认值则返回 `None`）。
    pub fn field_raw(&self, field: ThemeStudioField) -> Option<String> {
        let d = &self.draft;
        match field {
            ThemeStudioField::MetaName => Some(d.name.clone()),
            ThemeStudioField::MetaId => Some(d.id.clone()),
            ThemeStudioField::MetaAuthor => d.author.clone(),
            ThemeStudioField::MetaDesc => d.description.clone(),
            ThemeStudioField::PaletteFrame => Some(d.frame.clone()),
            ThemeStudioField::PaletteCard => Some(d.card.clone()),
            ThemeStudioField::PalettePopup => d.popup.clone(),
            ThemeStudioField::PaletteText => Some(d.text.clone()),
            ThemeStudioField::PaletteTextMuted => Some(d.text_muted.clone()),
            ThemeStudioField::PaletteTextDim => d.text_dim.clone(),
            ThemeStudioField::BackdropStop(i) => d
                .backdrop
                .and_then(|bg| {
                    if i == bg.stops.len() {
                        bg.glow
                    } else {
                        bg.stops.get(i).copied()
                    }
                })
                .map(format_color),
            ThemeStudioField::PaletteAccent => Some(d.accent.clone()),
            ThemeStudioField::PaletteAccentFill => d.accent_fill.clone(),
            ThemeStudioField::PaletteSelection => d.selection.clone(),
            ThemeStudioField::PaletteError => d.error.clone(),
            ThemeStudioField::PaletteWarning => d.warning.clone(),
            ThemeStudioField::PaletteGutterNormal => d.gutter.as_ref().map(|g| g[0].clone()),
            ThemeStudioField::PaletteGutterCurrent => d.gutter.as_ref().map(|g| g[1].clone()),
            ThemeStudioField::PaletteGitModified => d.git.as_ref().map(|g| g[0].clone()),
            ThemeStudioField::PaletteGitAdded => d.git.as_ref().map(|g| g[1].clone()),
            ThemeStudioField::PaletteGitDeleted => d.git.as_ref().map(|g| g[2].clone()),
            ThemeStudioField::PaletteGitConflict => d.git.as_ref().map(|g| g[3].clone()),
            ThemeStudioField::Chrome(i) => {
                CHROME_KEYS.get(i).and_then(|k| d.chrome.get(*k).cloned())
            }
            ThemeStudioField::Syntax(i) => {
                SYNTAX_KEYS.get(i).and_then(|k| d.syntax.get(*k).cloned())
            }
            ThemeStudioField::Alert(i) => d.alerts.get(i).and_then(Clone::clone),
            ThemeStudioField::Ansi(i) => d.ansi.as_ref().and_then(|a| a.get(i).cloned()),
            ThemeStudioField::FontSlot(i) => font_slot_list(d, i)
                .filter(|v| !v.is_empty())
                .map(|v| v.join(", ")),
            ThemeStudioField::HeadingsColor => d.headings_color.clone(),
            ThemeStudioField::HeadingColor(i) => d.headings.get(i).and_then(|h| h.color.clone()),
            ThemeStudioField::HeadingRuleColor(i) => {
                d.headings.get(i).and_then(|h| h.rule_color.clone())
            }
            ThemeStudioField::QuoteColor => d.blockquote.color.clone(),
            ThemeStudioField::QuoteBarColor => d.blockquote.bar_color.clone(),
            ThemeStudioField::QuoteBg => d.blockquote.bg.clone(),
            ThemeStudioField::InlineCodeColor => d.inline_code.color.clone(),
            ThemeStudioField::InlineCodeBg => d.inline_code.bg.clone(),
            ThemeStudioField::InlineCodeBorder => d.inline_code.border.clone(),
            ThemeStudioField::CodeBg => d.code_block.bg.clone(),
            ThemeStudioField::CodeBorder => d.code_block.border.clone(),
            ThemeStudioField::TableHeaderBg => d.table.header_bg.clone(),
            ThemeStudioField::TableHeaderColor => d.table.header_color.clone(),
            ThemeStudioField::TableStripeBg => d.table.stripe_bg.clone(),
            ThemeStudioField::TableBorder => d.table.border.clone(),
            ThemeStudioField::TableLine => d.table.line.clone(),
            ThemeStudioField::ListColor => d.list.color.clone(),
            ThemeStudioField::HrColor => d.hr.color.clone(),
            ThemeStudioField::LinkColor => d.link.color.clone(),
            ThemeStudioField::WikilinkColor => d.wikilink.color.clone(),
            ThemeStudioField::WikilinkBg => d.wikilink.bg.clone(),
            ThemeStudioField::WikilinkBorder => d.wikilink.border.clone(),
            ThemeStudioField::WikilinkHoverBg => d.wikilink.hover_bg.clone(),
            ThemeStudioField::StrongColor => d.strong.color.clone(),
            ThemeStudioField::EmColor => d.em.color.clone(),
            ThemeStudioField::MarkBg => d.mark.bg.clone(),
            ThemeStudioField::MarkColor => d.mark.color.clone(),
        }
    }

    /// 返回字段在界面中用于展示的兜底值（包括未显式覆写时的解析默认色）。
    pub fn field_effective(
        &self,
        field: ThemeStudioField,
        resolved: &plinth_theme::Theme,
    ) -> String {
        if let Some(raw) = self.field_raw(field) {
            return raw;
        }
        let Some(variant) = resolved.variant(self.draft.dark) else {
            return String::new();
        };
        let p = &variant.palette;
        let c = &variant.colors;
        match field {
            ThemeStudioField::PalettePopup => format_color(p.popup_bg),
            ThemeStudioField::PaletteTextDim => format_color(p.text_dim),
            ThemeStudioField::PaletteAccentFill => format_color(p.accent_fill),
            ThemeStudioField::PaletteSelection => format_color(p.selection),
            ThemeStudioField::PaletteError => format_color(p.error),
            ThemeStudioField::PaletteWarning => format_color(p.warning),
            ThemeStudioField::PaletteGutterNormal => format_color(p.gutter_text),
            ThemeStudioField::PaletteGutterCurrent => format_color(p.gutter_text_current),
            ThemeStudioField::PaletteGitModified => format_color(p.diff_modified.mark),
            ThemeStudioField::PaletteGitAdded => format_color(p.git_added),
            ThemeStudioField::PaletteGitDeleted => format_color(p.git_deleted),
            ThemeStudioField::PaletteGitConflict => format_color(p.git_conflict),
            ThemeStudioField::Chrome(i) => CHROME_KEYS
                .get(i)
                .map_or_else(String::new, |k| format_color(chrome_palette_color(p, k))),
            ThemeStudioField::Syntax(i) => SYNTAX_KEYS
                .get(i)
                .map_or_else(String::new, |k| format_color(syntax_palette_color(p, k))),
            ThemeStudioField::Alert(i) => c
                .alerts
                .get(i)
                .and_then(|opt| *opt)
                .map_or_else(String::new, format_color),
            ThemeStudioField::Ansi(i) => p
                .ansi
                .get(i)
                .map_or_else(String::new, |col| format_color(*col)),
            ThemeStudioField::QuoteColor => format_color(c.quote_text.unwrap_or(p.text_muted)),
            ThemeStudioField::QuoteBarColor => format_color(c.quote_bar.unwrap_or(p.border)),
            ThemeStudioField::QuoteBg => format_color(c.quote_bg.unwrap_or(p.group_bg)),
            ThemeStudioField::InlineCodeColor => format_color(c.inline_code_text.unwrap_or(p.text)),
            ThemeStudioField::InlineCodeBg => format_color(c.inline_code_bg.unwrap_or(p.group_bg)),
            ThemeStudioField::InlineCodeBorder => {
                format_color(c.inline_code_border.unwrap_or(p.border))
            }
            ThemeStudioField::CodeBg => format_color(c.code_bg.unwrap_or(p.group_bg)),
            ThemeStudioField::CodeBorder => format_color(c.code_border.unwrap_or(p.border)),
            ThemeStudioField::TableHeaderBg => format_color(c.table_head.unwrap_or(p.group_bg)),
            ThemeStudioField::TableHeaderColor => format_color(c.table_head_text.unwrap_or(p.text)),
            ThemeStudioField::TableStripeBg => format_color(c.table_stripe.unwrap_or(p.editor_bg)),
            ThemeStudioField::TableBorder => format_color(c.table_border.unwrap_or(p.border)),
            ThemeStudioField::TableLine => format_color(c.table_line.unwrap_or(p.separator)),
            ThemeStudioField::ListColor => format_color(c.list_marker.unwrap_or(p.accent)),
            ThemeStudioField::HrColor => format_color(c.hr.unwrap_or(p.border)),
            ThemeStudioField::LinkColor => format_color(c.link.unwrap_or(p.accent)),
            ThemeStudioField::WikilinkColor => format_color(c.wikilink.unwrap_or(p.text)),
            ThemeStudioField::WikilinkBg => {
                let default_bg = c.wikilink.map_or_else(
                    || p.text.alpha(if p.dark { 0.085 } else { 0.048 }),
                    |t| t.alpha(if p.dark { 0.13 } else { 0.07 }),
                );
                format_color(c.wikilink_bg.unwrap_or(default_bg))
            }
            ThemeStudioField::WikilinkBorder => {
                let default_bd = c.wikilink.map_or_else(
                    || p.text.alpha(if p.dark { 0.18 } else { 0.13 }),
                    |t| t.alpha(if p.dark { 0.30 } else { 0.22 }),
                );
                format_color(c.wikilink_border.unwrap_or(default_bd))
            }
            ThemeStudioField::WikilinkHoverBg => {
                let default_hv = c.wikilink.map_or_else(
                    || p.text.alpha(if p.dark { 0.14 } else { 0.09 }),
                    |t| t.alpha(if p.dark { 0.16 } else { 0.11 }),
                );
                format_color(c.wikilink_hover_bg.unwrap_or(default_hv))
            }
            ThemeStudioField::StrongColor => format_color(c.strong.unwrap_or(p.text)),
            ThemeStudioField::EmColor => format_color(c.em.unwrap_or(p.text)),
            ThemeStudioField::MarkBg => format_color(c.mark_bg.unwrap_or(p.accent.alpha(0.25))),
            ThemeStudioField::MarkColor => format_color(c.mark_text.unwrap_or(p.text)),
            ThemeStudioField::HeadingsColor => format_color(p.text),
            ThemeStudioField::HeadingColor(i) => {
                format_color(c.headings.get(i).and_then(|v| *v).unwrap_or(p.text))
            }
            ThemeStudioField::HeadingRuleColor(i) => {
                format_color(c.heading_rules.get(i).and_then(|v| *v).unwrap_or(p.border))
            }
            _ => String::new(),
        }
    }

    /// 若字段代表色值或 `$token`，尝试解析出对应的预览 `Rgba`。
    pub fn field_swatch(
        &self,
        field: ThemeStudioField,
        resolved: &plinth_theme::Theme,
    ) -> Option<Rgba> {
        if !field.is_color() {
            return None;
        }
        let val = self.field_effective(field, resolved);
        let variant = resolved.variant(self.draft.dark)?;
        let p = &variant.palette;
        Self::resolve_swatch(val.trim(), p)
    }

    fn resolve_swatch(value: &str, p: &plinth_theme::Palette) -> Option<Rgba> {
        match value {
            "" => None,
            "$frame" => Some(p.frame_bg),
            "$card" => Some(p.editor_bg),
            "$popup" => Some(p.popup_bg),
            "$text" => Some(p.text),
            "$text_muted" => Some(p.text_muted),
            "$text_dim" => Some(p.text_dim),
            "$accent" => Some(p.accent),
            "$accent_fill" => Some(p.accent_fill),
            "$border" => Some(p.border),
            other => parse_color_literal(other),
        }
    }

    pub(super) fn set_field_value(
        &mut self,
        field: ThemeStudioField,
        value: Option<String>,
        resolved: &plinth_theme::Theme,
    ) -> Result<(), String> {
        let trim_opt = value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        let d = &mut self.draft;
        let resolved_p = resolved.variant(d.dark).map(|v| v.palette);
        fn ensure_pair(opt: &mut Option<[String; 2]>, fallback: [String; 2]) -> &mut [String; 2] {
            opt.get_or_insert(fallback)
        }
        fn ensure_git(opt: &mut Option<[String; 4]>, fallback: [String; 4]) -> &mut [String; 4] {
            opt.get_or_insert(fallback)
        }

        match field {
            ThemeStudioField::MetaName => {
                let name = trim_opt.ok_or_else(|| t!("settings-studio-err-empty").to_owned())?;
                d.name = name;
            }
            ThemeStudioField::MetaId => {
                let id = trim_opt.ok_or_else(|| t!("settings-studio-err-empty").to_owned())?;
                if !plinth_theme::valid_id(&id) || !plinth_theme::installable_id(&id) {
                    return Err(t!("settings-studio-err-id").to_owned());
                }
                d.id = id;
            }
            ThemeStudioField::MetaAuthor => d.author = trim_opt,
            ThemeStudioField::MetaDesc => d.description = trim_opt,
            ThemeStudioField::PaletteFrame => {
                d.frame = trim_opt.ok_or_else(|| t!("settings-studio-err-empty").to_owned())?;
            }
            ThemeStudioField::PaletteCard => {
                d.card = trim_opt.ok_or_else(|| t!("settings-studio-err-empty").to_owned())?;
            }
            ThemeStudioField::PalettePopup => d.popup = trim_opt,
            ThemeStudioField::PaletteText => {
                d.text = trim_opt.ok_or_else(|| t!("settings-studio-err-empty").to_owned())?;
            }
            ThemeStudioField::PaletteTextMuted => {
                d.text_muted =
                    trim_opt.ok_or_else(|| t!("settings-studio-err-empty").to_owned())?;
            }
            ThemeStudioField::PaletteTextDim => d.text_dim = trim_opt,
            ThemeStudioField::BackdropStop(i) => {
                let invalid = || t!("settings-studio-err-gradient-color").to_owned();
                let color = trim_opt
                    .as_deref()
                    .and_then(|v| Self::resolve_swatch(v, &resolved_p?))
                    .ok_or_else(invalid)?;
                let bg = d.backdrop.as_mut().ok_or_else(invalid)?;
                let slot = if i == bg.stops.len() {
                    bg.glow.as_mut()
                } else {
                    bg.stops.get_mut(i)
                };
                *slot.ok_or_else(invalid)? = color;
            }
            ThemeStudioField::PaletteAccent => {
                d.accent = trim_opt.ok_or_else(|| t!("settings-studio-err-empty").to_owned())?;
            }
            ThemeStudioField::PaletteAccentFill => d.accent_fill = trim_opt,
            ThemeStudioField::PaletteSelection => d.selection = trim_opt,
            ThemeStudioField::PaletteError => d.error = trim_opt,
            ThemeStudioField::PaletteWarning => d.warning = trim_opt,
            ThemeStudioField::PaletteGutterNormal | ThemeStudioField::PaletteGutterCurrent => {
                let Some(val) = trim_opt else {
                    d.gutter = None;
                    return Ok(());
                };
                let fb = resolved_p.map_or_else(
                    || ["#666666".to_owned(), "#999999".to_owned()],
                    |p| {
                        [
                            format_color(p.gutter_text),
                            format_color(p.gutter_text_current),
                        ]
                    },
                );
                let pair = ensure_pair(&mut d.gutter, fb);
                let idx = usize::from(field == ThemeStudioField::PaletteGutterCurrent);
                pair[idx] = val;
            }
            ThemeStudioField::PaletteGitModified
            | ThemeStudioField::PaletteGitAdded
            | ThemeStudioField::PaletteGitDeleted
            | ThemeStudioField::PaletteGitConflict => {
                let Some(val) = trim_opt else {
                    d.git = None;
                    return Ok(());
                };
                let fb = resolved_p.map_or_else(
                    || {
                        [
                            "#3975B1".to_owned(),
                            "#157A5A".to_owned(),
                            "#BC402C".to_owned(),
                            "#9D3B92".to_owned(),
                        ]
                    },
                    |p| {
                        [
                            format_color(p.diff_modified.mark),
                            format_color(p.git_added),
                            format_color(p.git_deleted),
                            format_color(p.git_conflict),
                        ]
                    },
                );
                let git = ensure_git(&mut d.git, fb);
                let idx = match field {
                    ThemeStudioField::PaletteGitModified => 0,
                    ThemeStudioField::PaletteGitAdded => 1,
                    ThemeStudioField::PaletteGitDeleted => 2,
                    _ => 3,
                };
                git[idx] = val;
            }
            ThemeStudioField::Chrome(i) => {
                if let Some(&key) = CHROME_KEYS.get(i) {
                    if let Some(val) = trim_opt {
                        d.chrome.insert(key.to_owned(), val);
                    } else {
                        d.chrome.remove(key);
                    }
                }
            }
            ThemeStudioField::Syntax(i) => {
                if let Some(&key) = SYNTAX_KEYS.get(i) {
                    if let Some(val) = trim_opt {
                        d.syntax.insert(key.to_owned(), val);
                    } else {
                        d.syntax.remove(key);
                    }
                }
            }
            ThemeStudioField::Alert(i) => {
                if let Some(slot) = d.alerts.get_mut(i) {
                    *slot = trim_opt;
                }
            }
            ThemeStudioField::Ansi(i) => {
                if i < 16 {
                    if let Some(val) = trim_opt {
                        let fb = resolved_p.map_or_else(
                            || std::array::from_fn(|_| "#808080".to_owned()),
                            |p| p.ansi.map(format_color),
                        );
                        let arr = d.ansi.get_or_insert(fb);
                        arr[i] = val;
                    } else {
                        d.ansi = None;
                    }
                }
            }
            ThemeStudioField::FontSlot(i) => {
                let list: Vec<String> = trim_opt
                    .map(|raw| {
                        raw.split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                set_font_slot_list(d, i, list);
            }
            ThemeStudioField::HeadingsColor => d.headings_color = trim_opt,
            ThemeStudioField::HeadingColor(i) => {
                if let Some(h) = d.headings.get_mut(i) {
                    h.color = trim_opt;
                }
            }
            ThemeStudioField::HeadingRuleColor(i) => {
                if let Some(h) = d.headings.get_mut(i) {
                    h.rule_color = trim_opt;
                }
            }
            ThemeStudioField::QuoteColor => d.blockquote.color = trim_opt,
            ThemeStudioField::QuoteBarColor => d.blockquote.bar_color = trim_opt,
            ThemeStudioField::QuoteBg => d.blockquote.bg = trim_opt,
            ThemeStudioField::InlineCodeColor => d.inline_code.color = trim_opt,
            ThemeStudioField::InlineCodeBg => d.inline_code.bg = trim_opt,
            ThemeStudioField::InlineCodeBorder => d.inline_code.border = trim_opt,
            ThemeStudioField::CodeBg => d.code_block.bg = trim_opt,
            ThemeStudioField::CodeBorder => d.code_block.border = trim_opt,
            ThemeStudioField::TableHeaderBg => d.table.header_bg = trim_opt,
            ThemeStudioField::TableHeaderColor => d.table.header_color = trim_opt,
            ThemeStudioField::TableStripeBg => d.table.stripe_bg = trim_opt,
            ThemeStudioField::TableBorder => d.table.border = trim_opt,
            ThemeStudioField::TableLine => d.table.line = trim_opt,
            ThemeStudioField::ListColor => d.list.color = trim_opt,
            ThemeStudioField::HrColor => d.hr.color = trim_opt,
            ThemeStudioField::LinkColor => d.link.color = trim_opt,
            ThemeStudioField::WikilinkColor => d.wikilink.color = trim_opt,
            ThemeStudioField::WikilinkBg => d.wikilink.bg = trim_opt,
            ThemeStudioField::WikilinkBorder => d.wikilink.border = trim_opt,
            ThemeStudioField::WikilinkHoverBg => d.wikilink.hover_bg = trim_opt,
            ThemeStudioField::StrongColor => d.strong.color = trim_opt,
            ThemeStudioField::EmColor => d.em.color = trim_opt,
            ThemeStudioField::MarkBg => d.mark.bg = trim_opt,
            ThemeStudioField::MarkColor => d.mark.color = trim_opt,
        }
        Ok(())
    }
}

pub(crate) fn font_slot_list(d: &ThemeDraft, i: usize) -> Option<&Vec<String>> {
    match i {
        0 => Some(&d.ui_font),
        1 => Some(&d.ui_cjk_font),
        2 => Some(&d.body_font),
        3 => Some(&d.body_cjk_font),
        4 => Some(&d.heading_font),
        5 => Some(&d.heading_cjk_font),
        6 => Some(&d.mono_font),
        7 => Some(&d.mono_cjk_font),
        8 => Some(&d.emphasis_font),
        _ => None,
    }
}

pub(crate) fn set_font_slot_list(d: &mut ThemeDraft, i: usize, val: Vec<String>) {
    match i {
        0 => d.ui_font = val,
        1 => d.ui_cjk_font = val,
        2 => d.body_font = val,
        3 => d.body_cjk_font = val,
        4 => d.heading_font = val,
        5 => d.heading_cjk_font = val,
        6 => d.mono_font = val,
        7 => d.mono_cjk_font = val,
        8 => d.emphasis_font = val,
        _ => {}
    }
}

pub(crate) fn font_slot_labels() -> [&'static str; 9] {
    [
        t!("settings-studio-font-ui"),
        t!("settings-studio-font-ui-cjk"),
        t!("settings-studio-font-body"),
        t!("settings-studio-font-body-cjk"),
        t!("settings-studio-font-heading"),
        t!("settings-studio-font-heading-cjk"),
        t!("settings-studio-font-mono"),
        t!("settings-studio-font-mono-cjk"),
        t!("settings-studio-font-emphasis"),
    ]
}

fn chrome_palette_color(p: &plinth_theme::Palette, key: &str) -> Rgba {
    match key {
        "top_bar_bg" => p.top_bar_bg,
        "sidebar_bg" => p.sidebar_bg,
        "editor_bg" => p.editor_bg,
        "status_bar_bg" => p.status_bar_bg,
        "tab_fill" => p.tab_fill,
        "tab_divider" => p.tab_divider,
        "group_bg" => p.group_bg,
        "group_border" => p.group_border,
        "separator" => p.separator,
        "control_bg" => p.control_bg,
        "control_border" => p.control_border,
        "border" => p.border,
        "popup_border" => p.popup_border,
        "shadow" => p.shadow,
        "scrim" => p.scrim,
        "hover" => p.hover,
        "selected" => p.selected,
        "selected_inactive" => p.selected_inactive,
        "selected_unfocused" => p.selected_unfocused,
        "switch_off" => p.switch_off,
        "switch_knob" => p.switch_knob,
        "folder" => p.folder,
        "current_line" => p.current_line,
        "indent_guide" => p.indent_guide,
        "indent_guide_active" => p.indent_guide_active,
        "match_brace" => p.match_brace,
        "search_match" => p.search_match,
        "search_current" => p.search_current,
        "caret" => p.caret,
        "scrollbar" => p.scrollbar,
        "scrollbar_active" => p.scrollbar_active,
        "text_on_accent" => {
            p.control_colors(p.editor_surface())
                .primary
                .normal
                .foreground
        }
        "primary_hover" => {
            p.control_colors(p.editor_surface())
                .primary
                .hover
                .background
        }
        "primary_pressed" => {
            p.control_colors(p.editor_surface())
                .primary
                .pressed
                .background
        }
        "hover_text" => p.control_colors(p.editor_surface()).ghost.hover.foreground,
        "tab_hover" => p.tab_colors(p.top_bar_bg).hover.background,
        "sidebar_hover" => {
            p.sidebar_colors(p.sidebar_bg, p.selected, p.text)
                .row
                .hover
                .background
        }
        _ => p.editor_bg,
    }
}

fn syntax_palette_color(p: &plinth_theme::Palette, key: &str) -> Rgba {
    match key {
        "text" => p.syntax_text,
        "keyword" => p.syntax_keyword,
        "builtin" => p.syntax_builtin,
        "string" => p.syntax_string,
        "number" => p.syntax_number,
        "comment" => p.syntax_comment,
        "function" => p.syntax_function,
        "decorator" => p.syntax_decorator,
        "property" => p.syntax_property,
        _ => p.syntax_text,
    }
}
