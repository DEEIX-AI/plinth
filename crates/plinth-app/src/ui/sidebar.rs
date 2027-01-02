//! 侧栏图标的交互配色。
use crate::theme::{Palette, TintTier};
use plinth_render::Color;
use plinth_theme::{ColorPair, InteractionColors};

/// 空闲图标透明，工具栏按钮按主题响应悬停和按下。
pub(crate) fn toolbar(p: &Palette, idle: Color) -> InteractionColors {
    let mut colors = p.controls().ghost;
    colors.normal = ColorPair {
        foreground: idle,
        background: idle.alpha(0.),
    };
    colors.hover.foreground = p.text;
    colors.pressed.foreground = p.text;
    colors.disabled = ColorPair {
        foreground: p.text_dim,
        background: idle.alpha(0.),
    };
    colors
}

/// 右栏工具可能位于不透明度不同的底面，按真实底色校准图标对比度。
pub(crate) fn toolbar_on(p: &Palette, bg: Color) -> InteractionColors {
    let mut colors = toolbar(p, p.chrome_icon());
    for pair in [&mut colors.normal, &mut colors.hover, &mut colors.pressed] {
        *pair = ColorPair::on(bg, pair.background, pair.foreground);
    }
    colors
}

/// 只淡化选中项，不画整条底槽、边线和投影。文字分段选择使用 `SegmentStyle`。
pub(crate) fn flat_tab(p: &Palette, opacity: f32) -> InteractionColors {
    let idle = p.chrome_icon();
    let mut colors = toolbar(p, idle);
    if opacity > 0. {
        let tint = p.tint_neutral(TintTier::Soft);
        let fill = tint.alpha(tint.a * opacity);
        colors.normal = ColorPair {
            background: fill,
            foreground: p
                .text
                .mix(idle, opacity)
                .alpha(idle.a + (p.text.a - idle.a) * opacity),
        };
        colors.hover.background = fill;
    }
    colors
}
