//! 主题包提供的可选配色与阅读节奏。解析时把配色编译为完整变体，切换时只组合数据。

use crate::{Theme, ThemeVariant};

/// 工作区界面密度预设。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChromeDensity {
    /// 紧凑密度。
    Compact,
    /// 舒适密度（默认）。
    #[default]
    Comfortable,
    /// 舒朗密度。
    Spacious,
}

/// 工作区窗口外壳布局形态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowFrame {
    /// 浮起卡片孤岛（默认）。
    #[default]
    Islands,
    /// 贴边一体窗口：取消四周割裂边距，以清晰分割线区分侧栏与编辑区。
    Docked,
    /// 经典桌面窗口：贯穿顶栏与状态栏，支持外框线与 3D 斜面。
    Classic,
}

/// 窗口左上角 / 右上角控制按钮风格。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowControlsStyle {
    /// 原生彩色红黄绿三点（默认）。
    #[default]
    Macos,
    /// 跟随主题中性墨色的单色圆点（适合 CRT / 出版 / 极简风格）。
    Monochrome,
    /// 复古方形斜面按钮（适合 Win97 / 像素风）。
    Classic,
    /// 在画布壳层中隐藏窗口控制按钮。
    Hidden,
}

/// 左侧大纲微缩导航条显示模式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutlineMinimap {
    /// 按宿主默认规则自动显示（默认）。
    #[default]
    Auto,
    /// 隐藏左侧悬浮大纲微缩条。
    Hidden,
}

/// 编辑纸面的程序化表面纹理（原生与 WASM 零资源通用）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SurfacePattern {
    /// 无纹理（默认）。
    #[default]
    None,
    /// 手账点阵。
    Dots,
    /// 工程方格纸。
    Grid,
    /// 横线稿纸。
    Ruled,
    /// 细微纸张颗粒。
    Grain,
    /// 复古 CRT 水平扫描线。
    Scanlines,
}

/// 通用边框线型（可用于窗口卡片与 Markdown 块元素）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BorderStyle {
    /// 单线实心描边（默认）。
    #[default]
    Solid,
    /// 双线描边（适合像素 RPG / 复古报纸）。
    Double,
    /// 虚线描边。
    Dashed,
    /// 经典 3D 凸起斜面（上左高光、下右阴影）。
    BevelRaised,
    /// 经典 3D 下凹斜面（上左阴影、下右高光）。
    BevelSunken,
}

/// 参数化偏移投影（支持 `blur = 0` 硬偏移投影与自定义颜色）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxShadow {
    /// 水平偏移（逻辑像素，`-32.0..=32.0`）。
    pub x: f32,
    /// 垂直偏移（逻辑像素，`-32.0..=32.0`）。
    pub y: f32,
    /// 模糊半径（逻辑像素，`0.0..=48.0`；`0.0` 为硬投影）。
    pub blur: f32,
    /// 投影颜色；为空时回退到主题阴影色或高对比前景色。
    pub color: Option<crate::Rgba>,
}

/// 浮起编辑卡片或侧栏卡片的阴影档位或自定义偏移投影。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CardShadow {
    /// 无阴影。
    None,
    /// 克制微影（默认）。
    #[default]
    Subtle,
    /// 明显悬浮阴影。
    Elevated,
    /// 自定义偏移投影（支持 Neo-Brutalism / 像素风硬投影）。
    Custom(BoxShadow),
}

impl serde::Serialize for CardShadow {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::None => serializer.serialize_str("none"),
            Self::Subtle => serializer.serialize_str("subtle"),
            Self::Elevated => serializer.serialize_str("elevated"),
            Self::Custom(s) => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(None)?;
                map.serialize_entry("x", &s.x)?;
                map.serialize_entry("y", &s.y)?;
                if s.blur != 0.0 {
                    map.serialize_entry("blur", &s.blur)?;
                }
                if let Some(c) = s.color {
                    map.serialize_entry("color", &crate::format_color(c))?;
                }
                map.end()
            }
        }
    }
}

impl<'de> serde::Deserialize<'de> for CardShadow {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Preset(String),
            Custom {
                x: f32,
                y: f32,
                #[serde(default)]
                blur: f32,
                color: Option<String>,
            },
        }
        match Raw::deserialize(deserializer)? {
            Raw::Preset(s) => match s.as_str() {
                "none" => Ok(Self::None),
                "subtle" => Ok(Self::Subtle),
                "elevated" => Ok(Self::Elevated),
                _ => Err(serde::de::Error::custom(
                    "expected \"none\", \"subtle\", \"elevated\", or { x, y, blur?, color? }",
                )),
            },
            Raw::Custom { x, y, blur, color } => {
                let parsed_color = color
                    .as_deref()
                    .map(|c| {
                        crate::manifest::literal(c, "card_shadow.color")
                            .map_err(|e| serde::de::Error::custom(e.to_string()))
                    })
                    .transpose()?;
                Ok(Self::Custom(BoxShadow {
                    x,
                    y,
                    blur,
                    color: parsed_color,
                }))
            }
        }
    }
}

