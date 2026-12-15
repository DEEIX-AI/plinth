//! 外观设置页的主题操作按钮和配色选择器布局。

use plinth_i18n::t;
use plinth_render::Rect;

pub(crate) const BAR_H: f32 = 28.0;
pub(crate) const BAR_GAP: f32 = 8.0;
pub(crate) const BAR_BOTTOM_GAP: f32 = 10.0;
pub(crate) const BAR_MIN_BTN_W: f32 = 52.0;
pub(crate) const BAR_BTN_PAD_X: f32 = 24.0;

/// 配色选项包含基础配色。空间不足时整组色样收进下拉菜单。
#[derive(Clone, Copy)]
pub(crate) struct ColorwayStrip {
    count: usize,
}

impl ColorwayStrip {
    const SLOT: f32 = 30.0;
    const GAP: f32 = 6.0;
    const MIN_MENU_WIDTH: f32 = 62.0;

    pub(crate) fn new(alternatives: usize) -> Self {
        Self {
            count: if alternatives == 0 {
                0
            } else {
                alternatives + 1
            },
        }
    }

    pub(crate) fn width(self) -> f32 {
        self.count as f32 * Self::SLOT
    }

    pub(crate) fn layout(self, control: Rect) -> Option<ColorwayParts> {
        let width = self.width();
        if self.count == 0 || control.w < width + Self::GAP + Self::MIN_MENU_WIDTH {
            return None;
        }
        let menu = Rect::new(
            control.x,
            control.y,
            control.w - width - Self::GAP,
            control.h,
        );
        Some(ColorwayParts {
            menu,
            count: self.count,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ColorwayParts {
    pub(crate) menu: Rect,
    count: usize,
}

impl ColorwayParts {
    pub(crate) fn swatches(self) -> impl ExactSizeIterator<Item = Rect> {
        let start = self.menu.right() + ColorwayStrip::GAP;
        (0..self.count).map(move |i| {
            Rect::new(
                start + i as f32 * ColorwayStrip::SLOT,
                self.menu.y,
                ColorwayStrip::SLOT,
                self.menu.h,
            )
        })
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
fn colorways_switch_to_a_single_menu_when_any_swatch_would_be_clipped() {
    let rect = |width| Rect::new(12.0, 24.0, width, 30.0);
    assert!(ColorwayStrip::new(0).layout(rect(600.0)).is_none());
    for count in [4, 8] {
        let strip = ColorwayStrip::new(count - 1);
        let width = strip.width() + 68.0;
        assert!(strip.layout(rect(width - 1.0)).is_none());
        let parts = strip.layout(rect(width)).unwrap();
        assert_eq!(parts.swatches().len(), count);
        assert_eq!(parts.swatches().next().unwrap().x, parts.menu.right() + 6.0);
        assert_eq!(
            parts.swatches().last().unwrap().right(),
            rect(width).right()
        );
    }
}
