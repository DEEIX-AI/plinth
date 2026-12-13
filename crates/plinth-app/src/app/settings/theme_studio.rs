//! 外观页「主题工作室」二级页面状态机、全细粒度修改、多层级和谐随机与双向 TOML 源码同步。

use std::sync::Arc;

use plinth_i18n::t;
use plinth_theme::{
    ALERT_KEYS, CHROME_KEYS, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, QuoteStyle,
    SYNTAX_KEYS, StylePresetId, TableStyle, ThemeDimension, ThemeDraft, ThemeLocks, format_color,
    parse_color_literal,
};

use super::ActiveSubpage;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::NoticeKind;
use crate::app::{App, Focus};
use crate::field::TextField;
use crate::layout::Setting;

/// 主题工作室顶部分页标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeStudioTab {
    #[default]
    Recipes,
    Colors,
    Typography,
    Elements,
    Source,
}

impl ThemeStudioTab {
    /// 全部 5 个分页，顺序与顶部分段条一致。
    pub const ALL: [Self; 5] = [
        Self::Recipes,
        Self::Colors,
        Self::Typography,
        Self::Elements,
        Self::Source,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Recipes => 0,
            Self::Colors => 1,
            Self::Typography => 2,
            Self::Elements => 3,
            Self::Source => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Recipes => t!("settings-studio-tab-recipes"),
            Self::Colors => t!("settings-studio-tab-colors"),
            Self::Typography => t!("settings-studio-tab-typography"),
            Self::Elements => t!("settings-studio-tab-elements"),
            Self::Source => t!("settings-studio-tab-source"),
        }
    }
}

/// 色彩页内可折叠的高级 Token 分组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeStudioSection {
    Chrome,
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
    StrongColor,
    EmColor,
    MarkBg,
    MarkColor,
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
    EmStyle,
}

