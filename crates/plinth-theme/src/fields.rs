//! V1 颜色字段目录。解析器写入显式值，工作室和网页读取同一套派生色。

use crate::{Palette, Rgba, SyntaxOverrides, ThemeLayout, ThemeVariant};

/// 工作室界面配色分组。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChromeGroup {
    /// 窗口和标签。
    Frame,
    /// 卡片、控件和浮层。
    Controls,
    /// 文件行和编辑区。
    Editor,
}

// 普通字段直接读写 Palette。可选字段只在展示时计算缺省色，不能把它写回文件。
macro_rules! chrome_fields {
    (@read $p:ident, text_on_accent) => { $p.control_colors($p.editor_surface()).primary.normal.foreground };
    (@read $p:ident, $key:ident) => { $p.$key };
    (|$v:ident, $p:ident, $layout:ident|
        palette { $($key:ident: $group:ident,)* }
        variant { $($extra:ident: $eg:ident => $fallback:expr,)* }
        interaction { $($state:ident: $sg:ident => $derived:expr,)* }
    ) => {
        /// 可编辑的界面颜色，顺序与分组索引一致。
        pub const CHROME_KEYS: [&str; 48] = [
            $(stringify!($key),)* $(stringify!($extra),)* $(stringify!($state),)*
        ];

        impl ChromeGroup {
            /// 此组包含的全部字段下标。
            pub fn indices(self) -> impl Iterator<Item = usize> {
                const GROUPS: [ChromeGroup; CHROME_KEYS.len()] = [
                    $(ChromeGroup::$group,)* $(ChromeGroup::$eg,)* $(ChromeGroup::$sg,)*
                ];
                (0..GROUPS.len()).filter(move |&i| GROUPS[i] == self)
            }
        }

        impl ThemeVariant {
            pub(crate) fn set_chrome(&mut self, key: &str, color: Rgba) -> bool {
                match key {
                    $(stringify!($key) => self.palette.$key = color,)*
                    $(stringify!($extra) => self.$extra = Some(color),)*
                    $(stringify!($state) => self.palette.interaction.$state = Some(color),)*
                    _ => return false,
                }
                true
            }

            /// 读取当前布局下的界面色，包括文件树选中色和交互状态的回退。
            pub fn chrome_color(&self, key: &str, $layout: &ThemeLayout) -> Option<Rgba> {
                let $v = self;
                let $p = &self.palette;
                Some(match key {
                    $(stringify!($key) => chrome_fields!(@read $p, $key),)*
                    $(stringify!($extra) => $fallback,)*
                    $(stringify!($state) => $derived,)*
                    _ => return None,
                })
            }

            pub(crate) fn optional_chrome(&self) -> impl Iterator<Item = (&'static str, Rgba)> {
                [ $((stringify!($extra), self.$extra),)* $((stringify!($state), self.palette.interaction.$state),)* ]
                    .into_iter().filter_map(|(key, value)| Some((key, value?)))
            }
        }
    };
}

