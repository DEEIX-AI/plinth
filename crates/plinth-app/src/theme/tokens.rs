//! 语义化设计 Token 阶梯（阴影、柔和底色、同心圆角派生）。
//!
//! 集中管理页面壳层与组件通用的视觉层级参数，避免在各 `view/` 文件中散落硬编码的
//! `(blur, offset_y, alpha)` 阴影数字、手写深浅色 `.alpha(...)` 以及局部 `CARD_RADIUS` 常量。

use plinth_render::Color;

use super::Palette;

/// 单层投影的完整参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ShadowSpec {
    pub blur: f32,
    pub offset_y: f32,
    pub color: Color,
}

/// 页面壳层与浮层的统一阴影层级（按海拔从低到高排列）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShadowLevel {
    /// 吸顶标题、滚动分界线等单侧边缘投影（`blur: 6, offset_y: 0`）。
    Edge,
    /// 悬浮微胶囊、正文浮条、侧栏选中项等轻度抬升（`blur: 4, offset_y: 1`）。
    Subtle,
    /// 拖拽浮起的标签页与终端标签（`blur: 6, offset_y: 2`）。
    Lift,
    /// 紧凑提示气泡（`blur: 8, offset_y: 2`）。
    Tooltip,
    /// ⌘P 快速打开面板的轻柔投影（`blur: 10, offset_y: 2`）。
    QuickOpen,
    /// 预览悬浮工具栏、局部弹出层（`blur: 12, offset_y: 4`）。
    Popover,
    /// 模态对话框、设置卡片、菜单、字体面板等高层浮层（`blur: 16, offset_y: 4`）。
    Dialog,
    /// 媒体查看器等全屏前景浮层（`blur: 20, offset_y: 6`）。
    Media,
}

/// 语义柔和底色（Tonal Fill）的四档强度阶梯，自动按浅色 / 深色主题校准不透明度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TintTier {
    /// 静止态低存在感底色（如非当前工作区图标底座、启动页搜索触发条常态）。
    Subtle,
    /// 常态可辨识底色（如已置顶图标、选中过滤标签、当前项图标底座）。
    Soft,
    /// 悬停态底色。
    Hover,
    /// 按下态底色。
    #[allow(
        dead_code,
        reason = "complete 4-tier tint scale reserved for pressed states"
    )]
    Active,
}

impl Palette {
    /// 解析指定海拔层级的单层阴影参数。
    pub(crate) fn shadow_spec(&self, level: ShadowLevel) -> ShadowSpec {
        let black = Color::hex(0x000000);
        match level {
            ShadowLevel::Edge => ShadowSpec {
                blur: 6.0,
                offset_y: 0.0,
                color: self.shadow,
            },
            ShadowLevel::Subtle => ShadowSpec {
                blur: 4.0,
                offset_y: 1.0,
                color: self.floating_pill_shadow(1.0),
            },
            ShadowLevel::Lift => ShadowSpec {
                blur: 6.0,
                offset_y: 2.0,
                color: black.alpha(if self.dark { 0.28 } else { 0.08 }),
            },
            ShadowLevel::Tooltip => ShadowSpec {
                blur: 8.0,
                offset_y: 2.0,
                color: black.alpha(if self.dark { 0.45 } else { 0.14 }),
            },
            ShadowLevel::QuickOpen => ShadowSpec {
                blur: 10.0,
                offset_y: 2.0,
                color: self.shadow.alpha(self.shadow.a * 0.4),
            },
            ShadowLevel::Popover => ShadowSpec {
                blur: 12.0,
                offset_y: 4.0,
                color: self.shadow,
            },
            ShadowLevel::Dialog => ShadowSpec {
                blur: plinth_cpui::CARD_SHADOW_BLUR,
                offset_y: plinth_cpui::CARD_SHADOW_OFFSET_Y,
                color: self.shadow,
            },
            ShadowLevel::Media => ShadowSpec {
                blur: 20.0,
                offset_y: 6.0,
                color: self.shadow,
            },
        }
    }

    /// 抽屉、浮出大纲卡片等双层阴影（接触影 + 环境扩散影）。
    pub(crate) fn sheet_shadows(&self) -> [ShadowSpec; 2] {
        let black = Color::hex(0x000000);
        [
            ShadowSpec {
                blur: 4.0,
                offset_y: 1.0,
                color: black.alpha(if self.dark { 0.24 } else { 0.045 }),
            },
            ShadowSpec {
                blur: 18.0,
                offset_y: 4.0,
                color: black.alpha(if self.dark { 0.38 } else { 0.085 }),
            },
        ]
    }

    /// 滑块圆钮双层实体阴影（环境影 + 贴边接触影）。
    pub(crate) fn knob_shadows(&self) -> [ShadowSpec; 2] {
        let black = Color::hex(0x000000);
        [
            ShadowSpec {
                blur: 4.5,
                offset_y: 1.5,
                color: black.alpha(if self.dark { 0.44 } else { 0.14 }),
            },
            ShadowSpec {
                blur: 1.5,
                offset_y: 0.5,
                color: black.alpha(if self.dark { 0.30 } else { 0.10 }),
            },
        ]
    }

