//! 交互配色在主题或强调色切换时解析。保留半透明涂层，用实际底板验证文字。
use crate::{BLACK, Palette, Rgba, WHITE, generator::oklch};

/// 普通控件文字的最低对比度。
pub const CONTROL_CONTRAST: f32 = 4.5;

/// 悬停前后背景区分度的经验下限，和文字对比度是两个不同的指标。
const HOVER_DELTA: f32 = 1.08;

// 胶囊比悬停层更醒目。这里只比较两块底色，文字仍由 ColorPair 单独校正。
const TAB_DELTA: f32 = 1.16;

/// 仅覆盖特例，其余状态随主题基础色重新推导。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InteractionOverrides {
    /// 主操作的悬停填色。
    pub primary_hover: Option<Rgba>,
    /// 主操作的按下填色。
    pub primary_pressed: Option<Rgba>,
    /// 通用悬停文字色。
    pub hover_text: Option<Rgba>,
    /// 文档标签的悬停填色。
    pub tab_hover: Option<Rgba>,
    /// 文件侧栏的悬停填色。
    pub sidebar_hover: Option<Rgba>,
}

impl InteractionOverrides {
    pub(crate) const EMPTY: Self = Self {
        primary_hover: None,
        primary_pressed: None,
        hover_text: None,
        tab_hover: None,
        sidebar_hover: None,
    };
}

/// 同一状态下必须一起使用的两种颜色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPair {
    /// 绘制到控件下方表面上的填色，可透明。
    pub background: Rgba,
    /// 文字或图标色。
    pub foreground: Rgba,
}

impl ColorPair {
    /// 合成背景后再校正字色。与终端不同，控件不会故意用同色隐藏文字。
    pub fn on(surface: Rgba, background: Rgba, foreground: Rgba) -> Self {
        let bg = background.over(surface);
        let fg = foreground.over(bg);
        let displayed_bg = pixel(pixel(background).over(pixel(surface)));
        let passes = |ink: Rgba| {
            ink.over(bg).contrast(bg) >= CONTROL_CONTRAST
                && pixel(pixel(ink).over(displayed_bg)).contrast(displayed_bg) >= CONTROL_CONTRAST
        };
        let foreground = if passes(foreground) {
            foreground
        } else {
            // 在 8 位屏幕取整后仍给临界色留一点余量。
            let adjusted = fg.readable(bg, 4.6);
            if passes(adjusted) {
                adjusted
            } else if BLACK.contrast(displayed_bg) >= WHITE.contrast(displayed_bg) {
                BLACK
            } else {
                WHITE
            }
        };
        Self {
            background,
            foreground,
        }
    }

    /// 以面板、编辑区或侧栏的实际底色计算对比度。
    pub fn contrast_on(self, surface: Rgba) -> f32 {
        let bg = self.background.over(surface);
        self.foreground.over(bg).contrast(bg)
    }
}

fn pixel(c: Rgba) -> Rgba {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    Rgba {
        r: channel(c.r),
        g: channel(c.g),
        b: channel(c.b),
        a: channel(c.a),
    }
}

/// 控件的一组已解析状态。按下优先于悬停，禁用时不响应指针。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractionColors {
    /// 静息。
    pub normal: ColorPair,
    /// 指针悬停。
    pub hover: ColorPair,
    /// 按下或展开。
    pub pressed: ColorPair,
    /// 不可操作。
    pub disabled: ColorPair,
}

impl InteractionColors {
    /// 即时绘制和声明式控件使用相同的状态顺序。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn resolve(&self, enabled: bool, hovered: bool, pressed: bool) -> ColorPair {
        if !enabled {
            self.disabled
        } else if pressed {
            self.pressed
        } else if hovered {
            self.hover
        } else {
            self.normal
        }
    }
}

/// 有持久选中状态的标签或导航行。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemColors {
    /// 未选中。
    pub normal: ColorPair,
    /// 悬停。
    pub hover: ColorPair,
    /// 当前项。
    pub selected: ColorPair,
    /// 指针进入未选中项内部的操作按钮（例如关闭标签）。
    pub hover_action: ColorPair,
    /// 指针进入选中项内部的操作按钮。
    pub selected_action: ColorPair,
}

