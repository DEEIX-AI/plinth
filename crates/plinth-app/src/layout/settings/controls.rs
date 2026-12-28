//! 设置各行控件的几何：控件在行中的位置、步进器的各部分、分段控件与搜索清除钮。

use super::*;

/// 返回设置卡片在窗口 `window` 中的位置：从中央移动 `offset`，四周至少留出 `SETTINGS_MARGIN`。
pub fn settings_card(window: Rect, (dx, dy): (f32, f32)) -> Rect {
    let w = SETTINGS_W.min(window.w - SETTINGS_MARGIN * 2.0).max(0.0);
    let h = SETTINGS_H.min(window.h - SETTINGS_MARGIN * 2.0).max(0.0);
    // 窗口过小时上下限颠倒，以下限为准，不用 `clamp`。
    let place = |start: f32, span: f32, size: f32, d: f32| {
        let centered = start + (span - size) / 2.0 + d;
        centered
            .min(start + span - SETTINGS_MARGIN - size)
            .max(start + SETTINGS_MARGIN)
            .round()
    };
    Rect::new(
        place(window.x, window.w, w, dx),
        place(window.y, window.h, h, dy),
        w,
        h,
    )
}

/// 返回字体输入框 `control` 右端下拉按钮的位置。
pub(crate) fn font_menu_button(control: Rect) -> Rect {
    const WIDTH: f32 = 26.0;
    Rect::new(control.right() - WIDTH, control.y, WIDTH, control.h)
}

/// 返回搜索框右侧的清除（`×`）按钮位置，距右边界 `right_edge` 左侧 4 逻辑像素居中。
pub(crate) fn search_clear_button(search: Rect, right_edge: f32) -> Rect {
    const SIZE: f32 = 22.0;
    Rect::new(
        (right_edge - 4.0 - SIZE).max(search.x),
        search.y + (search.h - SIZE) / 2.0,
        SIZE,
        SIZE,
    )
}

/// 轨道内边距与相邻段间距独立，选中、悬停和命中共用同一组内框。
const SEGMENT_INSET: f32 = 2.0;

pub(super) fn segment_gaps(count: usize) -> f32 {
    2.0 * SEGMENT_INSET + count.saturating_sub(1) as f32 * SEGMENT_SPACING
}

pub(super) fn place_segment(track: Rect) -> impl FnMut(f32) -> Rect {
    let inner = track.inset(SEGMENT_INSET, SEGMENT_INSET);
    let mut x = inner.x;
    move |width| {
        let slot = Rect::new(x, inner.y, width, inner.h);
        x += width + SEGMENT_SPACING;
        slot
    }
}

/// 等宽分页与按标签宽度排列的选项使用相同的底槽布局。
pub(super) fn equal_segments(track: Rect, count: usize) -> impl Iterator<Item = Rect> {
    let width = (track.w - segment_gaps(count)).max(0.0) / count.max(1) as f32;
    std::iter::repeat_n(width, count).map(place_segment(track))
}

/// 按各段标签宽度计算分段控件的底槽矩形与每段矩形。
///
/// 底槽右缘与 `row.right() - SETTINGS_INSET` 对齐；若各段总宽超过行内可用最大宽度，则按比例压缩各段宽度。
pub(super) fn compute_segments(
    row: Rect,
    labels: &[Label],
    measure: &mut dyn FnMut(&str) -> f32,
) -> (Rect, Vec<Rect>) {
    let n = labels.len();
    if n == 0 {
        let right = row.right() - SETTINGS_INSET;
        let track = Rect::new(
            right,
            row.y + (row.h - SETTINGS_CONTROL_H) / 2.0,
            0.0,
            SETTINGS_CONTROL_H,
        );
        return (track, Vec::new());
    }
    let ideal: Vec<f32> = labels
        .iter()
        .map(|label| {
            (measure(label()) + SETTINGS_SEGMENT_PAD_X * 2.0)
                .ceil()
                .max(SETTINGS_SEGMENT_MIN_W)
        })
        .collect();
    let gaps = segment_gaps(n);
    let ideal_sum: f32 = ideal.iter().sum();
    let max_w = (row.w - SETTINGS_INSET * 2.0).max(0.0);
    let widths: Vec<f32> = if ideal_sum + gaps > max_w && ideal_sum > 0.0 {
        let avail = (max_w - gaps).max(0.0);
        let scale = avail / ideal_sum;
        ideal
            .iter()
            .map(|&w| (w * scale).floor().max(1.0))
            .collect()
    } else {
        ideal
    };
    let track_w = (widths.iter().sum::<f32>() + gaps).min(max_w);
    let track = Rect::new(
        row.right() - SETTINGS_INSET - track_w,
        row.y + (row.h - SETTINGS_CONTROL_H) / 2.0,
        track_w,
        SETTINGS_CONTROL_H,
    );
    let segments = widths.into_iter().map(place_segment(track)).collect();
    (track, segments)
}

