//! 外观设置页「主题」顶栏动作按钮布局。

use plinth_i18n::t;
use plinth_render::Rect;

pub(crate) const BAR_H: f32 = 28.0;
pub(crate) const BAR_GAP: f32 = 8.0;
pub(crate) const BAR_BOTTOM_GAP: f32 = 10.0;
pub(crate) const BAR_MIN_BTN_W: f32 = 52.0;
pub(crate) const BAR_BTN_PAD_X: f32 = 24.0;

/// 外观页「主题」标题下方的一行操作按钮布局。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThemeBarLayout {
    pub shuffle: Rect,
    pub studio: Rect,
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
    let studio = take(t!("settings-theme-studio-btn"));
    let save = (mixer_active && native).then(|| take(t!("settings-theme-mix-save")));
    let reset = mixer_active.then(|| take(t!("settings-theme-mix-reset")));
    let install = native.then(|| take(t!("settings-install-theme")));

    *y = top + BAR_H + BAR_BOTTOM_GAP;
    ThemeBarLayout {
        shuffle,
        studio,
        save,
        reset,
        install,
        open_dir,
    }
}