impl ItemColors {
    /// 悬停不覆盖当前项。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn resolve(&self, selected: bool, hovered: bool) -> ColorPair {
        if selected {
            self.selected
        } else if hovered {
            self.hover
        } else {
            self.normal
        }
    }
}

/// 通用组件状态。宿主按承载表面缓存，绘制时只查表。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlColors {
    /// 主操作。
    pub primary: InteractionColors,
    /// 中性按钮、下拉框和步进器。
    pub secondary: InteractionColors,
    /// 图标按钮与无底色操作。
    pub ghost: InteractionColors,
    /// 已开启的筛选按钮。
    pub toggle: InteractionColors,
    /// 危险操作。
    pub danger: InteractionColors,
    /// 窗口关闭键悬停时的实底警示色。
    pub window_close: ColorPair,
    /// 标签栏。
    pub tab: ItemColors,
}

impl ControlColors {
    /// 筛选器未启用时使用中性背景，启用后使用强调色。
    pub fn filter_button(&self, selected: bool) -> &InteractionColors {
        if selected {
            &self.toggle
        } else {
            &self.secondary
        }
    }
}

/// 侧栏拥有独立的底板与选中条。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidebarColors {
    /// 文件行。
    pub row: ItemColors,
    /// 侧栏文件和搜索视图的切换按钮。
    pub search: InteractionColors,
}

/// 以主题提供的原色为 500 的 OKLCH 相对色阶。数字越大越暗。
#[derive(Clone, Copy, Debug)]
pub struct ShadeScale {
    base: Rgba,
    lightness: f32,
    chroma: f32,
    hue: f32,
}

impl ShadeScale {
    /// 从非预乘 sRGB 基色提取 OKLCH 色相与彩度。
    pub fn new(base: Rgba) -> Self {
        let [r, g, b] = [base.r, base.g, base.b].map(crate::linear_channel);
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
        let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
        Self {
            base,
            lightness: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            chroma: a.hypot(b),
            hue: b.atan2(a).to_degrees(),
        }
    }

    pub(crate) fn hue(self) -> f32 {
        self.hue
    }

    /// 50–950。保留透明度，超出 sRGB 色域时压缩彩度。
    pub fn shade(&self, step: u16) -> Rgba {
        if step == 500 {
            return self.base;
        }
        let offset = (f32::from(step.clamp(50, 950)) - 500.0) / 500.0;
        let distance = if offset > 0.0 {
            self.lightness
        } else {
            1.0 - self.lightness
        };
        oklch(self.lightness - offset * distance, self.chroma, self.hue).alpha(self.base.a)
    }
}

impl Palette {
    /// 窗口外壳底色。编辑卡片贴近窗口颜色时稍微拉开两层的明度差。
    pub fn writing_shell_bg(&self) -> Rgba {
        if self.top_bar_bg != self.frame_bg {
            return self.top_bar_bg;
        }
        let avg_diff = ((self.frame_bg.r - self.editor_bg.r).abs()
            + (self.frame_bg.g - self.editor_bg.g).abs()
            + (self.frame_bg.b - self.editor_bg.b).abs())
            / 3.0;
        let min_diff = if self.dark { 0.025 } else { 0.030 };
        if avg_diff < min_diff {
            let weight =
                ((min_diff - avg_diff) * (if self.dark { 2.4 } else { 1.15 })).clamp(0.0, 0.25);
            Rgba::hex(0x000000).mix(self.frame_bg, weight)
        } else {
            self.frame_bg
        }
    }

    /// 透明编辑区在窗口上的参考底色。
    pub fn editor_surface(&self) -> Rgba {
        self.editor_bg
            .over(self.frame_bg.over(if self.dark { BLACK } else { WHITE }))
    }

