//! 文件树只持有示例行的顺序和显隐。打开浮层时一次计算，不扫描或修改工作区。
use super::Setting;
use plinth_config::{Config, FileTreeVisibility};
use std::path::Path;

#[derive(Debug)]
pub(crate) enum WorkspaceSample {
    Menu,
    Tabs,
    Surfaces,
    Layout,
    Filter {
        visible: [bool; 4],
        supported_only: bool,
    },
}

impl WorkspaceSample {
    pub const FILES: [&str; 4] = ["Trip.md", "sync.log", "notes.tmp", "Bay.png"];
    pub const RULE: &str = "*.log";

    pub fn new(setting: Setting, config: &Config) -> Self {
        match setting {
            Setting::TreeMenuStyle => Self::Menu,
            Setting::TabBarMode => Self::Tabs,
            Setting::SidebarSurface | Setting::EditorSurface | Setting::TabStyle => Self::Surfaces,
            Setting::LayoutPreset => Self::Layout,
            Setting::FilesExclude => {
                // “全部”暂不应用规则，演示用标明的“自定义”模式展示通配符的作用。
                let supported_only =
                    config.files_visibility == Some(FileTreeVisibility::SupportedOnly);
                let visible = Self::FILES.map(|name| {
                    !supported_only || plinth_editor::is_supported_file(Path::new(name))
                });
                Self::Filter {
                    visible,
                    supported_only,
                }
            }
            _ => unreachable!("unknown workspace preview"),
        }
    }

    pub fn stages(&self) -> &'static [u64] {
        match self {
            Self::Filter { .. } => &[0, 430, 570, 710, 850, 990, 1530],
            Self::Menu => &[0, 640, 1410, 2040],
            Self::Tabs => &[0, 980, 2450],
            Self::Surfaces => &[0],
            _ => &[0, 960],
        }
    }
}