chrome_fields! { |v, p, layout|
    palette {
        top_bar_bg: Frame, sidebar_bg: Frame, editor_bg: Frame, status_bar_bg: Frame,
        tab_fill: Frame, tab_divider: Frame,
        group_bg: Controls, group_border: Controls, separator: Controls,
        control_bg: Controls, control_border: Controls, border: Controls,
        popup_border: Controls, shadow: Controls, scrim: Controls, hover: Controls,
        selected: Controls, selected_inactive: Controls, selected_unfocused: Controls,
        switch_off: Controls, switch_knob: Controls, text_on_accent: Controls,
        folder: Editor, current_line: Editor, indent_guide: Editor, indent_guide_active: Editor,
        match_brace: Editor, search_match: Editor, search_current: Editor, caret: Editor,
        scrollbar: Editor, scrollbar_active: Editor,
    }
    variant {
        card_border: Controls => v.card_border.unwrap_or(p.border),
        bevel_light: Controls => v.bevel_light.unwrap_or_else(|| Rgba::hex(0xffffff).alpha(if p.dark { 0.22 } else { 0.85 })),
        bevel_dark: Controls => v.bevel_dark.unwrap_or_else(|| Rgba::hex(0).alpha(if p.dark { 0.55 } else { 0.35 })),
        surface_pattern_color: Controls => v.surface_pattern_color.unwrap_or(p.text),
        selection_toolbar_bg: Editor => v.selection_toolbar_bg.unwrap_or_else(|| p.toolbar_bg(false)),
        selection_toolbar_border: Editor => v.selection_toolbar_border.unwrap_or_else(|| p.popup_border.alpha(0.0)),
        selection_toolbar_icon: Editor => v.selection_toolbar_icon.unwrap_or(p.text_muted),
        selection_toolbar_icon_hover: Editor => v.selection_toolbar_icon_hover.unwrap_or_else(|| v.selection_toolbar_icon.unwrap_or(p.text_muted)),
        selection_toolbar_icon_active: Editor => v.selection_toolbar_icon_active.unwrap_or(p.accent),
        tree_selected_bg: Editor => v.workspace_colors(layout, p).row.selected.background,
        tree_selected_text: Editor => v.workspace_colors(layout, p).row.selected.foreground,
    }
    interaction {
        primary_hover: Controls => p.control_colors(p.editor_surface()).primary.hover.background,
        primary_pressed: Controls => p.control_colors(p.editor_surface()).primary.pressed.background,
        hover_text: Controls => p.control_colors(p.editor_surface()).ghost.hover.foreground,
        tab_hover: Frame => p.tab_colors(p.top_bar_bg).hover.background,
        sidebar_hover: Editor => v.workspace_colors(layout, p).row.hover.background,
    }
}

// 只有基础色写入 Palette。其余词法类继承基础色，单独覆盖时不改变来源。
macro_rules! syntax_fields {
    (@base base) => { true };
    (@base inherit) => { false };
    (@slot $p:ident, base, $name:ident) => { Some(&mut $p.$name) };
    (@slot $p:ident, inherit, $name:ident) => { None };
    ($($kind:ident: $key:literal => $mode:ident($fallback:ident),)*) => {
        /// 词法类与 V1 样式数组共享顺序。
        #[derive(Clone, Copy)]
        pub enum SyntaxField {
            $(#[doc = $key] $kind,)*
        }

        /// 全部可编辑语法颜色，按词法类顺序排列。
        pub const SYNTAX_KEYS: [&str; 21] = [$($key,)*];

        impl SyntaxField {
            /// 与语法颜色键一一对应。
            pub const ALL: [Self; SYNTAX_KEYS.len()] = [$(Self::$kind,)*];

            /// 返回应用覆盖后的颜色。
            #[inline]
            pub fn color(self, palette: &Palette, styles: &SyntaxOverrides) -> Rgba {
                styles.entries[self as usize].color.unwrap_or(match self {
                    $(Self::$kind => palette.$fallback,)*
                })
            }

            pub(crate) fn is_base(self) -> bool {
                match self {
                    $(Self::$kind => syntax_fields!(@base $mode),)*
                }
            }

            pub(crate) fn base_mut(self, palette: &mut Palette) -> Option<&mut Rgba> {
                match self {
                    $(Self::$kind => syntax_fields!(@slot palette, $mode, $fallback),)*
                }
            }
        }
    };
}

syntax_fields! {
    Text: "text" => base(syntax_text),
    Keyword: "keyword" => base(syntax_keyword),
    Builtin: "builtin" => base(syntax_builtin),
    Type: "type" => inherit(syntax_builtin),
    String: "string" => base(syntax_string),
    Escape: "escape" => inherit(syntax_number),
    Number: "number" => base(syntax_number),
    Comment: "comment" => base(syntax_comment),
    Function: "function" => base(syntax_function),
    Decorator: "decorator" => base(syntax_decorator),
    Property: "property" => base(syntax_property),
    Variable: "variable" => inherit(syntax_property),
    Tag: "tag" => inherit(syntax_keyword),
    Attribute: "attribute" => inherit(syntax_property),
    Heading: "heading" => inherit(syntax_decorator),
    Emphasis: "emphasis" => inherit(syntax_builtin),
    Strong: "strong" => inherit(syntax_keyword),
    Link: "link" => inherit(syntax_function),
    Inserted: "inserted" => inherit(syntax_string),
    Deleted: "deleted" => inherit(error),
    Warning: "warning" => inherit(warning),
}
