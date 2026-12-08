//! 各平台文件选择面板与窗口事件的连接。

use std::path::{Path, PathBuf};

#[cfg(not(target_os = "macos"))]
use plinth_i18n::t;

use super::Pick;
use crate::app::App;
#[cfg(any(unix, windows))]
use crate::app::UserEvent;

/// 从系统文件选择器插入媒体时优先筛选的图片扩展名。
#[cfg(any(target_os = "macos", windows))]
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "avif", "heic",
];

impl App {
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
        // 另存为：默认使用原来的名字，从原来所在的目录开始；新文件从已打开的目录开始。
        let (name, dir) = match &kind {
            Pick::SaveAs(id) => {
                let doc = self.editor.document(*id);
                let name = self.save_as_name(*id);
                let dir = doc
                    .and_then(|d| d.path.as_ref()?.parent().map(Path::to_path_buf))
                    .or_else(|| self.editor.root().map(Path::to_path_buf));
                (name, dir)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Pick::Export(format, id) => {
                let doc = self.editor.document(*id);
                let name = format.default_filename(doc.and_then(|d| d.path.as_deref()));
                let dir = doc
                    .and_then(|d| d.path.as_ref()?.parent().map(Path::to_path_buf))
                    .or_else(|| self.editor.root().map(Path::to_path_buf));
                (name, dir)
            }
            Pick::InsertImage(id) | Pick::ReplaceImage(id, ..) | Pick::AttachFile(id) => {
                let dir = self
                    .editor
                    .document(*id)
                    .and_then(|d| d.path.as_ref()?.parent().map(Path::to_path_buf))
                    .or_else(|| self.editor.root().map(Path::to_path_buf));
                (String::new(), dir)
            }
            #[cfg(not(target_arch = "wasm32"))]
            Pick::InstallTheme | Pick::ImportSoundPack | Pick::AddSyncFolder | Pick::Import(_) => {
                (String::new(), None)
            }
            Pick::Open | Pick::OpenFolder | Pick::AddFolder => (String::new(), None),
        };

        let dir = directory.or(dir);

        #[cfg(target_os = "macos")]
        {
            use crate::macos::{Panel, show_panel};

            let Some(window) = self.window.handle.clone() else {
                return;
            };
            let panel = match &kind {
                Pick::Open => Panel::Open {
                    files: true,
                    directories: true,
                    dir: None,
                    extensions: None,
                },
                Pick::InstallTheme => Panel::Open {
                    files: true,
                    directories: true,
                    dir: None,
                    extensions: Some(&["toml"]),
                },
                Pick::ImportSoundPack => Panel::Open {
                    files: true,
                    directories: true,
                    dir: None,
                    extensions: Some(&["zip"]),
                },
                Pick::OpenFolder | Pick::AddFolder | Pick::AddSyncFolder => Panel::Open {
                    files: false,
                    directories: true,
                    dir: None,
                    extensions: None,
                },
                Pick::Import(format) => match format {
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
                Pick::InsertImage(_) | Pick::ReplaceImage(..) => Panel::Open {
                    files: true,
                    directories: false,
                    dir: dir.as_deref(),
                    extensions: Some(IMAGE_EXTENSIONS),
                },
                Pick::AttachFile(_) => Panel::Open {
                    files: true,
                    directories: false,
                    dir: dir.as_deref(),
                    extensions: None,
                },
                Pick::SaveAs(_) | Pick::Export(..) => Panel::Save {
                    name: &name,
                    dir: dir.as_deref(),
                },
            };

            let unshown = kind.clone();
            let shown = show_panel(&window, panel, move |path| {
                let _ = proxy.send_event(UserEvent::Picked(kind.clone(), path));
            });
            // 没有弹出时按取消处理：关闭流程里等这次另存为的部分随之放弃，不一直等下去。
            if !self.dialog_shown(shown) {
                self.on_picked(unshown, None);
            }
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use crate::portal::Choose;
            // 门户的面板只能选文件或者只能选目录：「打开…」选文件，目录从「打开目录…」选。
            let (choose, title) = match &kind {
                Pick::Open => {
                    let choose = Choose::Open {
                        directory: false,
                        dir: None,
                    };
                    (choose, t!("cmd-open-file"))
                }
                Pick::InsertImage(_) => {
                    let choose = Choose::Open {
                        directory: false,
                        dir: dir.as_deref(),
                    };
                    (choose, t!("preview-slash-image"))
                }
                Pick::ReplaceImage(..) => {
                    let choose = Choose::Open {
                        directory: false,
                        dir: dir.as_deref(),
                    };
                    (choose, t!("preview-image-replace"))
                }
                Pick::InstallTheme => (
                    Choose::Open {
                        directory: false,
                        dir: None,
                    },
                    t!("settings-install-theme"),
                ),
                Pick::ImportSoundPack => (
                    Choose::Open {
                        directory: false,
                        dir: None,
                    },
                    t!("settings-typing-sound-import"),
                ),
                Pick::AttachFile(_) => {
                    let choose = Choose::Open {
                        directory: false,
                        dir: dir.as_deref(),
                    };
                    (choose, t!("preview-slash-file"))
                }
                Pick::OpenFolder | Pick::AddFolder => {
                    let choose = Choose::Open {
                        directory: true,
                        dir: None,
                    };
                    (choose, t!("cmd-open-folder"))
                }
                Pick::AddSyncFolder => {
                    let choose = Choose::Open {
                        directory: true,
                        dir: None,
                    };
                    (choose, t!("settings-sync-add-folder-btn"))
                }
                Pick::Import(format) => {
                    let directory =
                        matches!(format, crate::app::import::ImportFormat::MarkdownFolder);
                    (
                        Choose::Open {
                            directory,
                            dir: None,
                        },
                        t!("menu-import-group"),
                    )
                }
                Pick::SaveAs(_) => (
                    Choose::Save {
                        name: &name,
                        dir: dir.as_deref(),
                    },
                    t!("cmd-save-as"),
                ),
                Pick::Export(..) => (
                    Choose::Save {
                        name: &name,
                        dir: dir.as_deref(),
                    },
                    t!("menu-export-group"),
                ),
            };
            // 面板的标题不带省略号。
            let title = title.trim_end_matches('…');
            crate::portal::choose(choose, title, move |result| {
                let event = match result {
                    Ok(path) => UserEvent::Picked(kind, path),
                    Err(error) => UserEvent::PickFailed(kind, error),
                };
                let _ = proxy.send_event(event);
            });
        }

        #[cfg(windows)]
        {
            // 系统的对话框只能选文件或者只能选目录：「打开…」选文件，目录从「打开目录…」选。
            let title = match &kind {
                Pick::Open => t!("cmd-open-file"),
                Pick::OpenFolder => t!("cmd-open-folder"),
                Pick::InstallTheme => t!("settings-install-theme"),
                Pick::ImportSoundPack => t!("settings-typing-sound-import"),
                Pick::AddFolder => t!("cmd-add-folder"),
                Pick::AddSyncFolder => t!("settings-sync-add-folder-btn"),
                Pick::Import(..) => t!("menu-import-group"),
                Pick::SaveAs(_) => t!("cmd-save-as"),
                Pick::Export(..) => t!("menu-export-group"),
                Pick::InsertImage(_) => t!("preview-slash-image"),
                Pick::ReplaceImage(..) => t!("preview-image-replace"),
                Pick::AttachFile(_) => t!("preview-slash-file"),
            };
            // 对话框的标题不带省略号；挂在窗口上，打开期间窗口不响应。
            let mut dialog = rfd::FileDialog::new().set_title(title.trim_end_matches('…'));
            if matches!(kind, Pick::InsertImage(_) | Pick::ReplaceImage(..)) {
                dialog = dialog.add_filter("Images", IMAGE_EXTENSIONS);
            }
            if matches!(kind, Pick::InstallTheme) {
                dialog = dialog.add_filter("TOML", &["toml"]);
            }
            if matches!(kind, Pick::ImportSoundPack) {
                dialog = dialog.add_filter("ZIP", &["zip"]);
            }
            if let Pick::Export(format, _) = kind {
                dialog = dialog.add_filter(
                    format.extension().to_ascii_uppercase(),
                    &[format.extension()],
                );
            }
            if let Pick::Import(format) = kind {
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
            if let Some(dir) = &dir {
                dialog = dialog.set_directory(dir);
            }
            // 对话框有自己的消息循环，在后台线程上等待关闭，事件循环正常运行。
            std::thread::spawn(move || {
                let path = match &kind {
                    Pick::Open
                    | Pick::InstallTheme
                    | Pick::ImportSoundPack
                    | Pick::InsertImage(_)
                    | Pick::ReplaceImage(..)
                    | Pick::AttachFile(_) => dialog.pick_file(),
                    Pick::OpenFolder
                    | Pick::AddFolder
                    | Pick::AddSyncFolder
                    | Pick::Import(crate::app::import::ImportFormat::MarkdownFolder) => {
                        dialog.pick_folder()
                    }
                    Pick::Import(_) => dialog.pick_file(),
                    Pick::SaveAs(_) | Pick::Export(..) => dialog.set_file_name(&name).save_file(),
                };
                let _ = proxy.send_event(UserEvent::Picked(kind, path));
            });
        }

        #[cfg(not(any(unix, windows)))]
        {
            let _ = (kind, name, dir, proxy);
            self.flash(t!("workspace-drop-to-open"));
        }
    }
}