/// 下拉触发器随当前值伸缩，右缘对齐 `row.right() - SETTINGS_INSET`，并为该行的名称留出空间。
fn popup_rect(row: Rect, value_w: f32, label_w: Option<f32>) -> Rect {
    let right = row.right() - SETTINGS_INSET;
    let reserved = label_w.map_or(0.0, |w| 16.0 + w.max(64.0));
    let max_w = (right - row.x - SETTINGS_INSET - reserved).max(0.0);
    let w = if value_w <= 0.0 {
        SETTINGS_CONTROL_H.min(max_w)
    } else {
        (value_w + SETTINGS_POPUP_INSET + SETTINGS_POPUP_ARROW_W + SETTINGS_GLYPH_PAD)
            .ceil()
            .min(max_w)
    };
    Rect::new(
        right - w,
        row.y + (row.h - SETTINGS_CONTROL_H) / 2.0,
        w,
        SETTINGS_CONTROL_H,
    )
}

/// 返回一行中控件的位置：靠右、垂直居中。
pub(super) fn control_rect(
    setting: Setting,
    row: Rect,
    editing: bool,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> Rect {
    let control = setting.control();
    let (w, h) = match control {
        // 整行都可点击，或分段控件由 `compute_segments` 单独计算。
        SettingControl::Search | SettingControl::Segmented => return row,
        SettingControl::Choice => {
            let value_w = measure(SettingsMeasure::Popup(setting));
            // 字体名称与当前字体都较长，允许控件独占下一行。
            let label_w = (!matches!(setting, Setting::QuickFont(_)))
                .then(|| measure(SettingsMeasure::Title(setting.label())));
            return popup_rect(row, value_w, label_w);
        }
        SettingControl::Command => {
            if editing {
                (SETTINGS_FIELD_W, SETTINGS_CONTROL_H)
            } else {
                let value_w = measure(SettingsMeasure::Popup(setting));
                let label_w = measure(SettingsMeasure::Title(setting.label()));
                return popup_rect(row, value_w, Some(label_w));
            }
        }
        SettingControl::CopyValue
            if matches!(
                setting,
                Setting::ImageSavePreview | Setting::ImageLinkPreview
            ) =>
        {
            let title = measure(SettingsMeasure::Title(setting.label()));
            (
                (row.w - title - 2.0 * SETTINGS_INSET - 18.0).max(0.0),
                SETTINGS_CONTROL_H,
            )
        }
        SettingControl::CopyValue if setting == Setting::Version => {
            let version = about_value(setting).unwrap_or_default();
            let text = measure(SettingsMeasure::UiText(&version));
            let width = (text + LINK_ICON_W + VALUE_PADDING).ceil();
            (width.max(SETTINGS_FIELD_W), SETTINGS_CONTROL_H)
        }
        SettingControl::Font
        | SettingControl::Text
        | SettingControl::Link
        | SettingControl::CopyValue => (SETTINGS_FIELD_W, SETTINGS_CONTROL_H),
        SettingControl::Button => {
            let measured = measure(SettingsMeasure::Button(setting));
            let w = if measured > 0.0 {
                (measured + 24.0).ceil().max(SETTINGS_BUTTON_MIN_W)
            } else {
                SETTINGS_BUTTON_W
            };
            (w, SETTINGS_CONTROL_H)
        }
        SettingControl::Switch => (SETTINGS_SWITCH_W, SETTINGS_SWITCH_H),
        SettingControl::Slider => {
            if setting.is_typography_slider() {
                const TYPOGRAPHY_SLIDERS: [Setting; 6] = [
                    Setting::MarkdownFontSize,
                    Setting::BodyFontWeight,
                    Setting::LineHeight,
                    Setting::LetterSpacing,
                    Setting::ContentWidth,
                    Setting::ParagraphSpacing,
                ];
                let max_title = TYPOGRAPHY_SLIDERS
                    .into_iter()
                    .map(|s| {
                        measure(SettingsMeasure::Title(s.label())).ceil()
                            + if s.has_preview() { 32.0 } else { 0.0 }
                    })
                    .fold(110.0_f32, f32::max);
                let room = row.w - SETTINGS_INSET * 2.0 - 16.0 - max_title;
                (room.clamp(180.0, 320.0), SETTINGS_CONTROL_H)
            } else {
                let title = measure(SettingsMeasure::Title(setting.label())).ceil();
                let room = row.w - 2.0 * SETTINGS_INSET - 16.0 - title;
                (room.clamp(160.0, 248.0), SETTINGS_CONTROL_H)
            }
        }
        SettingControl::Stepper => (SETTINGS_STEP_W * 2.0 + SETTINGS_VALUE_W, SETTINGS_CONTROL_H),
    };
    // 长操作按钮可换到说明下方，避免截断上传或清理动作。
    let reserve = if control == SettingControl::Button {
        0.0
    } else {
        80.0
    };
    let w = w.min((row.w - SETTINGS_INSET * 2.0 - reserve).max(0.0));
    // 无边框的纯文本链接和版本号的悬停底色向右多出 `SETTINGS_GLYPH_PAD`，使可见文字右缘与分隔线对齐；
    // 其余带边框控件右缘直接对齐 `row.right() - SETTINGS_INSET`。
    let pad = match control {
        SettingControl::Link | SettingControl::CopyValue => SETTINGS_GLYPH_PAD,
        _ => 0.0,
    };
    Rect::new(
        row.right() - SETTINGS_INSET + pad - w,
        row.y + (row.h - h) / 2.0,
        w,
        h,
    )
}

/// 纯刻度点滑杆：完整凹槽条与滑块中心的移动范围。
pub(crate) struct SliderParts {
    pub bar: Rect,
    pub track: Rect,
}

impl SliderParts {
    pub const THUMB_W: f32 = 22.0;

    pub fn knob_x(&self, fraction: f32) -> f32 {
        self.track.x + self.track.w * fraction.clamp(0.0, 1.0)
    }

    /// 抓住滑块边缘时保留按下点相对圆心的偏移。点在轨道上则直接跳到指针位置。
    pub fn drag_track(&self, x: f32, fraction: f32) -> Rect {
        let grab = x - self.knob_x(fraction);
        let mut track = self.track;
        if grab.abs() <= Self::THUMB_W / 2.0 {
            track.x += grab;
        }
        track
    }

    pub fn new(control: Rect) -> Self {
        let bar = control;
        let half = Self::THUMB_W / 2.0;
        let track = Rect::new(
            bar.x + half,
            control.y,
            (bar.w - Self::THUMB_W).max(1.0),
            control.h,
        );
        Self { bar, track }
    }
}

/// 带刻度的排版滑杆：精致凹槽轨道、滑块中心拖动范围与右侧对齐的两段式数值读数（支持点击内联编辑）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TickSliderParts {
    pub bar: Rect,
    pub track: Rect,
    pub value: Rect,
}

