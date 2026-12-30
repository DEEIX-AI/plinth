//! 文件图标的来源和回退规则。视图提供原始名称与目录状态，图标源自行决定匹配方式。
//! 只有系统图标按扩展名缓存。按文件名或配色匹配的图标包可独立实现 Provider。

use std::rc::Rc;

use plinth_config::FileIcons;
use plinth_editor::EntryKind;
use plinth_preview::image::Pixels;

use super::App;
use crate::icons::FileIcon;
use crate::theme::Palette;

#[cfg(any(target_os = "macos", test))]
mod system;
#[cfg(target_os = "macos")]
pub(super) use system::SystemIcons;
#[cfg(target_os = "macos")]
pub(crate) use system::unpremultiply;

/// 当前平台可选的内置文件图标来源（仅 macOS 开放系统图标）。
pub(crate) const BUILTIN_FILE_ICONS: &[FileIcons] = if cfg!(target_os = "macos") {
    &[FileIcons::Theme, FileIcons::Plinth, FileIcons::System]
} else {
    &[FileIcons::Theme, FileIcons::Plinth]
};

/// 原始文件名保留大小写与扩展名，不受侧栏隐藏 Markdown 后缀影响。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IconTarget<'a> {
    File(&'a str),
    Folder { name: &'a str, expanded: bool },
}

impl<'a> IconTarget<'a> {
    pub(crate) fn entry(kind: EntryKind, name: &'a str, expanded: bool) -> Self {
        match kind {
            EntryKind::File => Self::File(name),
            EntryKind::Dir => Self::Folder { name, expanded },
        }
    }

    fn basename(self) -> Self {
        let leaf = |name: &'a str| name.rsplit(['/', '\\']).next().unwrap_or_default();
        match self {
            Self::File(name) => Self::File(leaf(name)),
            Self::Folder { name, expanded } => Self::Folder {
                name: leaf(name),
                expanded,
            },
        }
    }
}

/// 渲染时同步查询。未匹配或位图尚未就绪时返回 None，宿主在本帧使用内置图标。
pub(crate) trait Provider {
    fn lookup(&self, target: IconTarget<'_>, dark: bool) -> Option<Rc<Pixels>>;
}

pub(crate) struct Resolver<'a> {
    palette: &'a Palette,
    provider: Option<&'a dyn Provider>,
}

impl App {
    // 旧配置可能只记录图标包标识。即使包不可用，也按显式选择回退到内置图标。
    fn file_icon_preference(&self) -> FileIcons {
        if self.config.ui_file_icon_theme.is_some() {
            return FileIcons::Plinth;
        }
        match self.config.ui_file_icons.unwrap_or_default() {
            FileIcons::System if !cfg!(target_os = "macos") => FileIcons::Plinth,
            choice => choice,
        }
    }

    pub(crate) fn show_file_icons(&self) -> bool {
        self.config
            .ui_show_file_icons
            .unwrap_or_else(|| self.file_icon_preference() != FileIcons::Hidden)
    }

    pub(crate) fn show_tree_icons(&self) -> bool {
        self.config
            .ui_show_file_icons
            .unwrap_or_else(|| match self.file_icon_preference() {
                FileIcons::Hidden => false,
                FileIcons::Theme => self.theme.active.layout.tree_icons.unwrap_or(true),
                _ => true,
            })
    }

    pub(crate) fn file_icons(&self) -> Resolver<'_> {
        let provider: Option<&dyn Provider> = match self.file_icon_preference() {
            FileIcons::Theme | FileIcons::Plinth => self.desktop_icon_provider(),
            #[cfg(target_os = "macos")]
            FileIcons::System => Some(&self.frame.system_icons),
            #[cfg(not(target_os = "macos"))]
            FileIcons::System => None,
            FileIcons::Hidden => None,
        };
        Resolver {
            palette: &self.palette,
            provider,
        }
    }
}

