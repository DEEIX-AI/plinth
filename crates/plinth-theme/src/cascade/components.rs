use serde::Deserialize;

use super::{Layers, Resolved, Source};
use crate::{BorderStyle, ManifestError, manifest::bounded};

/// 一个作用域的圆角声明。省略时继续继承，零表示直角。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Radius<T> {
    /// 逻辑像素。
    pub radius: Option<T>,
}

/// 文件树允许单独设置选中行。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FileTreeRadii {
    /// 文件树的组件默认值。
    pub radius: Option<u8>,
    /// 选中行的局部覆盖。
    pub selected: Radius<u8>,
}

/// 设置窗口的局部声明。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// 分类栏，未声明的属性沿用工作区侧栏。
    pub sidebar: SettingsSidebar,
}

/// 设置分类栏的逐项覆盖。颜色先按层取值，再由各个明暗变体解析引用。
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct SettingsSidebar<C = Option<String>, R = Option<u8>> {
    /// 分类栏底色。
    pub bg: C,
    /// 分类名称。
    pub text: C,
    /// 图标及折叠箭头。
    pub icon: C,
    /// 悬停底色。
    pub hover_bg: C,
    /// 悬停前景。
    pub hover_text: C,
    /// 当前项底色。
    pub selected_bg: C,
    /// 当前项前景。
    pub selected_text: C,
    /// 分类行圆角，逻辑像素。
    pub radius: R,
}

/// 工作区卡片共享的边框默认值。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Border {
    /// 工作区统一线型。
    pub style: Option<BorderStyle>,
    /// 宽度为零时不绘制。
    pub width: Option<f32>,
}

/// 编辑卡片和侧栏的局部声明。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    /// 卡片圆角。
    pub radius: Option<u8>,
    /// 未指定时继承工作区宽度。
    pub border_width: Option<f32>,
}

/// 界面文字属性。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiText {
    /// 主字号，单位为逻辑像素。
    pub size: Option<u8>,
}

/// 参与界面样式继承的文字角色。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextRoles {
    /// 界面文字，独立于阅读、代码与终端。
    pub ui: UiText,
}

/// 单层的组件样式声明。只包含显式值，独立于主题包的格式版本。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StyleLayer {
    /// 全局形状。
    pub shape: Radius<u8>,
    /// 工作区边框。
    pub border: Border,
    /// 字号角色。
    pub typography: TextRoles,
    /// 组件和状态覆盖。
    pub components: Components,
}

/// 行内代码、代码块与表格圆角的上限，供清单和工作室共用。
pub const MAX_CONTENT_RADIUS: f32 = 128.0;

// 普通组件的名称、数值类型和上限只列一次。文件树还有选中状态，单独声明。
macro_rules! component_radii {
    ($($name:ident: $slot:ty => $ty:ident <= $max:expr,)*) => {
        /// 按组件组织的局部声明。
        #[derive(Clone, Debug, Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct Components {
            $(#[doc = stringify!($name)] pub $name: $slot,)*
            /// 文件树与选中行。
            pub file_tree: FileTreeRadii,
            /// 设置窗口。
            pub settings: Settings,
        }

        /// 加载时生成的有效圆角，缺省项交由宿主决定。
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct ResolvedRadii {
            $(#[doc = stringify!($name)] pub $name: Option<Resolved<$ty>>,)*
            /// 文件树选中行。
            pub file_tree_selected: Option<Resolved<u8>>,
        }

        impl StyleLayer {
            fn validate_radii(&self) -> Result<(), ManifestError> {
                bounded(self.shape.radius, "shape.radius", 0..=10)?;
                let c = &self.components;
                $(bounded(
                    c.$name.radius,
                    concat!("components.", stringify!($name), ".radius"),
                    <$ty>::default()..=$max,
                )?;)*
                bounded(c.settings.sidebar.radius, "components.settings.sidebar.radius", 0..=20)?;
                bounded(c.file_tree.radius, "components.file_tree.radius", 0..=20)?;
                bounded(c.file_tree.selected.radius, "components.file_tree.selected.radius", 0..=20)?;
                Ok(())
            }
        }

        impl Layers<'_, StyleLayer> {
            fn resolve_radii(&self, global: Option<Resolved<u8>>) -> ResolvedRadii {
                ResolvedRadii {
                    $($name: self.property(global, |l| l.components.$name.radius, None),)*
                    file_tree_selected: self.property(
                        global,
                        |l| l.components.file_tree.radius,
                        Some(|l| l.components.file_tree.selected.radius),
                    ),
                }
            }
        }
    };
}

