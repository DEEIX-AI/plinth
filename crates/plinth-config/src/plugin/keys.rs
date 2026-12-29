//! 资源扩展清单中各类对象接受的键与各枚举字段接受的取值。
//!
//! 解析代码按这些表判断键与取值是否有效，结构说明文件 `plugin.schema.json` 与之保持一致。

/// 清单顶层的键。`$schema` 供编辑器查找结构说明；`winc` 与空 `permissions` 仅保留兼容已发布的官方语言包。
pub const ROOT_FIELDS: &[&str] = &[
    "$schema",
    "id",
    "name",
    "version",
    "description",
    "platforms",
    "winc",
    "permissions",
    "contributes",
];

/// `contributes` 的键，出现其他键时报告问题。
pub const CONTRIBUTION_FIELDS: &[&str] = &[
    "themes",
    "styleOverlays",
    "iconThemes",
    "templates",
    "panels",
    "localizations",
];

/// `platforms` 中的系统名称。
pub const PLATFORM_NAMES: &[&str] = &["macos", "linux", "windows"];

/// `contributes.panels[].groups[].icon` 允许引用的内置图标名称（须与 `plinth-app` 的 `UiIcon` 一一对应）。
pub const PANEL_GROUP_ICONS: &[&str] = &[
    "align-left",
    "bookmark",
    "box",
    "braces",
    "calendar",
    "check-circle",
    "clipboard",
    "code",
    "compose-new",
    "database",
    "file-code",
    "file-plus",
    "file-spreadsheet",
    "file-text",
    "files",
    "folder",
    "git-branch",
    "globe",
    "hash",
    "heading-1",
    "highlighter",
    "history",
    "image",
    "info",
    "link",
    "list",
    "list-ordered",
    "list-tree",
    "markdown",
    "notebook",
    "package",
    "palette",
    "paperclip",
    "pencil",
    "pin",
    "plus",
    "puzzle",
    "quote",
    "search",
    "sigma",
    "sliders",
    "square-check",
    "table",
    "teacup",
    "terminal",
    "workflow",
];
