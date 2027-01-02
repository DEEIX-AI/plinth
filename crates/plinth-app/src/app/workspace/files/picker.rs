//! 各平台文件选择面板与窗口事件的连接。

use std::path::{Path, PathBuf};

#[cfg(not(target_os = "macos"))]
use plinth_i18n::t;

#[cfg(not(target_arch = "wasm32"))]
use super::DesktopPick;
use super::Pick;
use crate::app::{App, UserEvent};

/// Events sent back from native open and save file pickers.
#[derive(Debug)]
pub enum PickEvent {
    /// Open or save dialog closed (`None` when cancelled).
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; not called on wasm32")
    )]
    Picked(Pick, Option<PathBuf>),
    /// Portal file picker failed to open on Unix platforms outside macOS.
    #[cfg(all(unix, not(target_os = "macos")))]
    Failed(Pick, Option<String>),
}

impl From<PickEvent> for UserEvent {
    fn from(event: PickEvent) -> Self {
        Self::Pick(event)
    }
}

impl App {
    pub(in crate::app) fn handle_pick_event(&mut self, event: PickEvent) {
        match event {
            PickEvent::Picked(kind, path) => self.on_picked(kind, path),
            #[cfg(all(unix, not(target_os = "macos")))]
            PickEvent::Failed(kind, error) => self.pick_failed(kind, error.as_deref()),
        }
    }
}

/// 从系统文件选择器插入媒体时优先筛选的图片扩展名。
#[cfg(any(target_os = "macos", windows))]
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "avif", "heic",
];

impl App {
    /// 返回配置了且在磁盘上存在的「默认文件位置」，未配置或目录已不存在时返回 `None`。
    pub(in crate::app) fn default_file_location_dir(&self) -> Option<PathBuf> {
        self.config
            .default_file_location
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
            .filter(|p| plinth_backend::fs::is_dir(p))
    }

    /// 弹出系统的打开或另存为面板，选择完成后经事件循环回到 `on_picked`。
    ///
    /// macOS 上是系统的面板；Windows 上是系统的文件对话框；其他 Unix 平台通过 XDG 桌面门户由
    /// 桌面环境显示面板（`portal.rs`），门户不可用时说明原因（`App::pick_failed`）。
    pub(in crate::app) fn pick(&mut self, kind: Pick) {
        self.pick_in_directory(kind, None);
    }

    pub(in crate::app) fn pick_in_directory(&mut self, kind: Pick, directory: Option<PathBuf>) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let (name, default_dir) = self.pick_default_target(&kind);
        let dir = directory.or(default_dir);

        #[cfg(target_os = "macos")]
        self.open_macos_panel(kind, &name, dir.as_deref(), proxy);

        #[cfg(all(unix, not(target_os = "macos")))]
        open_portal_panel(kind, &name, dir.as_deref(), proxy);

        #[cfg(windows)]
        self.open_windows_panel(kind, &name, dir.as_deref(), proxy);