/// 主题工作室二级页面内的交互控件标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeStudioPart {
    Tab(ThemeStudioTab),
    Shuffle,
    Save,
    Reset,
    TogglePolarity,
    OpenInEditor,
    ToggleLock(ThemeDimension),
    RerollLayer(ThemeDimension),
    BuiltinPreset(usize),
    StylePreset(StylePresetId),
    ToggleSection(ThemeStudioSection),
    SelectHeading(usize),
    FieldEdit(ThemeStudioField),
    FieldReset(ThemeStudioField),
    MetricStep(ThemeStudioMetric, i8),
    ChoiceCycle(ThemeStudioChoice),
    FontCycle(usize),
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
    pub expand_chrome: bool,
    pub expand_syntax: bool,
    pub expand_alerts: bool,
    pub expand_ansi: bool,
    pub editing: Option<(ThemeStudioField, TextField)>,
    pub field_error: Option<String>,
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
        Self {
            draft,
            baseline,
            tab: ThemeStudioTab::Recipes,
            locks: ThemeLocks::default(),
            seed,
            selected_heading: 0,
            expand_chrome: false,
            expand_syntax: false,
            expand_alerts: false,
            expand_ansi: false,
            editing: None,
            field_error: None,
            source_editor: TextField::with_text(&toml, true),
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
            ThemeStudioSection::Chrome => self.expand_chrome,
            ThemeStudioSection::Syntax => self.expand_syntax,
            ThemeStudioSection::Alerts => self.expand_alerts,
            ThemeStudioSection::Ansi => self.expand_ansi,
        }
    }

    pub fn toggle_section(&mut self, section: ThemeStudioSection) {
        match section {
            ThemeStudioSection::Chrome => self.expand_chrome = !self.expand_chrome,
            ThemeStudioSection::Syntax => self.expand_syntax = !self.expand_syntax,
            ThemeStudioSection::Alerts => self.expand_alerts = !self.expand_alerts,
            ThemeStudioSection::Ansi => self.expand_ansi = !self.expand_ansi,
        }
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
            ThemeStudioField::Ansi(i) => {
                p.ansi.get(i).map_or_else(String::new, |c| format_color(*c))
            }
            _ => String::new(),
        }
    }

    /// 若字段代表色值或 `$token`，尝试解析出对应的预览 `Rgba`。
    pub fn field_swatch(
        &self,
        field: ThemeStudioField,
        resolved: &plinth_theme::Theme,
    ) -> Option<plinth_theme::Rgba> {
        if matches!(
            field,
            ThemeStudioField::MetaName
                | ThemeStudioField::MetaId
                | ThemeStudioField::MetaAuthor
                | ThemeStudioField::MetaDesc
                | ThemeStudioField::FontSlot(_)
        ) {
            return None;
        }
        let val = self.field_effective(field, resolved);
        let variant = resolved.variant(self.draft.dark)?;
        let p = &variant.palette;
        match val.trim() {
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

    fn set_field_value(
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

fn set_font_slot_list(d: &mut ThemeDraft, i: usize, val: Vec<String>) {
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

fn chrome_palette_color(p: &plinth_theme::Palette, key: &str) -> plinth_theme::Rgba {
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
        _ => p.editor_bg,
    }
}

fn syntax_palette_color(p: &plinth_theme::Palette, key: &str) -> plinth_theme::Rgba {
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

pub(crate) fn core_palette_fields() -> &'static [(ThemeStudioField, &'static str, bool)] {
    &[
        (ThemeStudioField::PaletteFrame, "frame", true),
        (ThemeStudioField::PaletteCard, "card", true),
        (ThemeStudioField::PalettePopup, "popup", false),
        (ThemeStudioField::PaletteText, "text", true),
        (ThemeStudioField::PaletteTextMuted, "text_muted", true),
        (ThemeStudioField::PaletteTextDim, "text_dim", false),
        (ThemeStudioField::PaletteAccent, "accent", true),
        (ThemeStudioField::PaletteAccentFill, "accent_fill", false),
        (ThemeStudioField::PaletteSelection, "selection", false),
        (ThemeStudioField::PaletteError, "error", false),
        (ThemeStudioField::PaletteWarning, "warning", false),
        (ThemeStudioField::PaletteGutterNormal, "gutter[0]", false),
        (ThemeStudioField::PaletteGutterCurrent, "gutter[1]", false),
        (ThemeStudioField::PaletteGitModified, "git.modified", false),
        (ThemeStudioField::PaletteGitAdded, "git.added", false),
        (ThemeStudioField::PaletteGitDeleted, "git.deleted", false),
        (ThemeStudioField::PaletteGitConflict, "git.conflict", false),
    ]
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

pub(crate) fn alert_labels() -> [&'static str; 5] {
    ALERT_KEYS
}

impl App {
    /// 打开「外观 → 主题工作室」二级页面，以当前激活主题（或随机预览草稿）初始化。
    pub(crate) fn open_theme_studio(&mut self) {
        self.overlays.context_menu = None;
        self.settings_leave_field();
        let dark = self.palette.dark;
        let source_theme = self
            .theme_preview
            .clone()
            .unwrap_or_else(|| Arc::clone(&self.active_theme));
        let mut draft = ThemeDraft::from_theme(&source_theme, dark);
        if let Some(recipe) = &self.settings.theme_mixer.recipe {
            draft = recipe.draft.clone();
            draft.id = plinth_theme::custom_theme_id(&format!("mix-{:04x}", recipe.seed & 0xFFFF));
        } else if !plinth_theme::installable_id(&source_theme.meta.id) {
            draft.id = plinth_theme::custom_theme_id(
                source_theme
                    .meta
                    .id
                    .strip_prefix("plinth.")
                    .unwrap_or(&source_theme.meta.name),
            );
        }

        let seed = self.next_theme_mix_seed();
        let return_scroll = self.settings.scroll;
        let return_selected = Some(self.settings.selected);
        let state = ThemeStudioState::new(draft, seed, return_scroll, return_selected);
        self.enter_settings_subpage(
            ActiveSubpage::ThemeStudio(Box::new(state)),
            Setting::ThemeStudio,
        );
        self.theme_studio_sync_preview(true);
    }

    /// 退出主题工作室二级页面，并清除未保存的临时预览。
    pub(crate) fn close_theme_studio(&mut self) -> bool {
        if self.settings.theme_studio().is_none() {
            return false;
        }
        self.exit_settings_subpage()
    }

    fn next_studio_seed(&mut self) -> u64 {
        let next = self.next_theme_mix_seed();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.seed = next;
        }
        next
    }

    /// 根据当前 `draft` 校验并实时刷新应用内主题预览及源码文本。
    pub(crate) fn theme_studio_sync_preview(&mut self, refresh_source: bool) {
        let Some(draft) = self.settings.theme_studio().map(|s| s.draft.clone()) else {
            return;
        };
        let toml = draft.to_toml();
        match draft.resolve() {
            Ok((theme, diagnostics)) => {
                let arc = Arc::new(theme);
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.preview_theme = Some(Arc::clone(&arc));
                    studio.diagnostics_errors = diagnostics.errors;
                    studio.diagnostics_warnings = diagnostics.warnings;
                    studio.source_error = None;
                    if refresh_source {
                        studio.source_editor.set_text(&toml);
                        studio.source_dirty = false;
                    }
                }
                self.theme_preview = Some(arc);
                self.theme_preview_rev = self.theme_preview_rev.wrapping_add(1);
                let dark = draft.dark;
                self.set_theme(if dark {
                    winit::window::Theme::Dark
                } else {
                    winit::window::Theme::Light
                });
            }
            Err(err) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.diagnostics_errors = vec![err.to_string()];
                    studio.diagnostics_warnings.clear();
                    if refresh_source {
                        studio.source_editor.set_text(&toml);
                        studio.source_dirty = false;
                    }
                }
            }
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_set_tab(&mut self, tab: ThemeStudioTab) {
        self.theme_studio_cancel_field();
        let should_sync = self
            .settings
            .theme_studio()
            .is_some_and(|s| s.tab == ThemeStudioTab::Source && s.source_dirty);
        if should_sync && tab != ThemeStudioTab::Source {
            let _ = self.theme_studio_apply_source_internal(false);
        }
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.tab = tab;
            if tab == ThemeStudioTab::Source && !studio.source_dirty {
                let toml = studio.draft.to_toml();
                studio.source_editor.set_text(&toml);
                studio.source_error = None;
            }
        }
        self.settings.scroll = 0.0;
        self.focus = if tab == ThemeStudioTab::Source {
            Focus::ThemeStudioSource
        } else {
            Focus::Settings
        };
        self.reset_blink();
        self.request_redraw();
    }

    pub(crate) fn theme_studio_shuffle(&mut self) {
        self.theme_studio_cancel_field();
        let seed = self.next_studio_seed();
        #[cfg(not(target_arch = "wasm32"))]
        let installed_owned = plinth_render::installed_fonts();
        let candidates: Vec<plinth_theme::FontCandidate<'_>> = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                Self::installed_font_candidates(&installed_owned)
            }
            #[cfg(target_arch = "wasm32")]
            {
                Vec::new()
            }
        };
        if let Some(studio) = self.settings.theme_studio_mut() {
            let locks = studio.locks;
            studio.draft.randomize_layers(seed, &locks, &candidates);
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_toggle_lock(&mut self, dim: ThemeDimension) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.locks.toggle(dim);
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_reroll_layer(&mut self, dim: ThemeDimension) {
        self.theme_studio_cancel_field();
        let seed = self.next_studio_seed();
        #[cfg(not(target_arch = "wasm32"))]
        let installed_owned = plinth_render::installed_fonts();
        let candidates: Vec<plinth_theme::FontCandidate<'_>> = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                Self::installed_font_candidates(&installed_owned)
            }
            #[cfg(target_arch = "wasm32")]
            {
                Vec::new()
            }
        };
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.draft.reroll_layer(dim, seed, &candidates);
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_apply_builtin(&mut self, index: usize) {
        self.theme_studio_cancel_field();
        let Some(dark) = self.settings.theme_studio().map(|s| s.draft.dark) else {
            return;
        };
        let Some(entry) = plinth_theme::themes(dark).get(index) else {
            return;
        };
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.draft.apply_palette(entry.palette);
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_apply_style(&mut self, preset_id: StylePresetId) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.draft.apply_style_preset(preset_id);
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_toggle_polarity(&mut self) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            let next_dark = !studio.draft.dark;
            let entry = &plinth_theme::themes(next_dark)[0];
            studio.draft.apply_palette(entry.palette);
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_toggle_section(&mut self, section: ThemeStudioSection) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.toggle_section(section);
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_select_heading(&mut self, level: usize) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.selected_heading = level.min(6);
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_start_field(&mut self, field: ThemeStudioField) {
        let Some(studio) = self.settings.theme_studio_mut() else {
            return;
        };
        let text = studio.field_raw(field).unwrap_or_default();
        let mut input = TextField::with_text(&text, false);
        input.select_all();
        studio.editing = Some((field, input));
        studio.field_error = None;
        self.focus = Focus::ThemeStudioField;
        self.reset_blink();
        self.request_redraw();
    }

    pub(crate) fn theme_studio_cancel_field(&mut self) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.editing = None;
            studio.field_error = None;
        }
        if self.focus == Focus::ThemeStudioField {
            self.focus = Focus::Settings;
        }
        self.ime.field_preedit.clear();
    }

    pub(crate) fn theme_studio_commit_field(&mut self) {
        let Some((field, raw, resolved)) = self.settings.theme_studio().and_then(|s| {
            let (f, tf) = s.editing.as_ref()?;
            let resolved = s
                .preview_theme
                .clone()
                .unwrap_or_else(|| Arc::clone(&self.active_theme));
            Some((*f, tf.text().to_owned(), resolved))
        }) else {
            return;
        };
        let mut trial = {
            let Some(studio) = self.settings.theme_studio() else {
                return;
            };
            studio.draft.clone()
        };
        let mut temp_state = ThemeStudioState::new(trial.clone(), 0, 0.0, None);
        if let Err(err) = temp_state.set_field_value(field, Some(raw.clone()), &resolved) {
            if let Some(studio) = self.settings.theme_studio_mut() {
                studio.field_error = Some(err);
            }
            self.request_redraw();
            return;
        }
        trial = temp_state.draft;
        match trial.resolve() {
            Ok(_) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.draft = trial;
                    studio.editing = None;
                    studio.field_error = None;
                }
                self.focus = Focus::Settings;
                self.ime.field_preedit.clear();
                self.theme_studio_sync_preview(true);
            }
            Err(err) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.field_error = Some(err.to_string());
                }
                self.request_redraw();
            }
        }
    }

    pub(crate) fn theme_studio_clear_field(&mut self, field: ThemeStudioField) {
        self.theme_studio_cancel_field();
        let resolved = self
            .settings
            .theme_studio()
            .and_then(|s| s.preview_theme.clone())
            .unwrap_or_else(|| Arc::clone(&self.active_theme));
        if let Some(studio) = self.settings.theme_studio_mut() {
            if let Err(err) = studio.set_field_value(field, None, &resolved) {
                studio.field_error = Some(err);
                self.request_redraw();
                return;
            }
            studio.field_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_step_metric(&mut self, metric: ThemeStudioMetric, delta: i8) {
        self.theme_studio_cancel_field();
        let dir = f32::from(delta.signum());
        if let Some(studio) = self.settings.theme_studio_mut() {
            let d = &mut studio.draft;
            match metric {
                ThemeStudioMetric::FontSize => {
                    let cur = d.font_size.unwrap_or(16.0);
                    d.font_size = Some((cur + dir * 0.5).clamp(12.0, 28.0));
                }
                ThemeStudioMetric::LineHeight => {
                    let cur = d.line_height.unwrap_or(1.5);
                    d.line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.1, 2.4));
                }
                ThemeStudioMetric::ParagraphGap => {
                    let cur = d.paragraph_gap.unwrap_or(0.8);
                    d.paragraph_gap = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.3, 2.5));
                }
                ThemeStudioMetric::LetterSpacing => {
                    let cur = d.letter_spacing.unwrap_or(0.0);
                    d.letter_spacing = Some(((cur + dir * 0.005) * 1000.0).round() / 1000.0)
                        .map(|v| v.clamp(-0.05, 0.25));
                }
                ThemeStudioMetric::ContentWidth => {
                    let cur = i32::from(d.content_width.unwrap_or(720));
                    d.content_width =
                        Some((cur + i32::from(delta.signum()) * 20).clamp(480, 1600) as u16);
                }
                ThemeStudioMetric::HeadingsWeight => {
                    let cur = i32::from(d.headings_weight.unwrap_or(600));
                    d.headings_weight =
                        Some((cur + i32::from(delta.signum()) * 100).clamp(100, 900) as u16);
                }
                ThemeStudioMetric::HeadingsLineHeight => {
                    let cur = d.headings_line_height.unwrap_or(1.25);
                    d.headings_line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.0, 2.0));
                }
                ThemeStudioMetric::HeadingsMarginTop => {
                    let cur = d.headings_margin_top.unwrap_or(1.25);
                    d.headings_margin_top = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 8.0));
                }
                ThemeStudioMetric::HeadingsMarginBottom => {
                    let cur = d.headings_margin_bottom.unwrap_or(0.4);
                    d.headings_margin_bottom = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 8.0));
                }
                ThemeStudioMetric::HeadingScale(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.scale.unwrap_or(1.5);
                        h.scale = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(0.7, 4.0));
                    }
                }
                ThemeStudioMetric::HeadingWeight(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = i32::from(h.weight.or(d.headings_weight).unwrap_or(600));
                        h.weight =
                            Some((cur + i32::from(delta.signum()) * 100).clamp(100, 900) as u16);
                    }
                }
                ThemeStudioMetric::HeadingLineHeight(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.line_height.or(d.headings_line_height).unwrap_or(1.25);
                        h.line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(1.0, 2.0));
                    }
                }
                ThemeStudioMetric::HeadingMarginTop(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.margin_top.or(d.headings_margin_top).unwrap_or(1.25);
                        h.margin_top = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(0.0, 8.0));
                    }
                }
                ThemeStudioMetric::HeadingMarginBottom(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        let cur = h.margin_bottom.or(d.headings_margin_bottom).unwrap_or(0.4);
                        h.margin_bottom = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                            .map(|v| v.clamp(0.0, 8.0));
                    }
                }
                ThemeStudioMetric::QuoteBarWidth => {
                    let cur = d.blockquote.bar_width.unwrap_or(3.0);
                    d.blockquote.bar_width = Some((cur + dir * 0.5).clamp(1.0, 12.0));
                }
                ThemeStudioMetric::QuoteIndent => {
                    let cur = d.blockquote.indent.unwrap_or(20.0);
                    d.blockquote.indent = Some((cur + dir * 2.0).clamp(4.0, 64.0));
                }
                ThemeStudioMetric::QuoteRadius => {
                    let cur = d.blockquote.radius.unwrap_or(4.0);
                    d.blockquote.radius = Some((cur + dir * 1.0).clamp(0.0, 24.0));
                }
                ThemeStudioMetric::InlineCodeScale => {
                    let cur = d.inline_code.scale.unwrap_or(0.85);
                    d.inline_code.scale = Some(((cur + dir * 0.02) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.6, 1.2));
                }
                ThemeStudioMetric::InlineCodeRadius => {
                    let cur = d.inline_code.radius.unwrap_or(4.0);
                    d.inline_code.radius = Some((cur + dir * 1.0).clamp(0.0, 16.0));
                }
                ThemeStudioMetric::CodeScale => {
                    let cur = d.code_block.scale.unwrap_or(0.85);
                    d.code_block.scale = Some(((cur + dir * 0.02) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.6, 1.2));
                }
                ThemeStudioMetric::CodeLineHeight => {
                    let cur = d.code_block.line_height.unwrap_or(1.45);
                    d.code_block.line_height = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.0, 2.2));
                }
                ThemeStudioMetric::CodeRadius => {
                    let cur = d.code_block.radius.unwrap_or(6.0);
                    d.code_block.radius = Some((cur + dir * 1.0).clamp(0.0, 24.0));
                }
                ThemeStudioMetric::TableScale => {
                    let cur = d.table.scale.unwrap_or(0.88);
                    d.table.scale = Some(((cur + dir * 0.02) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.6, 1.2));
                }
                ThemeStudioMetric::TableRadius => {
                    let cur = d.table.radius.unwrap_or(6.0);
                    d.table.radius = Some((cur + dir * 1.0).clamp(0.0, 24.0));
                }
                ThemeStudioMetric::ListIndent => {
                    let cur = d.list.indent.unwrap_or(2.0);
                    d.list.indent = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(1.0, 4.0));
                }
                ThemeStudioMetric::ListGap => {
                    let cur = d.list.gap.unwrap_or(0.25);
                    d.list.gap = Some(((cur + dir * 0.05) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 1.5));
                }
                ThemeStudioMetric::HrHeight => {
                    let cur = d.hr.height.unwrap_or(2.0);
                    d.hr.height = Some((cur + dir * 0.5).clamp(0.5, 8.0));
                }
                ThemeStudioMetric::HrMargin => {
                    let cur = d.hr.margin.unwrap_or(1.2);
                    d.hr.margin = Some(((cur + dir * 0.1) * 100.0).round() / 100.0)
                        .map(|v| v.clamp(0.0, 8.0));
                }
                ThemeStudioMetric::StrongWeight => {
                    let cur = i32::from(d.strong.weight.unwrap_or(700));
                    d.strong.weight =
                        Some((cur + i32::from(delta.signum()) * 100).clamp(100, 900) as u16);
                }
            }
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_cycle_choice(&mut self, choice: ThemeStudioChoice) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            let d = &mut studio.draft;
            match choice {
                ThemeStudioChoice::TintedTab => {
                    d.tinted_tab = Some(!d.tinted_tab.unwrap_or(true));
                }
                ThemeStudioChoice::HeadingsAlign => {
                    d.headings_align = Some(match d.headings_align.unwrap_or(HeadingAlign::Left) {
                        HeadingAlign::Left => HeadingAlign::Center,
                        HeadingAlign::Center => HeadingAlign::Left,
                    });
                }
                ThemeStudioChoice::HeadingAlign(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        h.align = Some(match h.align.unwrap_or(HeadingAlign::Left) {
                            HeadingAlign::Left => HeadingAlign::Center,
                            HeadingAlign::Center => HeadingAlign::Left,
                        });
                    }
                }
                ThemeStudioChoice::HeadingRule(i) => {
                    if let Some(h) = d.headings.get_mut(i) {
                        h.rule = Some(match h.rule.unwrap_or(HeadingRule::None) {
                            HeadingRule::None => HeadingRule::Below,
                            HeadingRule::Below => HeadingRule::Double,
                            HeadingRule::Double => HeadingRule::LeftBar,
                            HeadingRule::LeftBar => HeadingRule::None,
                        });
                    }
                }
                ThemeStudioChoice::QuoteStyle => {
                    d.blockquote.style =
                        Some(match d.blockquote.style.unwrap_or(QuoteStyle::Bar) {
                            QuoteStyle::Bar => QuoteStyle::Tinted,
                            QuoteStyle::Tinted => QuoteStyle::Plain,
                            QuoteStyle::Plain => QuoteStyle::Bar,
                        });
                }
                ThemeStudioChoice::CodeStyle => {
                    d.code_block.style = Some(
                        match d.code_block.style.unwrap_or(plinth_theme::CodeStyle::Flat) {
                            plinth_theme::CodeStyle::Flat => plinth_theme::CodeStyle::Outline,
                            plinth_theme::CodeStyle::Outline => plinth_theme::CodeStyle::Flat,
                        },
                    );
                }
                ThemeStudioChoice::TableStyle => {
                    d.table.style = Some(match d.table.style.unwrap_or(TableStyle::Grid) {
                        TableStyle::Grid => TableStyle::Horizontal,
                        TableStyle::Horizontal => TableStyle::Striped,
                        TableStyle::Striped => TableStyle::GridStriped,
                        TableStyle::GridStriped => TableStyle::Grid,
                    });
                }
                ThemeStudioChoice::ListBullet => {
                    d.list.bullet = Some(match d.list.bullet.unwrap_or(ListBullet::Disc) {
                        ListBullet::Disc => ListBullet::Dash,
                        ListBullet::Dash => ListBullet::Square,
                        ListBullet::Square => ListBullet::Disc,
                    });
                }
                ThemeStudioChoice::LinkUnderline => {
                    d.link.underline =
                        Some(match d.link.underline.unwrap_or(LinkUnderline::Hover) {
                            LinkUnderline::Hover => LinkUnderline::Always,
                            LinkUnderline::Always => LinkUnderline::None,
                            LinkUnderline::None => LinkUnderline::Hover,
                            LinkUnderline::Default => LinkUnderline::Always,
                        });
                }
                ThemeStudioChoice::EmStyle => {
                    d.em.em_font = Some(!d.em.em_font.unwrap_or(false));
                }
            }
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_cycle_font(&mut self, slot: usize) {
        self.theme_studio_cancel_field();
        #[cfg(not(target_arch = "wasm32"))]
        let installed = plinth_render::installed_fonts();
        #[cfg(target_arch = "wasm32")]
        let installed: Vec<plinth_render::FontFamily> = Vec::new();
        if installed.is_empty() {
            return;
        }
        let want_cjk = matches!(slot, 1 | 3 | 5 | 7);
        let want_mono = matches!(slot, 6 | 7);
        let pool: Vec<&str> = installed
            .iter()
            .filter(|f| {
                plinth_theme::is_safe_font_family(&f.name)
                    && (!want_cjk || f.cjk)
                    && (!want_mono || f.monospace)
            })
            .map(|f| f.name.as_str())
            .collect();
        let pool = if pool.is_empty() {
            installed
                .iter()
                .filter(|f| plinth_theme::is_safe_font_family(&f.name))
                .map(|f| f.name.as_str())
                .collect()
        } else {
            pool
        };
        if pool.is_empty() {
            return;
        }
        if let Some(studio) = self.settings.theme_studio_mut() {
            let current = font_slot_list(&studio.draft, slot)
                .and_then(|v| v.first())
                .map(String::as_str);
            let next_idx = current
                .and_then(|cur| pool.iter().position(|&n| n == cur))
                .map_or(0, |i| (i + 1) % pool.len());
            set_font_slot_list(&mut studio.draft, slot, vec![pool[next_idx].to_owned()]);
        }
        self.theme_studio_sync_preview(true);
    }

    pub(crate) fn theme_studio_apply_source(&mut self) -> bool {
        self.theme_studio_apply_source_internal(true)
    }

    fn theme_studio_apply_source_internal(&mut self, notify_ok: bool) -> bool {
        let Some((source, dark)) = self
            .settings
            .theme_studio()
            .map(|s| (s.source_editor.text().to_owned(), s.draft.dark))
        else {
            return false;
        };
        match ThemeDraft::from_toml(&source, dark) {
            Ok(parsed) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.draft = parsed;
                    studio.source_dirty = false;
                    studio.source_error = None;
                    studio.field_error = None;
                }
                self.theme_studio_sync_preview(false);
                if notify_ok {
                    self.flash_done(t!("settings-studio-source-applied"));
                }
                true
            }
            Err(err) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.source_error = Some(err.to_string());
                }
                self.request_redraw();
                false
            }
        }
    }

    pub(crate) fn theme_studio_sync_source_from_draft(&mut self) {
        if let Some(studio) = self.settings.theme_studio_mut() {
            let toml = studio.draft.to_toml();
            studio.source_editor.set_text(&toml);
            studio.source_dirty = false;
            studio.source_error = None;
        }
        self.request_redraw();
    }

    pub(crate) fn theme_studio_reset(&mut self) {
        self.theme_studio_cancel_field();
        if let Some(studio) = self.settings.theme_studio_mut() {
            studio.draft = studio.baseline.clone();
            studio.field_error = None;
            studio.source_error = None;
        }
        self.theme_studio_sync_preview(true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn theme_studio_save(&mut self) {
        if self
            .settings
            .theme_studio()
            .is_some_and(|s| s.tab == ThemeStudioTab::Source && s.source_dirty)
            && !self.theme_studio_apply_source_internal(false)
        {
            return;
        }
        let Some((id, name, dark, toml)) = self.settings.theme_studio().map(|s| {
            (
                s.draft.id.clone(),
                s.draft.name.clone(),
                s.draft.dark,
                s.draft.to_toml(),
            )
        }) else {
            return;
        };
        let result = crate::theme::registry::ensure_directory()
            .map_err(|e| e.to_string())
            .and_then(|root| crate::theme::install::upsert_toml(&id, &toml, &root));
        match result {
            Ok(saved_id) => {
                self.settings.theme_mixer.recipe = None;
                self.theme_preview = None;
                self.theme_preview_rev = self.theme_preview_rev.wrapping_add(1);
                self.reload_themes();
                if dark {
                    self.config.dark_theme = Some(saved_id.clone());
                } else {
                    self.config.light_theme = Some(saved_id.clone());
                }
                self.apply_theme(self.theme_choice);
                self.save_config();
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.baseline = studio.draft.clone();
                    studio.preview_theme = Some(Arc::clone(&self.active_theme));
                    studio.source_dirty = false;
                    studio.source_error = None;
                }
                self.notify(NoticeKind::Done, t!("settings-studio-saved", name = name));
            }
            Err(error) => {
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.source_error = Some(error.clone());
                }
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-install-failed", error = error),
                );
            }
        }
        self.request_redraw();
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn theme_studio_save(&mut self) {}

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn theme_studio_open_in_editor(&mut self) {
        if self
            .settings
            .theme_studio()
            .is_some_and(|s| s.tab == ThemeStudioTab::Source && s.source_dirty)
            && !self.theme_studio_apply_source_internal(false)
        {
            return;
        }
        let Some((id, dark, toml)) = self
            .settings
            .theme_studio()
            .map(|s| (s.draft.id.clone(), s.draft.dark, s.draft.to_toml()))
        else {
            return;
        };
        let result = crate::theme::registry::ensure_directory()
            .map_err(|e| e.to_string())
            .and_then(|root| {
                crate::theme::install::upsert_toml(&id, &toml, &root)
                    .map(|saved_id| root.join(saved_id).join("theme.toml"))
            });
        match result {
            Ok(toml_path) => {
                self.settings.theme_mixer.recipe = None;
                self.theme_preview = None;
                self.theme_preview_rev = self.theme_preview_rev.wrapping_add(1);
                self.reload_themes();
                if dark {
                    self.config.dark_theme = Some(id);
                } else {
                    self.config.light_theme = Some(id);
                }
                self.apply_theme(self.theme_choice);
                self.save_config();
                self.close_settings();
                self.open_path(&toml_path);
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-install-failed", error = error),
                );
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn theme_studio_open_in_editor(&mut self) {}
}
