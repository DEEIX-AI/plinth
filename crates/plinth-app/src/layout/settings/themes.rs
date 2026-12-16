//! 外观设置页的主题操作按钮和配色选择器布局。

use plinth_i18n::t;
use plinth_render::Rect;

/// 普通外观设置只开放三个独立颜色，其余控件色随它们派生。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorRole {
    Background,
    Foreground,
    Accent,
}

impl ColorRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Background => t!("settings-color-background"),
            Self::Foreground => t!("settings-color-foreground"),
            Self::Accent => t!("settings-color-accent"),
        }
    }
}

pub(crate) const BAR_H: f32 = 28.0;
pub(crate) const BAR_GAP: f32 = 8.0;
pub(crate) const BAR_BOTTOM_GAP: f32 = 10.0;
pub(crate) const BAR_MIN_BTN_W: f32 = 52.0;
pub(crate) const BAR_BTN_PAD_X: f32 = 24.0;

/// 色样区中的可点击操作。只有旧配置中仍有全局强调色时才显示复位入口。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorwayAction {
    Select(usize),
    Customize,
    ResetAccent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColorwayStrip {
    presets: usize,
    reset_accent: bool,
}

impl ColorwayStrip {
    const SLOT: f32 = 30.0;

    pub(crate) fn new(alternatives: usize, reset_accent: bool) -> Self {
        Self {
            presets: alternatives + 1,
            reset_accent,
        }
    }