        #[cfg(not(any(unix, windows)))]
        {
            let _ = (kind, name, dir, proxy);
            self.flash(t!("workspace-drop-to-open"));
        }
    }

    /// 另存为默认使用原来的名字，从原来所在的目录开始；新文件从已打开的目录开始。
    fn pick_default_target(&self, kind: &Pick) -> (String, Option<PathBuf>) {
        match kind {
            Pick::SaveAs(id) => {
                let doc = self.editor.document(*id);
                let name = self.save_as_name(*id);
                let dir = doc
                    .and_then(|d| d.path.as_ref()?.parent().map(Path::to_path_buf))
                    .or_else(|| self.editor.root().map(Path::to_path_buf))
                    .or_else(|| self.default_file_location_dir());
                (name, dir)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Pick::Desktop(desktop) => match desktop {
                DesktopPick::CreateExtension(kind) => {
                    let name = match kind {
                        plinth_plugin::Starter::Theme => "author.theme",
                        plinth_plugin::Starter::Overlay => "author.overlay",
                        plinth_plugin::Starter::Icons => "author.icons",
                        plinth_plugin::Starter::Templates => "author.templates",
                    };
                    (name.to_owned(), None)
                }
                DesktopPick::ExportTheme(_) => ("theme.toml".to_owned(), None),
                DesktopPick::Export(format, id) => {
                    let doc = self.editor.document(*id);
                    let name = format.default_filename(doc.and_then(|d| d.path.as_deref()));
                    let dir = doc
                        .and_then(|d| d.path.as_ref()?.parent().map(Path::to_path_buf))
                        .or_else(|| self.editor.root().map(Path::to_path_buf));
                    (name, dir)
                }
                DesktopPick::ExportPath(format, source_path) => {
                    let name = format.default_filename(Some(source_path));
                    let dir = source_path
                        .parent()
                        .map(Path::to_path_buf)
                        .or_else(|| self.editor.root().map(Path::to_path_buf));
                    (name, dir)
                }
                DesktopPick::PluginPackage { .. }
                | DesktopPick::InstallTheme
                | DesktopPick::ImportFonts
                | DesktopPick::AddSyncFolder
                | DesktopPick::ImportTarget(_)
                | DesktopPick::Import(_) => (String::new(), None),
                DesktopPick::DefaultFileLocation => {
                    (String::new(), self.default_file_location_dir())
                }
                DesktopPick::ImageFolder(_) => (String::new(), None),
                DesktopPick::MoveTo(paths) => {
                    let dir = paths
                        .first()
                        .and_then(|p| p.parent().map(Path::to_path_buf))
                        .or_else(|| self.editor.root().map(Path::to_path_buf));
                    (String::new(), dir)
                }
            },
            Pick::InsertImage(id) | Pick::AttachFile(id) => {
                let dir = self
                    .editor
                    .document(*id)
                    .and_then(|d| d.path.as_ref()?.parent().map(Path::to_path_buf))
                    .or_else(|| self.editor.root().map(Path::to_path_buf));
                (String::new(), dir)
            }
            Pick::Open | Pick::OpenFolder => (String::new(), self.default_file_location_dir()),
            Pick::AddFolder => (String::new(), None),
        }
    }

    #[cfg(target_os = "macos")]
    fn open_macos_panel(
        &mut self,
        kind: Pick,
        name: &str,
        dir: Option<&Path>,
        proxy: crate::plinth::WindowProxy,
    ) {
        use crate::macos::{Panel, show_panel};

        let Some(window) = self.window.handle.clone() else {
            return;
        };
        let panel = match &kind {
            Pick::Open => Panel::Open {
                files: true,
                directories: true,
                dir,
                extensions: None,
            },
            Pick::Desktop(DesktopPick::PluginPackage { folder, .. }) => Panel::Open {
                files: !folder,
                directories: *folder,
                dir: None,
                extensions: if *folder { None } else { Some(&["zip"]) },
            },
            Pick::Desktop(DesktopPick::ImportFonts) => Panel::Open {
                files: true,
                directories: false,
                dir: None,
                extensions: Some(&["ttf", "otf", "zip"]),
            },
            Pick::Desktop(DesktopPick::InstallTheme) => Panel::Open {
                files: true,
                directories: true,
                dir: None,
                extensions: Some(&["toml"]),
            },
            Pick::OpenFolder
            | Pick::AddFolder
            | Pick::Desktop(
                DesktopPick::AddSyncFolder
                | DesktopPick::DefaultFileLocation
                | DesktopPick::ImageFolder(_)
                | DesktopPick::ImportTarget(_)
                | DesktopPick::MoveTo(_),
            ) => Panel::Open {
                files: false,
                directories: true,
                dir,
                extensions: None,
            },
            Pick::Desktop(DesktopPick::Import(format)) => match format {
                crate::app::import::ImportFormat::MarkdownFolder => Panel::Open {
                    files: false,
                    directories: true,
                    dir: None,
                    extensions: None,
                },
                crate::app::import::ImportFormat::Docx => Panel::Open {
                    files: true,
                    directories: false,
                    dir: None,
                    extensions: Some(&["docx", "docm"]),
                },
                _ => Panel::Open {
                    files: true,
                    directories: true,
                    dir: None,
                    extensions: Some(&[
                        "zip", "docx", "docm", "md", "markdown", "html", "htm", "epub",
                    ]),
                },
            },
            Pick::InsertImage(_) => Panel::Open {
                files: true,
                directories: false,
                dir,
                extensions: Some(IMAGE_EXTENSIONS),
            },
            Pick::AttachFile(_) => Panel::Open {
                files: true,
                directories: false,
                dir,
                extensions: None,
            },
            Pick::SaveAs(_)
            | Pick::Desktop(
                DesktopPick::Export(..)
                | DesktopPick::ExportPath(..)
                | DesktopPick::ExportTheme(_)
                | DesktopPick::CreateExtension(_),
            ) => Panel::Save {
                name,
                dir,
                message: match &kind {
                    Pick::Desktop(
                        DesktopPick::Export(format, _) | DesktopPick::ExportPath(format, _),
                    ) => crate::app::export::pdf_export_dialog_message(*format),
                    _ => None,
                },
            },
        };

        let unshown = kind.clone();
        let shown = show_panel(&window, panel, move |path| {
            let _ = proxy.send_event(PickEvent::Picked(kind.clone(), path).into());
        });
        // 没有弹出时按取消处理：关闭流程里等这次另存为的部分随之放弃，不一直等下去。
        if !self.dialog_shown(shown) {
            self.on_picked(unshown, None);
        }
    }

    #[cfg(windows)]
    fn open_windows_panel(
        &self,
        kind: Pick,
        name: &str,
        dir: Option<&Path>,
        proxy: crate::plinth::WindowProxy,
    ) {
        // 系统的对话框只能选文件或者只能选目录：「打开…」选文件，目录从「打开目录…」选。
        let title = match &kind {
            Pick::Open => t!("cmd-open-file"),
            Pick::OpenFolder => t!("cmd-open-folder"),
            Pick::Desktop(DesktopPick::PluginPackage { folder, .. }) => {
                if *folder {
                    t!("plugin-source-folder")
                } else {
                    t!("plugin-source-zip")
                }
            }
            Pick::Desktop(DesktopPick::ImportFonts) => t!("settings-font-import"),
            Pick::Desktop(DesktopPick::InstallTheme) => t!("settings-install-theme"),
            Pick::AddFolder => t!("cmd-add-folder"),
            Pick::Desktop(DesktopPick::AddSyncFolder) => t!("settings-sync-add-folder-btn"),
            Pick::Desktop(DesktopPick::DefaultFileLocation | DesktopPick::ImageFolder(_)) => {
                t!("settings-default-file-location-choose")
            }
            Pick::Desktop(DesktopPick::ImportTarget(_)) => t!("import-target"),
            Pick::Desktop(DesktopPick::Import(..)) => t!("menu-import-group"),
            Pick::Desktop(DesktopPick::CreateExtension(_)) => t!("plugin-create"),
            Pick::SaveAs(_) => t!("cmd-save-as"),
            Pick::Desktop(
                DesktopPick::Export(..) | DesktopPick::ExportPath(..) | DesktopPick::ExportTheme(_),
            ) => {
                t!("menu-export-group")
            }
            Pick::InsertImage(_) => t!("preview-slash-image"),
            Pick::AttachFile(_) => t!("preview-slash-file"),
            Pick::Desktop(DesktopPick::MoveTo(_)) => t!("menu-move-to"),
        };
        // 对话框的标题不带省略号；挂在窗口上，打开期间窗口不响应。
        let mut dialog = rfd::FileDialog::new().set_title(title.trim_end_matches('…'));
        if matches!(kind, Pick::InsertImage(_)) {
            dialog = dialog.add_filter("Images", IMAGE_EXTENSIONS);
        }
        if matches!(
            kind,
            Pick::Desktop(DesktopPick::PluginPackage { folder: false, .. })
        ) {
            dialog = dialog.add_filter("ZIP", &["zip"]);
        }
        if matches!(kind, Pick::Desktop(DesktopPick::ImportFonts)) {
            dialog = dialog.add_filter("TTF, OTF, ZIP", &["ttf", "otf", "zip"]);
        }
        if matches!(
            kind,
            Pick::Desktop(DesktopPick::InstallTheme | DesktopPick::ExportTheme(_))
        ) {
            dialog = dialog.add_filter("TOML", &["toml"]);
        }
        if let Pick::Desktop(DesktopPick::Export(format, _) | DesktopPick::ExportPath(format, _)) =
            kind
        {
            dialog = dialog.add_filter(
                format.extension().to_ascii_uppercase(),
                &[format.extension()],
            );
        }
        if let Pick::Desktop(DesktopPick::Import(format)) = kind {
            match format {
                crate::app::import::ImportFormat::Docx => {
                    dialog = dialog.add_filter("Word", &["docx", "docm"]);
                }
                crate::app::import::ImportFormat::MarkdownFolder => {}
                _ => {
                    dialog = dialog.add_filter(
                        "Import",
                        &[
                            "zip", "docx", "docm", "md", "markdown", "html", "htm", "epub",
                        ],
                    );
                }
            }
        }
        if let Some(window) = &self.window.handle {
            dialog = dialog.set_parent(&**window);
        }
        if let Some(dir) = dir {
            dialog = dialog.set_directory(dir);
        }
        let name = name.to_owned();
        // 对话框有自己的消息循环，在后台线程上等待关闭，事件循环正常运行。
        std::thread::spawn(move || {
            let path = match &kind {
                Pick::Open
                | Pick::Desktop(
                    DesktopPick::PluginPackage { folder: false, .. }
                    | DesktopPick::InstallTheme
                    | DesktopPick::ImportFonts,
                )
                | Pick::InsertImage(_)
                | Pick::AttachFile(_) => dialog.pick_file(),
                Pick::OpenFolder
                | Pick::AddFolder
                | Pick::Desktop(
                    DesktopPick::PluginPackage { folder: true, .. }
                    | DesktopPick::AddSyncFolder
                    | DesktopPick::DefaultFileLocation
                    | DesktopPick::ImageFolder(_)
                    | DesktopPick::ImportTarget(_)
                    | DesktopPick::MoveTo(_)
                    | DesktopPick::Import(crate::app::import::ImportFormat::MarkdownFolder),
                ) => dialog.pick_folder(),
                Pick::Desktop(DesktopPick::Import(_)) => dialog.pick_file(),
                Pick::SaveAs(_)
                | Pick::Desktop(
                    DesktopPick::Export(..)
                    | DesktopPick::ExportPath(..)
                    | DesktopPick::CreateExtension(_)
                    | DesktopPick::ExportTheme(_),
                ) => dialog.set_file_name(&name).save_file(),
            };
            let _ = proxy.send_event(PickEvent::Picked(kind, path).into());
        });
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_portal_panel(
    kind: Pick,
    name: &str,
    dir: Option<&Path>,
    proxy: crate::plinth::WindowProxy,
) {
    use crate::portal::Choose;
    // 门户的面板只能选文件或者只能选目录：「打开…」选文件，目录从「打开目录…」选。
    let (choose, title) = match &kind {
        Pick::Open => {
            let choose = Choose::Open {
                directory: false,
                dir,
            };
            (choose, t!("cmd-open-file"))
        }
        Pick::InsertImage(_) => {
            let choose = Choose::Open {
                directory: false,
                dir,
            };
            (choose, t!("preview-slash-image"))
        }
        Pick::Desktop(DesktopPick::PluginPackage { folder, .. }) => (
            Choose::Open {
                directory: *folder,
                dir: None,
            },
            if *folder {
                t!("plugin-source-folder")
            } else {
                t!("plugin-source-zip")
            },
        ),
        Pick::Desktop(DesktopPick::ImportFonts) => (
            Choose::Open {
                directory: false,
                dir: None,
            },
            t!("settings-font-import"),
        ),
        Pick::Desktop(DesktopPick::InstallTheme) => (
            Choose::Open {
                directory: false,
                dir: None,
            },
            t!("settings-install-theme"),
        ),
        Pick::AttachFile(_) => {
            let choose = Choose::Open {
                directory: false,
                dir,
            };
            (choose, t!("preview-slash-file"))
        }
        Pick::OpenFolder | Pick::AddFolder => {
            let choose = Choose::Open {
                directory: true,
                dir,
            };
            (choose, t!("cmd-open-folder"))
        }
        Pick::Desktop(DesktopPick::AddSyncFolder) => {
            let choose = Choose::Open {
                directory: true,
                dir: None,
            };
            (choose, t!("settings-sync-add-folder-btn"))
        }
        Pick::Desktop(DesktopPick::DefaultFileLocation | DesktopPick::ImageFolder(_)) => {
            let choose = Choose::Open {
                directory: true,
                dir,
            };
            (choose, t!("settings-default-file-location-choose"))
        }
        Pick::Desktop(DesktopPick::ImportTarget(_)) => (
            Choose::Open {
                directory: true,
                dir,
            },
            t!("import-target"),
        ),
        Pick::Desktop(DesktopPick::MoveTo(_)) => {
            let choose = Choose::Open {
                directory: true,
                dir,
            };
            (choose, t!("menu-move-to"))
        }
        Pick::Desktop(DesktopPick::Import(format)) => {
            let directory = matches!(format, crate::app::import::ImportFormat::MarkdownFolder);
            (
                Choose::Open {
                    directory,
                    dir: None,
                },
                t!("menu-import-group"),
            )
        }
        Pick::Desktop(DesktopPick::CreateExtension(_)) => {
            (Choose::Save { name, dir }, t!("plugin-create"))
        }
        Pick::SaveAs(_) => (Choose::Save { name, dir }, t!("cmd-save-as")),
        Pick::Desktop(
            DesktopPick::Export(..) | DesktopPick::ExportPath(..) | DesktopPick::ExportTheme(_),
        ) => (Choose::Save { name, dir }, t!("menu-export-group")),
    };
    // 面板的标题不带省略号。
    let title = title.trim_end_matches('…');
    crate::portal::choose(choose, title, move |result| {
        let event = match result {
            Ok(path) => PickEvent::Picked(kind, path).into(),
            Err(error) => PickEvent::Failed(kind, error).into(),
        };
        let _ = proxy.send_event(event);
    });
}