    /// 中性柔和色块（基于当前主题墨色透明叠加，自动区分深浅主题）。
    pub(crate) fn tint_neutral(&self, tier: TintTier) -> Color {
        let alpha = match (self.dark, tier) {
            (true, TintTier::Subtle) => 0.06,
            (false, TintTier::Subtle) => 0.045,
            (true, TintTier::Soft) => 0.09,
            (false, TintTier::Soft) => 0.065,
            (true, TintTier::Hover) => 0.12,
            (false, TintTier::Hover) => 0.09,
            (true, TintTier::Active) => 0.17,
            (false, TintTier::Active) => 0.13,
        };
        self.text.alpha(alpha)
    }

    /// 强调色柔和色块（用于置顶激活态、当前项图标底、选中分类标签等）。
    pub(crate) fn tint_accent(&self, tier: TintTier) -> Color {
        let alpha = match (self.dark, tier) {
            (true, TintTier::Subtle) => 0.13,
            (false, TintTier::Subtle) => 0.08,
            (true, TintTier::Soft) => 0.16,
            (false, TintTier::Soft) => 0.10,
            (true, TintTier::Hover) => 0.23,
            (false, TintTier::Hover) => 0.16,
            (true, TintTier::Active) => 0.30,
            (false, TintTier::Active) => 0.22,
        };
        self.accent.alpha(alpha)
    }

    /// 危险语义柔和色块（用于移除 / 删除图标按钮悬停与按下态）。
    pub(crate) fn tint_danger(&self, tier: TintTier) -> Color {
        let alpha = match (self.dark, tier) {
            (true, TintTier::Subtle) => 0.12,
            (false, TintTier::Subtle) => 0.08,
            (true, TintTier::Soft) => 0.16,
            (false, TintTier::Soft) => 0.10,
            (true, TintTier::Hover) => 0.23,
            (false, TintTier::Hover) => 0.16,
            (true, TintTier::Active) => 0.30,
            (false, TintTier::Active) => 0.22,
        };
        self.error.alpha(alpha)
    }

    /// 浮层卡片与浮出抽屉的 1 px 极细轮廓线（自动区分深浅主题）。
    pub(crate) fn hairline_border(&self) -> Color {
        if self.dark {
            Color::hex(0xFFFFFF).alpha(0.09)
        } else {
            Color::hex(0x000000).alpha(0.085)
        }
    }

    /// 同心外圆角派生：`R_outer = R_inner + pad`，当主题采用直角（`inner <= 0`）时保持直角。
    pub(crate) fn nested_radius(&self, inner: f32, pad: f32) -> f32 {
        if inner <= 0.0 { 0.0 } else { inner + pad }
    }

    /// 同心内圆角派生：`R_inner = (R_outer - pad).max(0)`。
    pub(crate) fn inner_radius(&self, outer: f32, pad: f32) -> f32 {
        (outer - pad).max(0.0)
    }

    /// 分组与浮出卡片圆角（跟随主题 `popup_radius` / `SETTINGS_CARD_RADIUS`）。
    pub(crate) fn card_radius(&self) -> f32 {
        self.ui.card_radius
    }

    /// 紧凑提示气泡圆角（跟随主题 `control_radius`）。
    pub(crate) fn tooltip_radius(&self) -> f32 {
        self.control_radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_scale_is_monotonic_across_elevation_tiers() {
        for dark in [false, true] {
            let p = Palette::for_dark(dark);
            let subtle = p.shadow_spec(ShadowLevel::Subtle);
            let lift = p.shadow_spec(ShadowLevel::Lift);
            let tooltip = p.shadow_spec(ShadowLevel::Tooltip);
            let popover = p.shadow_spec(ShadowLevel::Popover);
            let dialog = p.shadow_spec(ShadowLevel::Dialog);
            let media = p.shadow_spec(ShadowLevel::Media);

            assert!(subtle.blur < lift.blur);
            assert!(lift.blur < tooltip.blur);
            assert!(tooltip.blur < popover.blur);
            assert!(popover.blur < dialog.blur);
            assert!(dialog.blur < media.blur);
            assert_eq!(dialog.blur, plinth_cpui::CARD_SHADOW_BLUR);
            assert_eq!(dialog.offset_y, plinth_cpui::CARD_SHADOW_OFFSET_Y);
        }
    }

    #[test]
    fn tint_tiers_progress_monotonically_in_light_and_dark() {
        for dark in [false, true] {
            let p = Palette::for_dark(dark);
            for palette_fn in [
                Palette::tint_neutral as fn(&Palette, TintTier) -> Color,
                Palette::tint_accent,
                Palette::tint_danger,
            ] {
                let s = palette_fn(p, TintTier::Subtle).a;
                let soft = palette_fn(p, TintTier::Soft).a;
                let h = palette_fn(p, TintTier::Hover).a;
                let a = palette_fn(p, TintTier::Active).a;
                assert!(s < soft && soft < h && h < a);
            }
        }
    }

    #[test]
    fn concentric_radius_helpers_respect_square_themes() {
        let p = Palette::for_dark(false);
        assert_eq!(p.nested_radius(0.0, 4.0), 0.0);
        assert_eq!(p.nested_radius(6.0, 4.0), 10.0);
        assert_eq!(p.inner_radius(6.0, 1.0), 5.0);
        assert_eq!(p.inner_radius(0.0, 1.0), 0.0);
    }
}
