//! 主题包提供的可选配色与阅读节奏。解析时把配色编译为完整变体，切换时只组合数据。

use crate::{Theme, ThemeVariant};

/// 工作区表面布局（逻辑像素）。不声明的参数保留宿主布局。
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeLayout {
    /// 编辑卡片四周留白。
    pub surface_inset: Option<u8>,
    /// 编辑卡片圆角。
    pub surface_radius: Option<u8>,
    /// 侧栏和编辑卡片之间的空隙。
    pub surface_gap: Option<u8>,
    /// 固定文件侧栏与窗口的距离，未指定时沿用宿主背景。
    pub sidebar_inset: Option<u8>,
    /// 内收的文件侧栏圆角。
    pub sidebar_radius: Option<u8>,
    /// 文件树当前文档的选中圆角。
    pub tree_radius: Option<u8>,
    /// 当前文档选中条的左右边距。零值表示铺满文件树。
    pub tree_selection_inset: Option<u8>,
    /// 是否在当前文档选中条下绘制阴影。
    pub tree_selection_shadow: Option<bool>,
    /// 写作文件树在名称前显示文件类型图标。
    pub tree_icons: Option<bool>,
    /// 文件树舒适模式的行高，用户选择紧凑模式时优先使用紧凑行高。
    pub tree_row_height: Option<u8>,
    /// 将侧栏搜索入口收为工作区名称旁的图标。
    pub compact_search: Option<bool>,
    /// 标签是否放入编辑卡片。用户明确选择标签样式时优先。
    pub tabs_inside: Option<bool>,
    /// Markdown 阅读面内边距。窄窗口自动收缩。
    pub page_padding: Option<u8>,
}

/// 横跨工作区的三色线性渐变，可叠加左上角的径向柔光。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    /// 起点、中间和终点色。
    pub stops: [crate::Rgba; 3],
    /// 从正上方顺时针旋转的角度。
    pub angle: f32,
    /// 中间色标位置。
    pub middle: f32,
    /// 从左上角向外渐隐的颜色。
    pub glow: Option<crate::Rgba>,
    /// 柔光渐隐到零的位置。
    pub reach: f32,
}

/// 可独立记忆、独立复位的主题选项。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemeOption {
    /// 配色，包括随配色联动的窗口和文档语义色。
    Colorway,
    /// 正文行距、段距和可选栏宽。
    Rhythm,
}

/// 选项的稳定标识和菜单名称。
#[derive(Clone, Debug, PartialEq)]
pub struct OptionLabel {
    /// 只在当前主题的同组选项内唯一。
    pub id: String,
    /// 默认名称。
    pub name: String,
    /// 可选的简体中文名称。
    pub name_zh: Option<String>,
}

impl OptionLabel {
    /// 按界面语言选择名称。
    pub fn display_name(&self, zh: bool) -> &str {
        if zh {
            self.name_zh.as_ref().unwrap_or(&self.name)
        } else {
            &self.name
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Colorway {
    pub label: OptionLabel,
    pub light: Option<ThemeVariant>,
    pub dark: Option<ThemeVariant>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rhythm {
    pub label: OptionLabel,
    pub line_height: f32,
    pub paragraph_gap: f32,
    pub content_width: Option<u16>,
}

/// 清单声明的全部备选项。未声明时界面不显示对应控件。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeOptions {
    /// 主题默认配色的显示名称。
    pub base_colorway: Option<OptionLabel>,
    pub(crate) colorways: Vec<Colorway>,
    pub(crate) rhythms: Vec<Rhythm>,
}

impl ThemeOptions {
    /// 按清单顺序返回选项名称。默认值由宿主提供。
    pub fn labels(&self, kind: ThemeOption) -> impl ExactSizeIterator<Item = &OptionLabel> {
        let len = match kind {
            ThemeOption::Colorway => self.colorways.len(),
            ThemeOption::Rhythm => self.rhythms.len(),
        };
        (0..len).map(move |i| match kind {
            ThemeOption::Colorway => &self.colorways[i].label,
            ThemeOption::Rhythm => &self.rhythms[i].label,
        })
    }

    /// 当前主题是否提供任何可选项。
    pub fn is_empty(&self) -> bool {
        self.colorways.is_empty() && self.rhythms.is_empty()
    }
}

impl Theme {
    /// 从原始主题取菜单色样，0 代表清单基础配色，其余按清单顺序排列。
    pub fn colorway_accent(&self, index: usize, dark: bool) -> Option<crate::Rgba> {
        Some(self.colorway_variant(index, dark)?.palette.accent)
    }

    /// 取得未应用用户覆盖的配色，供外观页绘制可点击的色样。
    pub fn colorway_variant(&self, index: usize, dark: bool) -> Option<&ThemeVariant> {
        if index == 0 {
            return self.variant(dark);
        }
        let c = self.options.colorways.get(index - 1)?;
        if dark {
            c.dark.as_ref()
        } else {
            c.light.as_ref()
        }
    }

    pub(crate) fn requires_snapshot(&self) -> bool {
        !self.options.is_empty()
            || self.layout != crate::ThemeLayout::default()
            || self.light.iter().chain(&self.dark).any(|v| {
                v.backdrop.is_some()
                    || v.tree_selected_bg.is_some()
                    || v.tree_selected_text.is_some()
                    || v.palette.interaction != crate::InteractionOverrides::default()
                    || v.palette.text_on_accent != crate::WHITE
                    || v.has_inks
            })
    }

    /// 从注册表中的原始主题应用选择。过期的 ID 仅让对应一组回到默认值。
    pub fn customized(&self, colorway: Option<&str>, rhythm: Option<&str>) -> Self {
        let mut theme = self.clone();
        if let Some(colors) = self
            .options
            .colorways
            .iter()
            .find(|c| Some(c.label.id.as_str()) == colorway)
        {
            theme.light.clone_from(&colors.light);
            theme.dark.clone_from(&colors.dark);
        }
        if let Some(rhythm) = self
            .options
            .rhythms
            .iter()
            .find(|r| Some(r.label.id.as_str()) == rhythm)
        {
            for variant in theme.light.iter_mut().chain(&mut theme.dark) {
                variant.style.line_height = rhythm.line_height;
                variant.style.paragraph_gap = rhythm.paragraph_gap;
                if let Some(width) = rhythm.content_width {
                    variant.style.content_width = Some(width);
                }
            }
        }
        theme
    }
}