component_radii! {
    editor: Surface => u8 <= 32,
    sidebar: Surface => u8 <= 32,
    control: Radius<u8> => u8 <= 16,
    popup: Radius<u8> => u8 <= 24,
    tab: Radius<u8> => u8 <= 16,
    selection: Radius<u8> => u8 <= 10,
    scrollbar: Radius<u8> => u8 <= 12,
    inline_code: Radius<f32> => f32 <= MAX_CONTENT_RADIUS,
    code_block: Radius<f32> => f32 <= MAX_CONTENT_RADIUS,
    table: Radius<f32> => f32 <= MAX_CONTENT_RADIUS,
    checkbox: Radius<f32> => f32 <= 12.0,
    mark: Radius<f32> => f32 <= 12.0,
}

/// 供工作区和编辑器共用的解析结果。缺省项仍交给宿主决定。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedStyles {
    /// 设置分类栏。颜色引用在切换配色时按变体解析。
    pub settings_sidebar: SettingsSidebar<Option<Resolved<String>>, Option<Resolved<u8>>>,
    /// 组件圆角。
    pub radii: ResolvedRadii,
    /// 工作区统一线型。
    pub border_style: Option<Resolved<BorderStyle>>,
    /// 编辑卡片边框宽度。
    pub editor_border_width: Option<Resolved<f32>>,
    /// 侧栏边框宽度。
    pub sidebar_border_width: Option<Resolved<f32>>,
    /// 界面基准字号。
    pub ui_size: Option<Resolved<u8>>,
}

impl StyleLayer {
    fn validate(&self) -> Result<(), ManifestError> {
        self.validate_radii()?;
        let c = &self.components;
        for (value, path) in [
            (self.border.width, "border.width"),
            (c.editor.border_width, "components.editor.border_width"),
            (c.sidebar.border_width, "components.sidebar.border_width"),
        ] {
            bounded(value, path, 0.0..=6.0)?;
        }
        bounded(self.typography.ui.size, "typography.ui.size", 12..=16)?;
        Ok(())
    }
}

impl Layers<'_, StyleLayer> {
    /// 加载或编辑时解析。先校验每层，包括被更高层覆盖的值。
    ///
    /// # Errors
    ///
    /// 任一属性越界时返回其声明路径。
    pub fn resolve(&self) -> Result<ResolvedStyles, ManifestError> {
        for (_, layer) in self.ordered() {
            layer.validate()?;
        }
        let width = self.lookup(Source::Global, |l| l.border.width);
        let radii = self.resolve_radii(self.lookup(Source::Global, |l| l.shape.radius));
        let color = |read: fn(&SettingsSidebar) -> &Option<String>| {
            self.lookup(Source::Component, |l| {
                read(&l.components.settings.sidebar).clone()
            })
        };
        Ok(ResolvedStyles {
            radii,
            settings_sidebar: SettingsSidebar {
                bg: color(|s| &s.bg),
                text: color(|s| &s.text),
                icon: color(|s| &s.icon),
                hover_bg: color(|s| &s.hover_bg),
                hover_text: color(|s| &s.hover_text),
                selected_bg: color(|s| &s.selected_bg),
                selected_text: color(|s| &s.selected_text),
                radius: self
                    .lookup(Source::Component, |l| l.components.settings.sidebar.radius)
                    .or(radii.sidebar),
            },
            border_style: self.lookup(Source::Global, |l| l.border.style),
            editor_border_width: self.property(width, |l| l.components.editor.border_width, None),
            sidebar_border_width: self.property(width, |l| l.components.sidebar.border_width, None),
            ui_size: self.lookup(Source::Global, |l| l.typography.ui.size),
        })
    }
}