impl Resolver<'_> {
    pub(crate) fn resolve(&self, target: IconTarget<'_>) -> FileIcon {
        let target = target.basename();
        if let Some(icon) = self
            .provider
            .and_then(|p| p.lookup(target, self.palette.dark))
        {
            return FileIcon::Bitmap(icon);
        }
        match target {
            IconTarget::File(name) => {
                let (glyph, color) = self.palette.file_icon(name);
                FileIcon::Glyph(glyph, color)
            }
            IconTarget::Folder { expanded, .. } => FileIcon::Folder {
                expanded,
                color: self.palette.folder,
            },
        }
    }
}

impl App {
    /// 内置和系统图标沿用原设置值，扩展选择用稳定的包与主题 ID 跨重启保存。
    pub(crate) fn file_icon_choice(&self) -> usize {
        self.desktop_file_icon_choice().unwrap_or_else(|| {
            let choice = match self.file_icon_preference() {
                FileIcons::Hidden => FileIcons::Plinth,
                other => other,
            };
            BUILTIN_FILE_ICONS
                .iter()
                .position(|v| *v == choice)
                .unwrap_or_default()
        })
    }

    pub(crate) fn file_icon_label(&self, index: usize) -> &str {
        use plinth_i18n::t;
        match BUILTIN_FILE_ICONS.get(index) {
            Some(FileIcons::Theme) => t!("settings-surface-theme"),
            Some(FileIcons::Plinth | FileIcons::Hidden) => t!("settings-file-icons-plinth"),
            Some(FileIcons::System) => t!("settings-file-icons-system"),
            None => self.desktop_file_icon_label(index),
        }
    }

    pub(super) fn set_icon_theme(&mut self, source: FileIcons, key: Option<String>) {
        // 旧版把隐藏文件图标存成一种来源，切换图标包时保留其可见性。
        if self.file_icon_preference() == FileIcons::Hidden {
            self.config.ui_show_file_icons.get_or_insert(false);
        }
        self.config.ui_file_icons = Some(source);
        self.config.ui_file_icon_theme = key;
    }

