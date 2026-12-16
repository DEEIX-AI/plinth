//! 外观设置页的主题操作按钮和配色选择器布局。

use plinth_i18n::t;
use plinth_render::Rect;

/// 同一张色板中的三种用途，也决定配置读写与色样预览的顺序。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorRole {
    Background,
    Foreground,
    Accent,
}

impl ColorRole {
    pub const ALL: [Self; 3] = [Self::Background, Self::Foreground, Self::Accent];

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

/// 第一项沿用主题原色，最后一格为微调入口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteSample {
    Theme,
    Sand,
    Forest,
    Lake,
    Iris,
    Rose,
}

impl PaletteSample {
    pub const ALL: [Self; 6] = [
        Self::Theme,
        Self::Sand,
        Self::Forest,
        Self::Lake,
        Self::Iris,
        Self::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => t!("settings-theme-option-default"),
            Self::Sand => t!("settings-palette-sand"),
            Self::Forest => t!("settings-palette-forest"),
            Self::Lake => t!("settings-palette-lake"),
            Self::Iris => t!("settings-palette-iris"),
            Self::Rose => t!("settings-palette-rose"),
        }
    }

    pub fn colors(self, dark: bool) -> Option<[u32; 3]> {
        Some(match (self, dark) {
            (Self::Theme, _) => return None,
            (Self::Sand, false) => [0xfaf5e9, 0x463727, 0xa15c20],
            (Self::Sand, true) => [0x29251f, 0xf1e4cc, 0xe8b664],
            (Self::Forest, false) => [0xeff6f0, 0x223e34, 0x297655],
            (Self::Forest, true) => [0x172923, 0xd6eae0, 0x78c9a2],
            (Self::Lake, false) => [0xeff5fb, 0x233c50, 0x266ca9],
            (Self::Lake, true) => [0x152432, 0xd3e6f7, 0x79b9fc],
            (Self::Iris, false) => [0xf3f1fc, 0x392f54, 0x7551ba],
            (Self::Iris, true) => [0x262137, 0xe7dff8, 0xb9a2ff],
            (Self::Rose, false) => [0xfbf1f2, 0x502d39, 0xae405f],
            (Self::Rose, true) => [0x302127, 0xf6dce2, 0xf48fa9],
        })
    }
}

/// Hit areas include the spacing between the palette previews.
pub(crate) fn palette_tiles(control: Rect) -> [Rect; PaletteSample::ALL.len() + 1] {
    let width = control.w / (PaletteSample::ALL.len() + 1) as f32;
    std::array::from_fn(|i| Rect::new(control.x + i as f32 * width, control.y, width, control.h))
}

const SWATCH_COUNT: usize = 10;

