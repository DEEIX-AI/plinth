//! 属性面板的控件协议。布局与宿主直接共享类型和路径。

use super::path::PathStep;

/// 属性面板中可命中的控件或行背景。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PropertyControl {
    /// 展开或折叠属性面板。
    Toggle,
    /// 显示 YAML 源码。
    Source,
    /// 返回字段视图。
    Fields,
    /// 放弃源码编辑草稿。
    Cancel,
    /// 编辑 YAML 原文。
    Raw,
    /// 打开新增属性菜单。
    Add,
    /// 顶层字段的操作，使用当前面板的行号。
    Row(usize, RowAction),
    /// 嵌套字段的操作，使用实际 YAML 路径。
    Nested(Vec<PathStep>, NestedAction),
}

/// 顶层属性控件动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowAction {
    /// 仅为悬停及编辑中状态绘制行背景。
    Highlight,
    /// 编辑值。
    Value,
    /// 重命名。
    Name,
    /// 打开转换菜单。
    Type,
    /// 删除字段。
    Delete,
    /// 添加列表项。
    AddItem,
    /// 删除指定列表项。
    RemoveItem(usize),
}

/// 嵌套属性控件动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NestedAction {
    /// 编辑标量。
    Value,
    /// 重命名映射的键。
    Key,
    /// 切换复选框。
    Bool,
    /// 打开转换菜单。
    Type,
    /// 添加映射键。
    AddKey,
    /// 添加序列项。
    AddItem,
    /// 删除当前值。
    Delete,
}