    // 同一涂层放在不同表面上可能完全消失，例如白色纸面上的白色悬停层。
    fn neutral_tint(&self, surface: Rgba, alpha: f32) -> Rgba {
        let tint = self.text.alpha(alpha);
        if pixel(tint.over(surface)) != pixel(surface) {
            tint
        } else if surface.luminance() > 0.18 {
            BLACK.alpha(alpha)
        } else {
            WHITE.alpha(alpha)
        }
    }

    fn hover_layer(&self, surface: Rgba, preferred: Option<Rgba>) -> Rgba {
        let layer = preferred.unwrap_or(self.hover);
        if layer.over(surface).contrast(surface) >= HOVER_DELTA {
            return layer;
        }
        let tint = self.text.alpha(if self.dark { 0.095 } else { 0.065 });
        if tint.over(surface).contrast(surface) >= HOVER_DELTA {
            tint
        } else if surface.luminance() > 0.18 {
            BLACK.alpha(0.065)
        } else {
            WHITE.alpha(0.10)
        }
    }

    fn items(&self, surface: Rgba, hover: Option<Rgba>, selected: Rgba, text: Rgba) -> ItemColors {
        let ink = self.interaction.hover_text.unwrap_or(self.text);
        let hover = ColorPair::on(surface, self.hover_layer(surface, hover), ink);
        let selected = ColorPair::on(surface, selected, text);
        // 嵌套按钮的底色已包含外层高亮，不能再次涂上同一层不透明背景。
        let action = |item: ColorPair| {
            let base = item.background.over(surface);
            ColorPair::on(base, item.foreground.alpha(0.14), item.foreground)
        };
        ItemColors {
            normal: ColorPair::on(surface, self.text.alpha(0.0), self.text_muted),
            hover,
            selected,
            hover_action: action(hover),
            selected_action: action(selected),
        }
    }

    /// 标签条可放在编辑卡片内、窗口底板或侧栏上。
    pub fn tab_colors(&self, surface: Rgba) -> ItemColors {
        let fill = self.tab_fill.over(surface);
        let selected = if fill.contrast(surface) >= TAB_DELTA {
            self.tab_fill
        } else {
            // 尽量保留主题的色相和明暗方向。相同底色或向外调到黑白仍不够时，改用中性涂层。
            let limit = if fill.luminance() > surface.luminance() {
                WHITE
            } else {
                BLACK
            };
            let seed = if fill == surface || limit.contrast(surface) < TAB_DELTA {
                self.neutral_tint(surface, 0.08).over(surface)
            } else {
                fill
            };
            seed.readable(surface, TAB_DELTA)
        };
        self.items(surface, self.interaction.tab_hover, selected, self.text)
    }

    /// 侧栏行与视图切换按钮按各自底板计算。选中条保留主题指定的背景和文字。
    pub fn sidebar_colors(&self, surface: Rgba, selected: Rgba, text: Rgba) -> SidebarColors {
        let row = self.items(surface, self.interaction.sidebar_hover, selected, text);
        let tint = self.text.alpha(if self.dark { 0.06 } else { 0.04 });
        let search = InteractionColors {
            normal: ColorPair::on(surface, tint, self.text_muted),
            hover: ColorPair::on(
                surface,
                self.hover_layer(tint.over(surface), self.interaction.sidebar_hover)
                    .over(tint.over(surface)),
                row.hover.foreground,
            ),
            pressed: row.selected,
            disabled: ColorPair {
                background: tint,
                foreground: self.text_dim,
            },
        };
        SidebarColors { row, search }
    }