/// Samples are suggestions. The same field accepts any six-digit RGB value.
impl ColorRole {
    pub(crate) fn samples(self, dark: bool) -> [u32; SWATCH_COUNT] {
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

/// The compact picker floats above the existing rows. It never changes scroll height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerPart {
    Plane,
    Hue,
    Preset(usize),
    Role(ColorRole),
    Hex,
    Reset,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColorPanel {
    pub card: Rect,
    pub tabs: Rect,
    pub plane: Rect,
    pub hex: Rect,
    pub hue: Rect,
    rows: usize,
    pub reset: Rect,
}

impl ColorPanel {
    pub(crate) fn attached(body: Rect, anchor: Rect) -> Option<Self> {
        const GAP: f32 = 5.0;
        const PAD: f32 = 10.0;
        let bounds = body.inset(5.0, 5.0);
        if anchor.intersect(body).h < anchor.h * 0.5 || bounds.w < 80.0 {
            return None;
        }
        let above = anchor.y - bounds.y - GAP;
        let below = bounds.bottom() - anchor.bottom() - GAP;
        let w = 266.0_f32.min(bounds.w);
        let rows = if w < 190.0 { 2 } else { 1 };
        let height = 244.0 + 21.0 * rows as f32;
        let upward = below < height && above > below;
        // On very short windows the popup can cover the trigger, but all controls stay reachable.
        let h = height.min(above.max(below).max(184.0)).min(bounds.h);
        if h < 144.0 {
            return None;
        }
        let x = (anchor.right() - w).clamp(bounds.x, (bounds.right() - w).max(bounds.x));
        let y = if upward {
            anchor.y - GAP - h
        } else {
            anchor.bottom() + GAP
        }
        .clamp(bounds.y, (bounds.bottom() - h).max(bounds.y));
        let card = Rect::new(x, y, w, h);
        let inner = card.inset(PAD, PAD);
        let tabs = Rect::new(inner.x, inner.y, inner.w, 28.0);
        let hex = Rect::new(
            inner.x,
            inner.bottom() - 26.0,
            112.0_f32.min(inner.w * 0.65),
            26.0,
        );
        let reset_w = 52.0_f32.min(inner.w * 0.35);
        let reset = Rect::new(inner.right() - reset_w, hex.y, reset_w, hex.h);
        let plane_y = tabs.bottom() + 10.0;
        // Reserve the hue strip (12), gaps around it (10 + 7) and a footer gap (8).
        let room = hex.y - plane_y - 37.0;
        let swatch_h = (21.0 * rows as f32).min(room * 0.65);
        let plane = Rect::new(inner.x, plane_y, inner.w, room - swatch_h);
        let hue = Rect::new(inner.x, plane.bottom() + 10.0, inner.w, 12.0);
        Some(Self {
            card,
            tabs,
            plane,
            hue,
            rows,
            hex,
            reset,
        })
    }

    pub(crate) fn roles(self) -> [Rect; 3] {
        let w = (self.tabs.w - super::controls::segment_gaps(3)) / 3.0;
        [w; 3].map(super::controls::place_segment(self.tabs))
    }

    /// Adjacent hit boxes include the narrow gap between the visible color chips.
    pub(crate) fn swatches(self) -> impl ExactSizeIterator<Item = Rect> {
        let cols = SWATCH_COUNT / self.rows;
        let width = (self.hue.w + 4.0) / cols as f32;
        let top = self.hue.bottom() + 7.0;
        let height = (self.hex.y - 8.0 - top) / self.rows as f32;
        (0..SWATCH_COUNT).map(move |i| {
            Rect::new(
                self.hue.x - 2.0 + (i % cols) as f32 * width,
                top + (i / cols) as f32 * height,
                width,
                height,
            )
        })
    }

    pub(crate) fn hit(self, x: f32, y: f32) -> Option<PickerPart> {
        if let Some(i) = self.roles().iter().position(|r| r.contains(x, y)) {
            return Some(PickerPart::Role(ColorRole::ALL[i]));
        }
        if self.hex.contains(x, y) {
            return Some(PickerPart::Hex);
        }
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
        } else if let Some(index) = self.swatches().position(|rect| rect.contains(x, y)) {
            PickerPart::Preset(index)
        } else {
            PickerPart::Body
        })
    }
}

#[test]
fn picker_presets_are_reachable_above_and_below_on_narrow_panels() {
    for width in [176.0, 420.0] {
        let body = Rect::new(0.0, 0.0, width, 400.0);
        for y in [18.0, 182.0, 345.0] {
            let panel =
                ColorPanel::attached(body, Rect::new(width - 120.0, y, 110.0, 28.0)).unwrap();
            assert_eq!(panel.swatches().len(), SWATCH_COUNT);
            for (role, r) in ColorRole::ALL.into_iter().zip(panel.roles()) {
                assert_eq!(
                    panel.hit(r.x + r.w / 2.0, r.y + r.h / 2.0),
                    Some(PickerPart::Role(role))
                );
            }
            assert!(panel.card.y >= 0.0 && panel.card.bottom() <= body.bottom());
            for (i, hit) in panel.swatches().enumerate() {
                assert!(hit.y > panel.hue.bottom() && hit.bottom() < panel.hex.y);
                assert!(hit.x > panel.card.x && hit.right() < panel.card.right());
                assert_eq!(
                    panel.hit(hit.x + hit.w / 2.0, hit.y + hit.h / 2.0),
                    Some(PickerPart::Preset(i))
                );
            }
        }
    }
}