impl TickSliderParts {
    pub const THUMB_W: f32 = 20.0;
    pub const THUMB_H: f32 = 13.0;

    pub fn new(control: Rect) -> Self {
        let value_w = 64.0_f32.min(control.w * 0.36);
        let value = Rect::new(control.right() - value_w, control.y, value_w, control.h);
        let bar = Rect::new(
            control.x,
            control.y,
            (value.x - 10.0 - control.x).max(Self::THUMB_W + 2.0),
            control.h,
        );
        let half = Self::THUMB_W / 2.0;
        let track = Rect::new(
            bar.x + half,
            control.y,
            (bar.w - Self::THUMB_W).max(1.0),
            control.h,
        );
        Self { bar, track, value }
    }

    pub fn knob_x(&self, fraction: f32) -> f32 {
        self.track.x + self.track.w * fraction.clamp(0.0, 1.0)
    }

    /// 抓住滑块边缘时保留按下点相对圆心的偏移。点在轨道其他位置时直接跳到指针位置。
    pub fn drag_track(&self, x: f32, fraction: f32) -> Rect {
        let grab = x - self.knob_x(fraction);
        let mut track = self.track;
        if grab.abs() <= Self::THUMB_W / 2.0 {
            track.x += grab;
        }
        track
    }
}

/// 加减控件：左右两个按钮，中间是数值。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepperParts {
    /// 左侧的减号按钮。
    pub minus: Rect,
    /// 中间显示数值的区域。
    pub value: Rect,
    /// 右侧的加号按钮。
    pub plus: Rect,
}

impl StepperParts {
    /// 根据控件的矩形 `control` 计算减号、数值和加号的位置。
    pub fn new(control: Rect) -> StepperParts {
        let minus = Rect::new(control.x, control.y, SETTINGS_STEP_W, control.h);
        let plus = Rect::new(
            control.right() - SETTINGS_STEP_W,
            control.y,
            SETTINGS_STEP_W,
            control.h,
        );
        let value = Rect::new(
            minus.right(),
            control.y,
            (plus.x - minus.right()).max(0.0),
            control.h,
        );
        StepperParts { minus, value, plus }
    }
}
