//! 文件树只持有示例行的顺序和显隐。打开浮层时一次计算，不扫描或修改工作区。
use super::Setting;
use plinth_config::{Config, FileTreeSortOrder, FileTreeVisibility};
use std::path::Path;

#[derive(Debug)]
pub(crate) enum WorkspaceSample {
    Outline,
    Density,
    Menu,
    Tabs,
    Layout,
    Sort {
        order: FileTreeSortOrder,
        positions: [usize; 3],
    },
    Filter {
        mode: FileTreeVisibility,
        typing: bool,
        visible: [bool; 4],
    },
}

impl WorkspaceSample {
    pub const FILES: [&str; 4] = ["Trip.md", "sync.log", "notes.tmp", "Bay.png"];
    pub const RULE: &str = "*.log";
    // 文件名、创建时间、修改时间。固定输入避免依赖系统的日期格式。
    pub const NOTES: [(&str, &str, &str); 3] = [
        ("Bay.md", "08:10", "10:30"),
        ("Map.md", "11:45", "08:20"),
        ("Atlas.md", "09:30", "12:45"),
    ];

    pub fn new(setting: Setting, config: &Config) -> Self {
        match setting {
            Setting::Outline => Self::Outline,
            Setting::SidebarDensity => Self::Density,
            Setting::TreeMenuStyle => Self::Menu,
            Setting::TabBarMode => Self::Tabs,
            Setting::LayoutPreset => Self::Layout,
            Setting::FileTreeSortOrder => {
                use FileTreeSortOrder::*;
                let order = config.file_tree_sort_order.unwrap_or_default();
                let mut indices = [0, 1, 2];
                indices.sort_by(|&i, &j| {
                    let (a, created, modified) = Self::NOTES[i];
                    let (b, other_created, other_modified) = Self::NOTES[j];
                    match order {
                        NameAsc => plinth_editor::natural_cmp(a, b),
                        NameDesc => plinth_editor::natural_cmp(b, a),
                        CreatedDesc => other_created.cmp(created),
                        ModifiedDesc => other_modified.cmp(modified),
                    }
                });
                let mut positions = [0; 3];
                for (slot, id) in indices.into_iter().enumerate() {
                    positions[id] = slot;
                }
                Self::Sort { order, positions }
            }
            Setting::FilesVisibility | Setting::FilesExclude => {
                let typing = setting == Setting::FilesExclude;
                let mode = if typing {
                    FileTreeVisibility::Custom
                } else {
                    config.files_visibility.unwrap_or_default()
                };
                let visible = Self::FILES.map(|name| match mode {
                    FileTreeVisibility::All => true,
                    FileTreeVisibility::SupportedOnly => {
                        plinth_editor::is_supported_file(Path::new(name))
                    }
                    FileTreeVisibility::Custom => !name.ends_with(&Self::RULE[1..]),
                });
                Self::Filter {
                    mode,
                    typing,
                    visible,
                }
            }
            _ => unreachable!("unknown workspace preview"),
        }
    }

    pub fn stages(&self) -> &'static [u64] {
        match self {
            Self::Outline => &[0, 720, 1620, 2470, 3200],
            Self::Filter { typing: true, .. } => &[0, 430, 570, 710, 850, 990, 1530],
            Self::Menu => &[0, 640, 1410, 2040],
            Self::Tabs => &[0, 980, 2450],
            _ => &[0, 960],
        }
    }
}
