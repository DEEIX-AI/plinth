//! 文件图标的来源和回退规则。视图提供原始名称与目录状态，图标源自行决定匹配方式。
//! 只有系统图标按扩展名缓存。按文件名或配色匹配的图标包可独立实现 Provider。

use std::rc::Rc;

use plinth_config::FileIcons;
use plinth_editor::EntryKind;
use plinth_preview::image::Pixels;
use plinth_render::Color;

use super::App;
use crate::icons::FileGlyph;
use crate::theme::Palette;

#[cfg(target_os = "linux")]
mod linux;
mod system;
pub(super) use system::SystemIcons;
#[cfg(any(target_os = "macos", windows))]
pub(crate) use system::unpremultiply;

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

/// 视图仅处理绘制形式，不需要知道位图来自平台还是图标包。
pub(crate) enum FileIcon {
    Glyph(FileGlyph, Color),
    Folder { expanded: bool, color: Color },
    Bitmap(Rc<Pixels>),
}

pub(crate) struct Resolver<'a> {
    palette: &'a Palette,
    provider: Option<&'a dyn Provider>,
}

impl App {
    pub(crate) fn file_icons(&self) -> Resolver<'_> {
        let provider: Option<&dyn Provider> = match self.effective_file_icons() {
            FileIcons::Plinth => None,
            FileIcons::System => Some(&self.frame.system_icons),
        };
        Resolver {
            palette: &self.palette,
            provider,
        }
    }
}

impl Resolver<'_> {
    /// 显式选择图标源时预留图标列，即使某个位图仍在加载也不会挤动文字。
    pub(crate) fn prefers_icons(&self) -> bool {
        self.provider.is_some()
    }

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
        assert!(icons.prefers_icons());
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
        assert!(!builtin.prefers_icons());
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