    /// 使用语义基色、实际底板和显式例外生成交互色。不在逐帧绘制中调用。
    pub fn control_colors(&self, surface: Rgba) -> ControlColors {
        let pair = |bg, fg| ColorPair::on(surface, bg, fg);
        // 接近临界值的主题色经 8 位取整可能跌破阈值。先轻调底色，避免白字突然变黑。
        let mut fill = self.accent_fill.over(surface);
        if self.text_on_accent.a == 1.0
            && self.text_on_accent.contrast(fill) >= CONTROL_CONTRAST
            && pixel(self.text_on_accent).contrast(pixel(fill)) < CONTROL_CONTRAST
        {
            fill = fill.readable(self.text_on_accent, 4.6);
        }
        let normal = pair(fill, self.text_on_accent);
        let scale = ShadeScale::new(normal.background);
        // 浅字配深底时向深色走，接近纯黑或纯白时反向，避免连续状态塌缩。
        let deepen = if scale.lightness < 0.18 {
            false
        } else if scale.lightness > 0.82 {
            true
        } else {
            normal.foreground.luminance() > normal.background.luminance()
        };
        let shade = |step: u16| scale.shade(if deepen { 500 + step } else { 500 - step });
        let disabled = ColorPair {
            background: self.text.alpha(if self.dark { 0.045 } else { 0.032 }),
            foreground: self.text_dim,
        };
        let primary = InteractionColors {
            normal,
            hover: pair(
                self.interaction.primary_hover.unwrap_or_else(|| shade(50)),
                normal.foreground,
            ),
            pressed: pair(
                self.interaction
                    .primary_pressed
                    .unwrap_or_else(|| shade(100)),
                normal.foreground,
            ),
            disabled,
        };
        let hover_ink = self.interaction.hover_text.unwrap_or(self.text);
        let (sec_normal, sec_hover, sec_pressed) = if self.dark {
            (0.085, 0.135, 0.19)
        } else {
            (0.055, 0.095, 0.14)
        };
        let secondary = InteractionColors {
            normal: pair(self.neutral_tint(surface, sec_normal), self.text),
            hover: pair(self.neutral_tint(surface, sec_hover), hover_ink),
            pressed: pair(self.neutral_tint(surface, sec_pressed), hover_ink),
            disabled,
        };
        let (ghost_hover, ghost_pressed) = if self.dark {
            (0.085, 0.14)
        } else {
            (0.055, 0.10)
        };
        let ghost = InteractionColors {
            normal: pair(self.text.alpha(0.0), self.text),
            hover: pair(self.neutral_tint(surface, ghost_hover), hover_ink),
            pressed: pair(self.neutral_tint(surface, ghost_pressed), self.text),
            disabled: ColorPair {
                background: self.text.alpha(0.0),
                ..disabled
            },
        };
        let toggle_tint = |light, dark| {
            pair(
                self.accent.alpha(if self.dark { dark } else { light }),
                self.accent,
            )
        };
        let toggle = InteractionColors {
            normal: toggle_tint(0.12, 0.20),
            hover: toggle_tint(0.18, 0.28),
            pressed: toggle_tint(0.25, 0.36),
            disabled,
        };
        let danger_tint = |light, dark| {
            pair(
                self.error.alpha(if self.dark { dark } else { light }),
                self.error,
            )
        };
        let danger = InteractionColors {
            normal: danger_tint(0.08, 0.12),
            hover: danger_tint(0.14, 0.20),
            pressed: danger_tint(0.18, 0.26),
            disabled,
        };
        ControlColors {
            primary,
            secondary,
            ghost,
            toggle,
            danger,
            window_close: pair(self.error, self.text_on_accent),
            tab: self.tab_colors(surface),
        }
    }
}

/// 设置分类栏只消费已解析的底板和前景色。选中与悬停时图标随文字变色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsSidebarStyle {
    /// 侧栏底板。
    pub background: Rgba,
    /// 分类文字。
    pub text: Rgba,
    /// 次级分类。
    pub section_text: Rgba,
    /// 分类图标与折叠箭头。
    pub icon: Rgba,
    /// 悬停项。
    pub hover: ColorPair,
    /// 当前项。
    pub selected: ColorPair,
    /// 分类行圆角，省略时由宿主决定。
    pub radius: Option<u8>,
}

impl crate::ThemeVariant {
    /// 旧版仅指定圆角的清单使用通用选中颜色和原有选中条宽度。
    pub fn legacy_tree_selection(&self, layout: &crate::ThemeLayout) -> bool {
        // 早期 v1 清单只提供 tree_radius，沿用当时的选中条宽度、填色和渐变投影。
        layout.tree_radius.is_some()
            && self.declared_styles.is_none()
            && layout.tree_selection_inset.is_none()
            && layout.tree_selection_shadow.is_none()
            && self.tree_selected_bg.is_none()
    }