    /// 名称区始终留在左边。窄窗口按行折回，末行仍靠右对齐。
    pub(crate) fn layout(self, row: Rect, label_width: f32) -> ColorwayParts {
        use crate::theme::{SETTINGS_INSET, SETTINGS_ROW_TALL};
        let inner = (row.w - 2.0 * SETTINGS_INSET).max(0.0);
        let available = (inner - label_width.max(90.0) - 16.0)
            .max(Self::SLOT)
            .min(inner);
        let count = self.presets + 1 + usize::from(self.reset_accent);
        let cols = ((available / Self::SLOT) as usize).clamp(1, count);
        let rows = count.div_ceil(cols);
        let width = (cols as f32 * Self::SLOT).min(available);
        let height = rows as f32 * Self::SLOT;
        let row_height = SETTINGS_ROW_TALL.max(height + 12.0);
        let control = Rect::new(
            row.right() - SETTINGS_INSET - width,
            row.y + (row_height - height) * 0.5,
            width,
            height,
        );
        ColorwayParts {
            control,
            row_height,
            strip: self,
            cols,
            count,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColorwayParts {
    pub(crate) control: Rect,
    pub(crate) row_height: f32,
    strip: ColorwayStrip,
    cols: usize,
    count: usize,
}

impl ColorwayParts {
    pub(crate) fn buttons(self) -> impl ExactSizeIterator<Item = (ColorwayAction, Rect)> {
        let slot = ColorwayStrip::SLOT;
        (0..self.count).map(move |i| {
            let action = if i < self.strip.presets {
                ColorwayAction::Select(i)
            } else if self.strip.reset_accent && i == self.strip.presets {
                ColorwayAction::ResetAccent
            } else {
                ColorwayAction::Customize
            };
            let n = self.cols.min(self.count - i / self.cols * self.cols);
            let width = slot.min(self.control.w);
            let x = self.control.right() - (n - i % self.cols) as f32 * width;
            let y = self.control.y + (i / self.cols) as f32 * slot;
            (action, Rect::new(x, y, width, slot))
        })
    }

    pub(crate) fn button(self, action: ColorwayAction) -> Option<Rect> {
        self.buttons().find(|(a, _)| *a == action).map(|(_, r)| r)
    }

    pub(crate) fn at(self, x: f32, y: f32) -> Option<ColorwayAction> {
        self.buttons()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(a, _)| a)
    }
}

/// 外观页「主题」标题下方的一行操作按钮布局。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThemeBarLayout {
    pub shuffle: Rect,
    pub save: Option<Rect>,
    pub reset: Option<Rect>,
}

/// 在 `(x, *y)` 处计算顶部一排主题按钮，并将 `*y` 推进到卡片顶部。
pub(crate) fn compute(
    x: f32,
    y: &mut f32,
    group_w: f32,
    mixer_active: bool,
    native: bool,
    measure: &mut dyn FnMut(&str) -> f32,
) -> ThemeBarLayout {
    let top = *y + 2.0;
    let btn_w = |label: &str, measure: &mut dyn FnMut(&str) -> f32| {
        (measure(label) + BAR_BTN_PAD_X).max(BAR_MIN_BTN_W)
    };

    let left_limit = x + group_w;
    let mut cx = x;
    let mut take = |label: &str| -> Rect {
        let w = btn_w(label, measure).min((left_limit - cx).max(0.0));
        let rect = Rect::new(cx, top, w, BAR_H);
        cx += w + BAR_GAP;
        rect
    };

    let shuffle = take(t!("settings-theme-mix-shuffle"));
    let save = (mixer_active && native).then(|| take(t!("settings-theme-mix-save")));
    let reset = mixer_active.then(|| take(t!("settings-theme-mix-reset")));

    *y = top + BAR_H + BAR_BOTTOM_GAP;
    ThemeBarLayout {
        shuffle,
        save,
        reset,
    }
}

#[test]
fn colorways_wrap_without_losing_or_overlapping_actions() {
    for width in [200.0, 280.0, 380.0, 530.0] {
        for count in [1, 4, 8, 9] {
            let parts =
                ColorwayStrip::new(count - 1, true).layout(Rect::new(8.0, 5.0, width, 40.0), 80.0);
            assert_eq!(parts.buttons().len(), count + 2);
            assert_eq!(parts.buttons().last().unwrap().0, ColorwayAction::Customize);
            for (action, r) in parts.buttons() {
                assert!(r.x >= parts.control.x && r.right() <= parts.control.right());
                assert!(r.y >= parts.control.y && r.bottom() <= parts.control.bottom());
                assert_eq!(parts.at(r.x + r.w / 2.0, r.y + r.h / 2.0), Some(action));
            }
        }
    }
}

#[test]
fn wrapped_palette_buttons_stay_in_the_row_and_keep_their_actions() {
    let rect = Rect::new(15.0, 80.0, 245.0, 40.0);
    let parts = ColorwayStrip::new(7, true).layout(rect, 90.0);
    assert!(parts.row_height > crate::theme::SETTINGS_ROW_TALL);
    assert_eq!(parts.buttons().len(), 10);
    for (action, button) in parts.buttons() {
        assert!(button.x >= rect.x + 90.0 && button.right() <= rect.right());
        assert!(button.y >= rect.y && button.bottom() <= rect.y + parts.row_height);
        assert_eq!(
            parts.at(button.x + button.w / 2.0, button.y + button.h / 2.0),
            Some(action)
        );
    }
    assert_eq!(parts.buttons().last().unwrap().0, ColorwayAction::Customize);
}

/// The compact picker floats above the existing rows. It never changes scroll height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerPart {
    Plane,
    Hue,
    Reset,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColorPanel {
    pub card: Rect,
    pub plane: Rect,
    pub hue: Rect,
    pub reset: Rect,
}

impl ColorPanel {
    pub(crate) fn attached(body: Rect, anchor: Rect) -> Option<Self> {
        const GAP: f32 = 5.0;
        const PAD: f32 = 10.0;
        const HEIGHT: f32 = 174.0;
        let bounds = body.inset(5.0, 5.0);
        if anchor.intersect(body).h < anchor.h * 0.5 || bounds.w < 80.0 {
            return None;
        }
        let above = anchor.y - bounds.y - GAP;
        let below = bounds.bottom() - anchor.bottom() - GAP;
        let upward = below < HEIGHT && above > below;
        let h = HEIGHT.min(above.max(below));
        if h < 68.0 {
            return None;
        }
        let w = 222.0_f32.min(bounds.w);
        let x = (anchor.right() - w).clamp(bounds.x, (bounds.right() - w).max(bounds.x));
        let y = if upward {
            anchor.y - GAP - h
        } else {
            anchor.bottom() + GAP
        };
        let card = Rect::new(x, y, w, h);
        let inner = card.inset(PAD, PAD);
        let plane = Rect::new(inner.x, inner.y, inner.w, inner.h - 22.0);
        let hue = Rect::new(inner.x, inner.bottom() - 12.0, inner.w, 12.0);
        let reset = Rect::new(anchor.x - 62.0, anchor.y, 56.0, anchor.h);
        Some(Self {
            card,
            plane,
            hue,
            reset,
        })
    }

    pub(crate) fn hit(self, x: f32, y: f32) -> Option<PickerPart> {
        if self.reset.contains(x, y) {
            return Some(PickerPart::Reset);
        }
        if !self.card.contains(x, y) {
            return None;
        }
        Some(if self.plane.inset(-5.0, -5.0).contains(x, y) {
            PickerPart::Plane
        } else if self.hue.inset(-5.0, -5.0).contains(x, y) {
            PickerPart::Hue
        } else {
            PickerPart::Body
        })
    }
}
