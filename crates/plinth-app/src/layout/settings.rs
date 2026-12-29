//! 设置卡片的几何：分类、各项设置的行和控件、快捷键一页。

use super::*;

/// 标题量宽、预览按钮位置和实际绘制共用的字重。
pub(crate) const MEDIUM: plinth_render::Faux = plinth_render::Faux {
    bold: false,
    italic: false,
    weight: Some(500),
};

/// 二级设置页返回标题与卡片加粗文本共用的粗体参数。
pub(crate) const BOLD: plinth_render::Faux = plinth_render::Faux {
    bold: true,
    italic: false,
    weight: None,
};

mod about;
mod catalog;
mod controls;
pub(crate) mod extensions;
pub(crate) mod fonts;
mod geometry;
mod keys;
mod meta;
mod pages;
mod preview;
pub(crate) use preview::PreviewExample;
pub(crate) mod sync;
pub(crate) mod theme_studio;
pub(crate) mod themes;

pub use about::*;
#[cfg(not(target_arch = "wasm32"))]
pub use catalog::DesktopSetting;
#[allow(
    unused_imports,
    reason = "re-exports shared types to layout submodules"
)]
pub use catalog::{
    CONTENT_WIDTH_OPTIONS, FIRST_LINE_INDENT_OPTIONS, FONT_SIZE_OPTIONS, FileSwitch,
    LETTER_SPACING_OPTIONS, LINE_HEIGHT_OPTIONS, Label, PARAGRAPH_SPACING_OPTIONS, QuickFont,
    Setting, SettingControl, THEME_CHOICES, content_width_full_label, content_width_full_parts,
    content_width_label, content_width_option_parts, first_line_indent_label, font_size_label,
    font_size_option_parts, letter_spacing_label, letter_spacing_option_parts, line_height_label,
    line_height_option_parts, paragraph_spacing_label, paragraph_spacing_option_parts,
};
pub(crate) use catalog::{
    OPEN_FOLDER_OPTIONS, drop_folder_label, language_label, open_folder_label,
};
pub use controls::*;
pub use fonts::{FontPanel, FontSubpageLayout};
#[cfg(not(target_arch = "wasm32"))]
pub use geometry::PluginAction;
pub(crate) use geometry::SettingsMeasure;
#[allow(
    unused_imports,
    reason = "re-exports shared types to layout submodules"
)]
pub use geometry::{
    SettingRow, SettingsLayout, SettingsPart, SettingsView, description_lines, description_room,
    settings_thumb, settings_track,
};
pub use keys::*;
pub use meta::*;
#[allow(
    unused_imports,
    reason = "re-exports shared types to layout submodules"
)]
pub use pages::{Modules, Section, SettingsPage, search_sections};
pub use sync::{SyncFolderItem, SyncFolderList, SyncFoldersLayout};