    /// 计算当前文件选中条的涂层，含用户强调色与半透明侧栏。
    pub fn tree_selection_fill(
        &self,
        layout: &crate::ThemeLayout,
        palette: &Palette,
        sidebar: Rgba,
        translucent: bool,
    ) -> Rgba {
        let legacy = self.legacy_tree_selection(layout);
        self.tree_selected_bg.unwrap_or_else(|| {
            if legacy {
                palette.selected
            } else if translucent {
                (if palette.dark { WHITE } else { BLACK }).alpha(if palette.dark {
                    0.11
                } else {
                    0.072
                })
            } else {
                (if palette.dark { WHITE } else { BLACK })
                    .alpha(if palette.dark { 0.095 } else { 0.062 })
                    .over(sidebar)
            }
        })
    }

    fn sidebar_surface(&self, palette: &Palette, background: Option<Rgba>) -> Rgba {
        let surface = background.unwrap_or_else(|| {
            if self.use_sidebar_bg {
                palette.sidebar_bg
            } else {
                palette.writing_shell_bg()
            }
        });
        surface.over(
            palette
                .frame_bg
                .over(if palette.dark { BLACK } else { WHITE }),
        )
    }

    /// 设置沿用工作区侧栏的颜色来源。局部替换底板后在新底色上重新计算透明涂层与对比度。
    pub fn settings_sidebar_style(
        &self,
        layout: &crate::ThemeLayout,
        palette: &Palette,
    ) -> SettingsSidebarStyle {
        let local = self.settings_sidebar;
        let surface = self.sidebar_surface(palette, local.bg);
        let ink = |color| ColorPair::on(surface, BLACK.alpha(0.0), color).foreground;
        let hover = local.hover_bg.or(palette.interaction.sidebar_hover);
        let selected = local
            .selected_bg
            .unwrap_or_else(|| self.tree_selection_fill(layout, palette, surface, false));
        SettingsSidebarStyle {
            background: surface,
            text: ink(local.text.unwrap_or(palette.text)),
            section_text: ink(local.text.unwrap_or(palette.text_muted)),
            icon: ink(local.icon.unwrap_or(palette.text_muted)),
            hover: ColorPair::on(
                surface,
                palette.hover_layer(surface, hover),
                local
                    .hover_text
                    .or(palette.interaction.hover_text)
                    .unwrap_or(palette.text),
            ),
            selected: ColorPair::on(
                surface,
                selected,
                local
                    .selected_text
                    .or(self.tree_selected_text)
                    .unwrap_or(palette.text),
            ),
            radius: local.radius.or(layout.sidebar_radius),
        }
    }