/// 主题声明的默认标签栏风格。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeTabStyle {
    /// 连体标签（默认）。
    #[default]
    Joined,
    /// 卡片内胶囊标签。
    Pill,
}

/// 背景纹理或图片的填充方式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackdropFit {
    /// 等比铺满并居中裁剪（默认）。
    #[default]
    Cover,
    /// 按原比例平铺。
    Tile,
    /// 拉伸铺满整个窗口。
    Stretch,
}

/// 主题包随附的窗口背景图片或纹理。
#[derive(Clone, Debug, PartialEq)]
pub struct BackdropImage {
    /// 清单内相对路径（用于无损序列化）。
    pub src: String,
    /// 经目录校验后的规范本地路径（内存或纯文本解析时为空）。
    pub path: Option<std::path::PathBuf>,
    /// 不透明度（`0.0..=1.0`）。
    pub opacity: f32,
    /// 填充方式。
    pub fit: BackdropFit,
}

/// 工作区表面布局（逻辑像素）。不声明的参数保留宿主布局。
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeLayout {
    /// 编辑卡片四周留白。
    pub surface_inset: Option<u8>,
    /// 编辑卡片圆角。显式指定零时，手动内嵌仍保留直角。
    pub surface_radius: Option<u8>,
    /// 侧栏和编辑卡片之间的空隙。
    pub surface_gap: Option<u8>,
    /// 固定左侧栏与窗口的距离。
    pub sidebar_inset: Option<u8>,
    /// 内嵌左侧栏的圆角。用户手动选择内嵌时也生效。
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
    /// 标签是否放入编辑卡片。未指定标签样式时也用作样式提示。
    pub tabs_inside: Option<bool>,
    /// Markdown 阅读面内边距。窄窗口自动收缩。
    pub page_padding: Option<u8>,
    /// 控件与列表行圆角（`0..=16`）。
    pub control_radius: Option<u8>,
    /// 标签圆角（`0..=16`）。
    pub tab_radius: Option<u8>,
    /// 浮层卡片与弹窗圆角（`0..=24`）。
    pub popup_radius: Option<u8>,
    /// 文本选区圆角（`0..=10`）。
    pub selection_radius: Option<u8>,
    /// 选区工具栏圆角。
    pub selection_toolbar_radius: Option<u8>,
    /// 选区工具栏内边距。
    pub selection_toolbar_padding: Option<u8>,
    /// 选区工具栏按钮间距。
    pub selection_toolbar_gap: Option<u8>,
    /// 选区工具栏按钮边长。
    pub selection_toolbar_button_size: Option<u8>,
    /// 选区工具栏图标尺寸。
    pub selection_toolbar_icon_size: Option<u8>,
    /// 选区工具栏是否显示浅阴影。
    pub selection_toolbar_shadow: Option<bool>,
    /// 界面控件与文件树密度预设。
    pub density: Option<ChromeDensity>,
    /// 底部状态栏高度（`20..=40`）。
    pub status_height: Option<u8>,
    /// 浮起编辑卡片阴影档位。
    pub card_shadow: Option<CardShadow>,
    /// 浮起编辑卡片描边宽度（`0.0..=6.0`）。
    pub card_border_width: Option<f32>,
    /// 用户指定的标签样式优先，其次是主题样式，最后按 `tabs_inside` 选择。
    pub tab_style: Option<ThemeTabStyle>,
    /// 窗口外壳布局形态（孤岛卡片 / 贴边一体 / 经典桌面窗框）。
    pub window_frame: Option<WindowFrame>,
    /// 编辑卡片四边独立留白 `[top, right, bottom, left]`（`0..=32`），优先于对称 `surface_inset`。
    pub surface_insets: Option<[u8; 4]>,
    /// 侧栏卡片描边宽度（`0.0..=6.0`）。
    pub sidebar_border_width: Option<f32>,
    /// 侧栏与编辑区/分屏分隔线宽度（`0.0..=6.0`）。
    pub pane_divider_width: Option<f32>,
    /// 窗口卡片与侧栏边框风格（实线 / 双线 / 虚线 / 3D 斜面）。
    pub surface_border_style: Option<BorderStyle>,
    /// 浮起侧栏卡片阴影档位或自定义硬投影。
    pub sidebar_shadow: Option<CardShadow>,
    /// 滚动条滑块圆角（`0..=12`）；为空时沿用半宽胶囊圆角。
    pub scrollbar_radius: Option<u8>,
    /// 滚动条滑块宽度（`4..=16`）。
    pub scrollbar_width: Option<u8>,
    /// 左侧大纲微缩导航条可见性。
    pub outline_minimap: Option<OutlineMinimap>,
    /// 编辑纸面程序化底纹（点阵 / 方格 / 横线 / 颗粒 / 扫描线）。
    pub surface_pattern: Option<SurfacePattern>,
    /// 表面底纹不透明度（`0.0..=1.0`）。
    pub surface_pattern_opacity: Option<f32>,
    /// 表面底纹网格或扫描线间距（逻辑像素，`2.0..=64.0`）。
    pub surface_pattern_scale: Option<f32>,
    /// 窗口控制按钮（红黄绿灯）样式。
    pub window_controls: Option<WindowControlsStyle>,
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

/// 泛化声明式选项组中的单个可选值。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeOptionChoice {
    /// 选项标识与本地化名称。
    pub label: OptionLabel,
    /// 选中时叠加到主题的样式覆盖层。
    pub overlay: crate::StyleOverlay,
}

