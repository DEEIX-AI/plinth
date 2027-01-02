//! 将主题清单中的可选覆盖与 Plinth 的工作区默认值合并。尺寸单位均为逻辑像素。

use super::{CARD_MARGIN, Color, Palette, RADIUS_ISLAND};
use plinth_theme::{ThemeLayout, ThemeVariant};

/// 系统标题栏和卡片圆角按相同的窗口坐标采样工作区渐变。
pub(crate) fn backdrop_color_at(
    bg: plinth_theme::Backdrop,
    window: plinth_render::Rect,
    x: f32,
    y: f32,
) -> Color {
    let (dx, cos) = bg.angle.to_radians().sin_cos();
    let dy = -cos;
    let t = ((x - window.x - window.w * 0.5) * dx + (y - window.y - window.h * 0.5) * dy)
        / (window.w * dx.abs() + window.h * dy.abs()).max(1.0)
        + 0.5;
    let [a, b, c] = bg.stops;
    let under = if t < bg.middle {
        b.mix(a, t.max(0.0) / bg.middle)
    } else {
        c.mix(b, (t.min(1.0) - bg.middle) / (1.0 - bg.middle))
    };
    let d = ((x - window.x) / window.w.max(1.0)).hypot((y - window.y) / window.h.max(1.0));
    bg.glow.map_or(under, |g| {
        g.mix(
            under,
            g.a * (1.0 - d / std::f32::consts::SQRT_2 / bg.reach).max(0.0),
        )
    })
}

/// 编辑卡片随侧栏一起展开，宽度和位置取整，圆角连续过渡。
pub(crate) struct WritingSurface {
    pub(crate) insets: [f32; 4],
    pub(crate) gap: f32,
    pub(crate) radius: f32,
}

impl WritingSurface {
    pub(crate) fn is_inset(&self) -> bool {
        self.radius > 0. || self.gap > 0. || self.insets != [0.; 4]
    }

    pub(crate) fn at(layout: &ThemeLayout, progress: f32) -> Self {
        let frame = layout.window_frame.unwrap_or_default();
        let scale = progress.clamp(0.0, 1.0);
        let default_inset = match frame {
            plinth_theme::WindowFrame::Islands => CARD_MARGIN,
            plinth_theme::WindowFrame::Docked | plinth_theme::WindowFrame::Classic => 0.0,
        };
        let default_radius = match frame {
            plinth_theme::WindowFrame::Islands => RADIUS_ISLAND,
            plinth_theme::WindowFrame::Docked | plinth_theme::WindowFrame::Classic => 0.0,
        };
        let base_inset = layout.surface_inset.map_or(default_inset, f32::from);
        let raw_insets = layout
            .surface_insets
            .map(|arr| arr.map(f32::from))
            .unwrap_or([base_inset; 4]);
        let insets = raw_insets.map(|v| (v * scale).round());
        let radius = layout.surface_radius.map_or(default_radius, f32::from) * scale;
        Self {
            insets,
            gap: (f32::from(layout.surface_gap.unwrap_or(0)) * scale).round(),
            radius,
        }
    }
}

/// 文件树当前行的外观，常规悬停和拖动焦点有各自的状态色。
pub(crate) struct TreeSelectionStyle {
    pub(crate) inset: f32,
    pub(crate) radius: f32,
    pub(crate) fill: Color,
    pub(crate) shadow: Option<Color>,
}

impl TreeSelectionStyle {
    pub(crate) const ROW_INSET: f32 = 8.0;
    pub(crate) const DEFAULT_RADIUS: f32 = 5.0;

    pub(crate) fn resolve(
        layout: &ThemeLayout,
        variant: &ThemeVariant,
        palette: &Palette,
        sidebar: Color,
        translucent: bool,
    ) -> Self {
        let fill = variant.tree_selection_fill(palette, sidebar, translucent);
        let shadow = layout.tree_selection_shadow.unwrap_or(false);
        Self {
            inset: layout
                .tree_selection_inset
                .map_or(Self::ROW_INSET, f32::from),
            radius: layout.tree_radius.map_or(Self::DEFAULT_RADIUS, f32::from),
            fill,
            shadow: shadow.then(|| palette.shadow.alpha(if palette.dark { 0.25 } else { 0.06 })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_selection_allows_square_inset_rows_and_shadows_without_a_gradient() {
        let theme = plinth_theme::Theme::default();
        let mut variant = theme.variant(false).unwrap().clone();
        let palette = Palette::for_dark(false);
        let fill = Color::hex(0x213346);
        variant.tree_selected_bg = Some(fill);
        let mut layout = ThemeLayout {
            tree_radius: Some(0),
            tree_selection_inset: Some(11),
            tree_selection_shadow: Some(true),
            ..Default::default()
        };
        for translucent in [true, false] {
            let style = TreeSelectionStyle::resolve(
                &layout,
                &variant,
                palette,
                palette.sidebar_bg,
                translucent,
            );
            assert_eq!((style.inset, style.radius, style.fill), (11.0, 0.0, fill));
            assert!(style.shadow.is_some());
        }
        layout.tree_radius = Some(9);
        layout.tree_selection_inset = Some(0);
        layout.tree_selection_shadow = Some(false);
        let style =
            TreeSelectionStyle::resolve(&layout, &variant, palette, palette.sidebar_bg, false);
        assert_eq!((style.inset, style.radius, style.fill), (0.0, 9.0, fill));
        assert!(style.shadow.is_none());
    }

    #[test]
    fn square_rows_keep_the_default_inset_unless_explicitly_overridden() {
        let theme = plinth_theme::Theme::default();
        let variant = theme.variant(false).unwrap();
        let palette = Palette::for_dark(false);
        let layout = ThemeLayout {
            tree_radius: Some(0),
            ..Default::default()
        };
        let style =
            TreeSelectionStyle::resolve(&layout, variant, palette, palette.sidebar_bg, false);
        assert_eq!(
            (style.inset, style.radius),
            (TreeSelectionStyle::ROW_INSET, 0.0)
        );
        assert!(style.shadow.is_none());
    }
}