    /// 根据工作区实际底色计算文件行、选中条和搜索入口。
    pub fn workspace_colors(
        &self,
        layout: &crate::ThemeLayout,
        palette: &Palette,
    ) -> SidebarColors {
        let surface = self.sidebar_surface(palette, None);
        let selected = self.tree_selection_fill(layout, palette, surface, false);
        palette.sidebar_colors(
            surface,
            selected,
            self.tree_selected_text.unwrap_or(palette.text),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ThemeOption, builtin_themes, parse_manifest, resolve_theme};

    #[test]
    fn scale_preserves_base_opacity_and_orders_brightness() {
        for base in [
            Rgba::hex(0x3c79b4),
            Rgba::hex(0xff2600),
            Rgba::hex(0x858585),
        ] {
            let base = base.alpha(0.7);
            let scale = ShadeScale::new(base);
            assert_eq!(scale.shade(500), base);
            let mut previous = scale.shade(50);
            for step in (100..=950).step_by(50) {
                let next = scale.shade(step);
                assert_eq!(next.a, base.a);
                assert!(next.luminance() < previous.luminance());
                previous = next;
            }
        }
    }

    fn check_pair(pair: ColorPair, surface: Rgba) {
        assert!(
            pair.contrast_on(surface) >= CONTROL_CONTRAST,
            "{pair:?} on {surface:?}"
        );
        let bg = pixel(pixel(pair.background).over(pixel(surface)));
        let ink = pixel(pixel(pair.foreground).over(bg));
        assert!(ink.contrast(bg) >= CONTROL_CONTRAST, "{ink:?} on {bg:?}");
    }

    fn check_control(colors: InteractionColors, surface: Rgba) {
        for pair in [colors.normal, colors.hover, colors.pressed] {
            check_pair(pair, surface);
        }
        assert_ne!(
            pixel(colors.normal.background.over(surface)),
            pixel(colors.hover.background.over(surface)),
            "{colors:?}"
        );
        assert_ne!(
            pixel(colors.pressed.background.over(surface)),
            pixel(colors.hover.background.over(surface)),
            "{colors:?}"
        );
        assert_eq!(colors.resolve(false, true, true), colors.disabled);
        assert_eq!(colors.resolve(true, true, true), colors.pressed);
    }

    fn check_items(items: ItemColors, surface: Rgba) {
        assert_eq!(items.resolve(true, true), items.selected);
        check_pair(items.normal, surface);
        for (item, action) in [
            (items.hover, items.hover_action),
            (items.selected, items.selected_action),
        ] {
            check_pair(item, surface);
            let bg = item.background.over(surface);
            check_pair(action, bg);
            assert_ne!(pixel(action.background.over(bg)), pixel(bg));
        }
        assert_ne!(pixel(items.hover.background.over(surface)), pixel(surface));
    }

    #[test]
    fn all_builtin_states_remain_readable_after_composition_and_quantization() {
        for theme in builtin_themes() {
            let variants = 1 + theme.options.labels(ThemeOption::Colorway).len();
            let report = crate::validate(theme);
            for state in [
                "button.primary.hover",
                "button.primary.pressed",
                "tab.hover",
                "sidebar.row.selected",
                "sidebar.search.hover",
            ] {
                assert_eq!(
                    report
                        .contrast_ratios
                        .iter()
                        .filter(|r| r.pair.ends_with(state))
                        .count(),
                    2 * variants
                );
            }
            for index in 0..variants {
                for dark in [false, true] {
                    let v = theme.colorway_variant(index, dark).unwrap();
                    let p = &v.palette;
                    let frame = p.frame_bg.over(if dark { BLACK } else { WHITE });
                    let side = if v.use_sidebar_bg {
                        p.sidebar_bg
                    } else {
                        p.writing_shell_bg()
                    }
                    .over(frame);
                    let nav = v.workspace_colors(&theme.layout, p);
                    check_items(nav.row, side);
                    check_control(nav.search, side);
                    for strip in [side, p.editor_surface()] {
                        let tabs = p.tab_colors(strip);
                        check_items(tabs, strip);
                        assert!(tabs.selected.background.over(strip).contrast(strip) >= TAB_DELTA);
                    }
                    for surface in [p.editor_surface(), p.popup_bg.over(p.editor_surface())] {
                        let ui = p.control_colors(surface);
                        check_items(ui.tab, surface);
                        check_pair(ui.window_close, surface);
                        for colors in [ui.primary, ui.secondary, ui.ghost, ui.toggle, ui.danger] {
                            check_control(colors, surface);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn chrome_overrides_are_local_and_faint_ink_is_corrected() {
        let raw = include_str!("../themes/github.toml").replacen(
            "[light.chrome]",
            r##"[light.chrome]
primary_hover = "#ffffff"
primary_pressed = "#222222"
text_on_accent = "#ffffff"
hover_text = "#eeeeee"
tab_hover = "#151515"
sidebar_hover = "#333333""##,
            1,
        );
        let theme = resolve_theme(parse_manifest(&raw).unwrap()).unwrap();
        let p = theme.variant(false).unwrap().palette;
        let ui = p.control_colors(p.editor_surface());
        assert_eq!(ui.primary.hover.background, WHITE);
        assert_eq!(ui.primary.pressed.background, Rgba::hex(0x222222));
        assert_eq!(ui.tab.hover.foreground, Rgba::hex(0xeeeeee));
        assert_eq!(ui.tab.hover.background, Rgba::hex(0x151515));
        assert_eq!(
            p.sidebar_colors(WHITE, WHITE, BLACK).row.hover.background,
            Rgba::hex(0x333333)
        );
        check_pair(ui.primary.hover, WHITE);
        check_pair(ui.secondary.hover, WHITE);
        assert_eq!(
            theme.variant(true).unwrap().palette.interaction,
            InteractionOverrides::default()
        );
    }

    #[test]
    fn accent_changes_rebuild_shades_including_black_and_white_limits() {
        let p = crate::PLINTH_DAY;
        let colors = p.control_colors(WHITE);
        let other = p.with_accent(Rgba::hex(0x923002)).control_colors(WHITE);
        assert_ne!(colors.primary.hover, other.primary.hover);
        assert_ne!(colors.primary.pressed, other.primary.pressed);
        for (accent_fill, text_on_accent) in [(BLACK, WHITE), (WHITE, BLACK)] {
            let palette = Palette {
                accent_fill,
                text_on_accent,
                ..p
            };
            check_control(palette.control_colors(WHITE).primary, WHITE);
        }
    }

    #[test]
    fn secondary_and_ghost_states_stay_translucent_and_monotonic_across_surfaces() {
        for theme in builtin_themes() {
            for index in 0..=theme.options.labels(ThemeOption::Colorway).len() {
                for dark in [false, true] {
                    let p = theme.colorway_variant(index, dark).unwrap().palette;
                    let editor = p.editor_surface();
                    let ui = p.control_colors(editor);
                    for bg in [
                        ui.secondary.normal.background,
                        ui.secondary.hover.background,
                        ui.secondary.pressed.background,
                        ui.ghost.hover.background,
                        ui.ghost.pressed.background,
                    ] {
                        assert!(
                            bg.a < 1.0,
                            "{} dark={dark} got opaque {bg:?}",
                            theme.meta.id
                        );
                    }
                    let alt_surfaces = if dark {
                        [
                            editor,
                            WHITE.mix(editor, 0.06),
                            BLACK.mix(editor, 0.15),
                            p.popup_bg.over(editor),
                        ]
                    } else {
                        [
                            editor,
                            BLACK.mix(editor, 0.05),
                            WHITE.mix(editor, 0.5),
                            p.popup_bg.over(editor),
                        ]
                    };
                    for surface in alt_surfaces {
                        let s_norm = ui.secondary.normal.background.over(surface).luminance();
                        let s_hov = ui.secondary.hover.background.over(surface).luminance();
                        let s_prs = ui.secondary.pressed.background.over(surface).luminance();
                        let g_norm = surface.luminance();
                        let g_hov = ui.ghost.hover.background.over(surface).luminance();
                        let g_prs = ui.ghost.pressed.background.over(surface).luminance();
                        if dark {
                            assert!(
                                s_norm < s_hov && s_hov < s_prs,
                                "{} secondary non-monotonic on {surface:?}: {s_norm} {s_hov} {s_prs}",
                                theme.meta.id
                            );
                            assert!(
                                g_norm < g_hov && g_hov < g_prs,
                                "{} ghost non-monotonic on {surface:?}: {g_norm} {g_hov} {g_prs}",
                                theme.meta.id
                            );
                        } else {
                            assert!(
                                s_norm > s_hov && s_hov > s_prs,
                                "{} secondary non-monotonic on {surface:?}: {s_norm} {s_hov} {s_prs}",
                                theme.meta.id
                            );
                            assert!(
                                g_norm > g_hov && g_hov > g_prs,
                                "{} ghost non-monotonic on {surface:?}: {g_norm} {g_hov} {g_prs}",
                                theme.meta.id
                            );
                        }
                    }
                }
            }
        }
    }
}