/// 泛化声明式选项组的交互形态。
#[derive(Clone, Debug, PartialEq)]
pub enum ThemeOptionGroupKind {
    /// 布尔开关选项。
    Toggle {
        /// 默认是否开启。
        default: bool,
        /// 开启时叠加的样式覆盖层。
        overlay: Box<crate::StyleOverlay>,
    },
    /// 单选下拉选项。
    Select {
        /// 默认选中的选项 ID；`None` 表示提供“主题默认”项。
        default_id: Option<String>,
        /// 全部可选项。
        choices: Vec<ThemeOptionChoice>,
    },
}

/// 单个泛化声明式选项组。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeOptionGroup {
    /// 选项组标识与本地化名称。
    pub label: OptionLabel,
    /// 选项组类型（开关或单选）。
    pub kind: ThemeOptionGroupKind,
}

/// 清单声明的全部备选项。未声明时界面不显示对应控件。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeOptions {
    /// 主题默认配色的显示名称。
    pub base_colorway: Option<OptionLabel>,
    pub(crate) colorways: Vec<Colorway>,
    pub(crate) rhythms: Vec<Rhythm>,
    pub(crate) groups: Vec<ThemeOptionGroup>,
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

    /// 返回清单声明的全部泛化选项组。
    pub fn groups(&self) -> &[ThemeOptionGroup] {
        &self.groups
    }

    /// 按下标返回单个泛化选项组。
    pub fn group(&self, index: usize) -> Option<&ThemeOptionGroup> {
        self.groups.get(index)
    }

    /// 当前主题是否提供任何可选项。
    pub fn is_empty(&self) -> bool {
        self.colorways.is_empty() && self.rhythms.is_empty() && self.groups.is_empty()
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
                v.declared_styles.is_some()
                    || v.backdrop.is_some()
                    || v.backdrop_image.is_some()
                    || v.tree_selected_bg.is_some()
                    || v.tree_selected_text.is_some()
                    || v.selection_toolbar_bg.is_some()
                    || v.selection_toolbar_border.is_some()
                    || v.selection_toolbar_icon.is_some()
                    || v.selection_toolbar_icon_hover.is_some()
                    || v.selection_toolbar_icon_active.is_some()
                    || v.card_border.is_some()
                    || v.bevel_light.is_some()
                    || v.bevel_dark.is_some()
                    || v.surface_pattern_color.is_some()
                    || v.palette.interaction != crate::InteractionOverrides::default()
                    || v.palette.text_on_accent != crate::WHITE
                    || v.has_inks
            })
    }

    /// 从注册表中的原始主题应用选择。过期的 ID 仅让对应一组回到默认值。
    pub fn customized(&self, colorway: Option<&str>, rhythm: Option<&str>) -> Self {
        self.customized_with_groups(colorway, rhythm, None)
    }

    /// 从注册表中的原始主题应用配色、节奏与泛化声明式选项组。
    pub fn customized_with_groups(
        &self,
        colorway: Option<&str>,
        rhythm: Option<&str>,
        group_values: Option<&std::collections::BTreeMap<String, String>>,
    ) -> Self {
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
        for group in &self.options.groups {
            let selected = group_values
                .and_then(|map| map.get(&group.label.id))
                .map(String::as_str);
            match &group.kind {
                ThemeOptionGroupKind::Toggle { default, overlay } => {
                    let enabled = match selected {
                        Some("true") => true,
                        Some("false") => false,
                        _ => *default,
                    };
                    if enabled {
                        overlay.apply_to_theme(&mut theme);
                    }
                }
                ThemeOptionGroupKind::Select {
                    default_id,
                    choices,
                } => {
                    let effective = match selected {
                        Some("") => None,
                        Some(id) => Some(id),
                        None => default_id.as_deref(),
                    };
                    if let Some(id) = effective
                        && let Some(choice) = choices.iter().find(|c| c.label.id == id)
                    {
                        choice.overlay.apply_to_theme(&mut theme);
                    }
                }
            }
        }
        theme
    }
}
