//! 设置 › 界面与动效 › 状态栏 的分组开关芯片布局。
//!
//! 展示 4 组 13 个圆角胶囊芯片（`位置` / `状态` / `统计` / `模式开关`），点击即切换对应状态栏条目。

use plinth_i18n::t;

use super::*;

const PANEL_TOP_PAD: f32 = 12.0;
const PANEL_BOTTOM_PAD: f32 = 12.0;
const GROUP_GAP: f32 = 10.0;
const GROUP_LABEL_GAP: f32 = 6.0;
const CHIP_H: f32 = 24.0;
const CHIP_PAD_X: f32 = 10.0;
const CHIP_GAP_X: f32 = 8.0;
const CHIP_GAP_Y: f32 = 7.0;
const CHIP_MARKER_W: f32 = 12.0;

/// 状态栏芯片分组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusBarGroup {
    Position,
    State,
    Stats,
    Modes,
}

impl StatusBarGroup {
    pub const ALL: [Self; 4] = [Self::Position, Self::State, Self::Stats, Self::Modes];

    pub fn label(self) -> &'static str {
        match self {
            Self::Position => t!("settings-status-bar-group-position"),
            Self::State => t!("settings-status-bar-group-status"),
            Self::Stats => t!("settings-status-bar-group-stats"),
            Self::Modes => t!("settings-status-bar-group-modes"),
        }
    }
}

/// 状态栏可开关的 13 个条目芯片（顺序固定，用于设置面板与实际渲染顺序对齐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusBarChip {
    Position,
    SaveState,
    SpellCheck,
    Encoding,
    Words,
    ReadTime,
    Lines,
    Backlinks,
    ModifiedDate,
    CreatedDate,
    Focus,
    Typewriter,
    TextDirection,
}

impl StatusBarChip {
    pub const COUNT: usize = 13;

    pub const ALL: [Self; Self::COUNT] = [
        Self::Position,
        Self::SaveState,
        Self::SpellCheck,
        Self::Encoding,
        Self::Words,
        Self::ReadTime,
        Self::Lines,
        Self::Backlinks,
        Self::ModifiedDate,
        Self::CreatedDate,
        Self::Focus,
        Self::Typewriter,
        Self::TextDirection,
    ];

    pub const fn group(self) -> StatusBarGroup {
        match self {
            Self::Position => StatusBarGroup::Position,
            Self::SaveState | Self::SpellCheck | Self::Encoding => StatusBarGroup::State,
            Self::Words
            | Self::ReadTime
            | Self::Lines
            | Self::Backlinks
            | Self::ModifiedDate
            | Self::CreatedDate => StatusBarGroup::Stats,
            Self::Focus | Self::Typewriter | Self::TextDirection => StatusBarGroup::Modes,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Position => t!("settings-status-bar-chip-position"),
            Self::SaveState => t!("settings-status-bar-chip-save-state"),
            Self::SpellCheck => t!("settings-status-bar-chip-spell-check"),
            Self::Encoding => t!("settings-status-bar-chip-encoding"),
            Self::Words => t!("settings-status-bar-chip-words"),
            Self::ReadTime => t!("settings-status-bar-chip-read-time"),
            Self::Lines => t!("settings-status-bar-chip-lines"),
            Self::Backlinks => t!("settings-status-bar-chip-backlinks"),
            Self::ModifiedDate => t!("settings-status-bar-chip-modified"),
            Self::CreatedDate => t!("settings-status-bar-chip-created"),
            Self::Focus => t!("settings-status-bar-chip-focus"),
            Self::Typewriter => t!("settings-status-bar-chip-typewriter"),
            Self::TextDirection => t!("settings-status-bar-chip-text-direction"),
        }
    }
}

/// 单个芯片分组的几何布局。
#[derive(Debug, Clone, PartialEq)]
pub struct StatusBarGroupLayout {
    pub group: StatusBarGroup,
    pub label: Rect,
    pub chips: Vec<(StatusBarChip, Rect)>,
}

/// 状态栏设置卡片中「显示项目」四组芯片区与提示语的几何布局。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatusBarPanelLayout {
    pub groups: Vec<StatusBarGroupLayout>,
    pub note_lines: Vec<String>,
    pub note_origin: (f32, f32),
    pub note_width: f32,
}

impl StatusBarPanelLayout {
    pub fn chip_at(&self, x: f32, y: f32) -> Option<StatusBarChip> {
        self.groups.iter().find_map(|g| {
            g.chips
                .iter()
                .find(|(_, rect)| rect.contains(x, y))
                .map(|(chip, _)| *chip)
        })
    }

    #[cfg(test)]
    pub fn chip_rect(&self, target: StatusBarChip) -> Option<Rect> {
        self.groups
            .iter()
            .flat_map(|g| g.chips.iter())
            .find(|(chip, _)| *chip == target)
            .map(|(_, rect)| *rect)
    }
}

/// 在卡片宽度 `group_w`、起始纵向坐标 `*y` 处排布 4 组 13 个芯片与底部提示语，并将 `*y` 推进到底部。
pub(crate) fn compute(
    x: f32,
    y: &mut f32,
    group_w: f32,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> StatusBarPanelLayout {
    let inner_x = x + SETTINGS_INSET;
    let inner_w = (group_w - SETTINGS_INSET * 2.0).max(80.0);
    let max_x = inner_x + inner_w;
    *y += PANEL_TOP_PAD;

    let mut groups = Vec::with_capacity(StatusBarGroup::ALL.len());
    for (gi, &group) in StatusBarGroup::ALL.iter().enumerate() {
        let label_rect = Rect::new(inner_x, *y, inner_w, SETTINGS_DESC_LINE);
        *y += SETTINGS_DESC_LINE + GROUP_LABEL_GAP;

        let mut cx = inner_x;
        let mut cy = *y;
        let mut chips = Vec::new();
        for &chip in StatusBarChip::ALL.iter().filter(|c| c.group() == group) {
            let text_w = measure(SettingsMeasure::SmallText(chip.label()));
            let chip_w = (text_w + CHIP_PAD_X * 2.0 + CHIP_MARKER_W)
                .min(inner_w)
                .round();
            if cx > inner_x && cx + chip_w > max_x + 0.5 {
                cx = inner_x;
                cy += CHIP_H + CHIP_GAP_Y;
            }
            chips.push((chip, Rect::new(cx, cy, chip_w, CHIP_H)));
            cx += chip_w + CHIP_GAP_X;
        }
        *y = cy + CHIP_H;
        if gi + 1 < StatusBarGroup::ALL.len() {
            *y += GROUP_GAP;
        }
        groups.push(StatusBarGroupLayout {
            group,
            label: label_rect,
            chips,
        });
    }

    *y += GROUP_GAP;
    let note_origin = (inner_x, *y);
    let note_text = t!("settings-status-bar-chips-note");
    let note_lines: Vec<String> = super::wrap_text(note_text, inner_w, &mut |s: &str| {
        measure(SettingsMeasure::SmallText(s))
    })
    .into_iter()
    .map(str::to_owned)
    .collect();
    let line_count = note_lines.len().max(1) as f32;
    *y += line_count * SETTINGS_DESC_LINE + PANEL_BOTTOM_PAD;

    StatusBarPanelLayout {
        groups,
        note_lines,
        note_origin,
        note_width: inner_w,
    }
}