    pub(crate) fn choose_file_icons(&mut self, index: usize) {
        if let Some(&builtin) = BUILTIN_FILE_ICONS.get(index) {
            self.set_icon_theme(builtin, None);
        } else if !self.choose_desktop_file_icons(index) {
            return;
        }
        self.settings.snapshots.invalidate_all();
        self.relayout();
        self.save_config();
        self.request_redraw();
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::*;

    impl Provider for plinth_plugin::IconPack {
        fn lookup(&self, target: IconTarget<'_>, dark: bool) -> Option<Rc<Pixels>> {
            match target {
                IconTarget::File(name) => self.file(name, dark),
                IconTarget::Folder { name, expanded } => self.folder(name, expanded, dark),
            }
        }
    }

    impl App {
        fn icon_pack(&self) -> Option<&plinth_plugin::IconPack> {
            if !self.extensions_enabled() {
                return None;
            }
            let key = match self.file_icon_preference() {
                FileIcons::Theme => self.theme.active.meta.file_icon_theme.as_ref()?,
                FileIcons::Plinth => self.config.ui_file_icon_theme.as_ref()?,
                _ => return None,
            };
            self.extensions.icon_packs.iter().find(|p| &p.key == key)
        }

        pub(super) fn desktop_icon_provider(&self) -> Option<&dyn Provider> {
            self.icon_pack().map(|p| p as &dyn Provider)
        }

        pub(crate) fn enter_icon_theme(&self) -> impl Drop + use<> {
            crate::icons::theme::enter(self.icon_pack().and_then(|p| p.ui_icons(self.palette.dark)))
        }

        pub(crate) fn icon_pack_count(&self) -> usize {
            if self.extensions_enabled() {
                self.extensions.icon_packs.len()
            } else {
                0
            }
        }

        pub(super) fn desktop_file_icon_choice(&self) -> Option<usize> {
            if self.extensions_enabled()
                && let Some(key) = &self.config.ui_file_icon_theme
                && let Some(index) = self
                    .extensions
                    .icon_packs
                    .iter()
                    .position(|p| &p.key == key)
            {
                return Some(BUILTIN_FILE_ICONS.len() + index);
            }
            None
        }

        pub(super) fn desktop_file_icon_label(&self, index: usize) -> &str {
            self.extensions
                .icon_packs
                .get(index - BUILTIN_FILE_ICONS.len())
                .map_or("", |p| p.label.as_str())
        }

        pub(super) fn choose_desktop_file_icons(&mut self, index: usize) -> bool {
            if !self.extensions_enabled() {
                return false;
            }
            let Some(pack) = self
                .extensions
                .icon_packs
                .get(index - BUILTIN_FILE_ICONS.len())
            else {
                return false;
            };
            self.set_icon_theme(FileIcons::Plinth, Some(pack.key.clone()));
            true
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    pub(crate) fn enter_icon_theme(&self) -> Option<std::convert::Infallible> {
        None
    }

    fn desktop_icon_provider(&self) -> Option<&dyn Provider> {
        None
    }

    pub(crate) fn icon_pack_count(&self) -> usize {
        0
    }

    fn desktop_file_icon_choice(&self) -> Option<usize> {
        None
    }

    fn desktop_file_icon_label(&self, _index: usize) -> &str {
        ""
    }

    fn choose_desktop_file_icons(&mut self, _index: usize) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 模拟只覆盖一个文件名和一种目录的图标包，无需操作系统或窗口。
    struct SamplePack(Rc<Pixels>);

    impl Provider for SamplePack {
        fn lookup(&self, target: IconTarget<'_>, dark: bool) -> Option<Rc<Pixels>> {
            match target {
                IconTarget::File("README.md") if dark => Some(self.0.clone()),
                IconTarget::Folder {
                    name: "src",
                    expanded: true,
                } => Some(self.0.clone()),
                _ => None,
            }
        }
    }

    #[test]
    fn provider_sees_names_and_appearance_before_system_extension_matching() {
        let pack = SamplePack(Rc::new(Pixels {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
        }));
        let icons = Resolver {
            palette: Palette::for_dark(true),
            provider: Some(&pack),
        };
        let readme = IconTarget::File("/notes/README.md");
        assert!(matches!(icons.resolve(readme), FileIcon::Bitmap(p) if Rc::ptr_eq(&p, &pack.0)));
        assert!(matches!(
            icons.resolve(IconTarget::File("other.md")),
            FileIcon::Glyph(..)
        ));
        let light = Resolver {
            palette: Palette::for_dark(false),
            ..icons
        };
        assert!(matches!(light.resolve(readme), FileIcon::Glyph(..)));
        let folder = |expanded| IconTarget::entry(EntryKind::Dir, r"project\src", expanded);
        assert!(matches!(light.resolve(folder(true)), FileIcon::Bitmap(_)));
        assert!(matches!(
            light.resolve(folder(false)),
            FileIcon::Folder {
                expanded: false,
                ..
            }
        ));
    }

    #[test]
    fn missing_assets_use_the_same_plinth_glyph_and_color_as_no_provider() {
        let palette = Palette::for_dark(false);
        let builtin = Resolver {
            palette,
            provider: None,
        };
        let pack = SamplePack(Rc::new(Pixels {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
        }));
        let custom = Resolver {
            palette,
            provider: Some(&pack),
        };
        let expected = palette.file_icon("Dockerfile");
        for icons in [builtin, custom] {
            let FileIcon::Glyph(glyph, color) = icons.resolve(IconTarget::File("Dockerfile"))
            else {
                panic!("missing Plinth glyph");
            };
            assert_eq!((glyph, color), expected);
            assert!(matches!(
                icons.resolve(IconTarget::Folder { name: "docs", expanded: true }),
                FileIcon::Folder { expanded: true, color } if color == palette.folder
            ));
        }
    }
}
