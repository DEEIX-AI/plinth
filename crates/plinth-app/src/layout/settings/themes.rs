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
    pub install: Option<Rect>,
    pub open_dir: Option<Rect>,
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

    let open_dir = native.then(|| {
        let w = btn_w(t!("settings-themes-open"), measure).min(group_w);
        Rect::new(x + group_w - w, top, w, BAR_H)
    });
    let left_limit = open_dir.map_or(x + group_w, |r| (r.x - BAR_GAP).max(x));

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
    let install = native.then(|| take(t!("settings-install-theme")));

    *y = top + BAR_H + BAR_BOTTOM_GAP;
    ThemeBarLayout {
        shuffle,
        save,
        reset,
        install,
        open_dir,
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

pub(crate) const SWATCH_HEIGHT: f32 = 38.0;
const SWATCH_COUNT: usize = 10;

/// Samples are suggestions. The same field accepts any six-digit RGB value.
impl ColorRole {
    pub fn samples(self, dark: bool) -> [u32; SWATCH_COUNT] {
        match (self, dark) {
            (Self::Background, false) => [
                0xffffff, 0xf8f8f8, 0xf3f4f6, 0xfaf7f0, 0xf5efdf, 0xf9f1ed, 0xf7f0f5, 0xf3f1fc,
                0xeff5fb, 0xeff6f0,
            ],
            (Self::Background, true) => [
                0x09090b, 0x151515, 0x222326, 0x292621, 0x2d2622, 0x2c2226, 0x272132, 0x1c2030,
                0x152432, 0x142824,
            ],
            (Self::Foreground, false) => [
                0x0a0a0c, 0x222222, 0x353535, 0x484848, 0x463727, 0x512d38, 0x452f55, 0x30375a,
                0x233c50, 0x244b40,
            ],
            (Self::Foreground, true) => [
                0xffffff, 0xf0f0ef, 0xe1e1e3, 0xc2c4ca, 0xeee3c9, 0xf6dce2, 0xebdaf8, 0xdce1ff,
                0xd3e6f7, 0xd2e9de,
            ],
            (Self::Accent, false) => [
                0x48484c, 0xb04440, 0xb65a1b, 0x906812, 0x35764e, 0x137a79, 0x3673b2, 0x505aca,
                0x8851ba, 0xb34177,
            ],
            (Self::Accent, true) => [
                0xdddddf, 0xff8982, 0xf4a262, 0xe7c470, 0x79ca90, 0x65ccc5, 0x76b5fc, 0x9ca5ff,
                0xc8a0fa, 0xf693bf,
            ],
        }
    }
}

/// Drawing and hit testing use the same bounds, including the spacing between dots.
pub(crate) fn swatches(row: Rect) -> impl Iterator<Item = (Option<usize>, Rect)> {
    let area = row.inset(crate::theme::SETTINGS_INSET, 0.0);
    let reset = 58.0_f32.min(area.w);
    let slot = ((area.w - reset) / SWATCH_COUNT as f32).clamp(0.0, 33.0);
    let y = row.bottom() - SWATCH_HEIGHT;
    (0..=SWATCH_COUNT).map(move |i| {
        if i == SWATCH_COUNT {
            (None, Rect::new(area.right() - reset, y, reset, 30.0))
        } else {
            (Some(i), Rect::new(area.x + slot * i as f32, y, slot, 30.0))
        }
    })
}
