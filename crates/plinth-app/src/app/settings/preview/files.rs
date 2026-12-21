//! 文件操作只在示例字符串中执行。路径均为虚拟路径，不访问当前工作区。
use super::Setting;
use plinth_config::{Config, DropFileAction, ImageInsertAction, ImagePathStyle, LinkUpdatePolicy};
use plinth_editor::paste::{self, ImageLinkOptions, ImageLocation};
use plinth_i18n::t;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageSource {
    Local(ImageInsertAction),
    Remote,
}

impl ImageSource {
    pub const NOTE: &str = if cfg!(windows) {
        "C:/notes/Trip.md"
    } else {
        "/notes/Trip.md"
    };
    pub const SAVED: &str = if cfg!(windows) {
        "C:/notes/img/bay.png"
    } else {
        "/notes/img/bay.png"
    };

    pub fn path(self) -> &'static str {
        match self {
            Self::Remote => "https://a.test/bay.png",
            // “始终复制”用工作区内、附件目录外的图片，“复制外部”用工作区外的图片。
            Self::Local(ImageInsertAction::CopyAlways) => {
                if cfg!(windows) {
                    "C:/notes/day/bay.png"
                } else {
                    "/notes/day/bay.png"
                }
            }
            Self::Local(_) => {
                if cfg!(windows) {
                    "C:/Pics/bay.png"
                } else {
                    "/Pics/bay.png"
                }
            }
        }
    }

    pub fn destination(self) -> &'static str {
        if self == Self::Local(ImageInsertAction::KeepPath) {
            self.path()
        } else {
            Self::SAVED
        }
    }
}

/// Only preferences are carried into the demo. All paths and names are fictitious.
pub(super) struct ImageDemo {
    pub location: ImageLocation,
    pub links: ImageLinkOptions,
    pub action: ImageInsertAction,
    pub drop_action: DropFileAction,
    pub workspace_controlled: bool,
}

#[cfg(test)]
impl Default for ImageDemo {
    fn default() -> Self {
        Self {
            location: ImageLocation::Document,
            links: ImageLinkOptions::default(),
            action: ImageInsertAction::default(),
            drop_action: DropFileAction::default(),
            workspace_controlled: false,
        }
    }
}

#[derive(Debug)]
pub(crate) enum FileSample {
    Compact(String),
    Location {
        saved: String,
        link: String,
    },
    NamePrompt {
        link: String,
    },
    Image {
        source: ImageSource,
        target: String,
    },
    Rename {
        before: String,
        after: String,
        link: String,
        updated: String,
        policy: LinkUpdatePolicy,
    },
    Drop {
        action: DropFileAction,
        link: String,
    },
    Attachment {
        context: &'static str,
        input: &'static str,
        output: String,
        folder: Option<String>,
        setting: Setting,
    },
}

impl FileSample {
    pub const FOLDER: &'static str = "assets/${filename}";

    pub fn asks(&self) -> bool {
        matches!(
            self,
            Self::Drop {
                action: DropFileAction::Ask,
                ..
            } | Self::Rename {
                policy: LinkUpdatePolicy::Ask,
                ..
            }
        )
    }

    pub fn stages(&self) -> &'static [u64] {
        match self {
            // 询问模式会自动按下主按钮，再展示确认后的结果。
            _ if self.asks() => &[0, 580, 1200, 1800, 2450, 2640],
            Self::Location { .. } => &[0, 580, 1440],
            Self::NamePrompt { .. } => &[0, 500, 1260, 2100, 2390],
            Self::Rename { .. } => &[0, 580, 1200, 1800],
            Self::Compact(_) | Self::Drop { .. } => &[0, 580, 1200],
            Self::Image {
                source: ImageSource::Remote,
                ..
            } => &[0, 420, 420 + super::TRAVEL_MS],
            Self::Image { .. } => &[0, 580, 1080, 1660],
            Self::Attachment {
                folder: Some(_), ..
            } => &[0, 900, 1690],
            _ => &[0, 1200],
        }
    }

    pub(super) fn new(setting: Setting, config: &Config, images: ImageDemo) -> Self {
        let ImageDemo {
            location,
            links,
            action,
            drop_action,
            workspace_controlled,
        } = images;
        let doc = Path::new(ImageSource::NOTE);
        let link =
            |file: &Path, options| paste::preview_image_link(doc.parent(), None, file, options);
        match setting {
            Setting::ImageLocation => {
                let root = doc.parent().unwrap();
                let note = root.join("day/Trip.md");
                let folder = if location == ImageLocation::Custom {
                    if cfg!(windows) { "C:/Pics" } else { "/Pics" }
                } else {
                    "img"
                };
                let file = location.resolve(Some(root), &note, folder).join("bay.png");
                let saved = file
                    .strip_prefix(root)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                let link = paste::preview_image_link(note.parent(), Some(root), &file, links);
                Self::Location { saved, link }
            }
            Setting::ImageAskName => Self::NamePrompt {
                link: link(&doc.with_file_name("bay.png"), links),
            },
            // A disabled workspace control cannot offer the usual opt-in demo.
            Setting::ImageLocalizeRemote if workspace_controlled => Self::Attachment {
                context: "Trip.md",
                input: ImageSource::Remote.path(),
                output: format!("![bay]({})", ImageSource::Remote.path()),
                folder: None,
                setting,
            },
            Setting::ImageInsertAction | Setting::ImageLocalizeRemote => {
                let source = if setting == Setting::ImageLocalizeRemote {
                    ImageSource::Remote
                } else {
                    ImageSource::Local(action)
                };
                let target = if source == ImageSource::Remote {
                    // Downloading preserves the original Markdown and only rewrites its target.
                    let path = if links.style == ImagePathStyle::Absolute {
                        ImageSource::SAVED.to_owned()
                    } else {
                        paste::format_link_path(None, None, Path::new("img/bay.png"), links.style)
                    };
                    format!("![bay]({path})")
                } else {
                    link(Path::new(source.destination()), links)
                };
                Self::Image { source, target }
            }
            Setting::CompactFolders => {
                Self::Compact(format!("{}.md", t!("settings-demo-tree-note")))
            }
            Setting::AutoUpdateLinksOnRename => {
                let root = Path::new("notes");
                let before = format!("{}.md", t!("settings-demo-rename"));
                let after = format!("{}.md", t!("settings-demo-rename-to"));
                let link = format!("[[{}]]", t!("settings-demo-rename"));
                let updated = plinth_preview::relocate::rewrite_relocated_note_text(
                    &link,
                    root,
                    &root.join("Trip.md"),
                    &root.join(&before),
                    &root.join(&after),
                    true,
                    false,
                )
                .map_or_else(|| link.clone(), |(text, _)| text);
                Self::Rename {
                    before,
                    after,
                    link,
                    updated,
                    policy: config.auto_update_links_on_rename.unwrap_or_default(),
                }
            }
            Setting::MarkdownDropFileAction => Self::Drop {
                action: drop_action,
                link: paste::markdown_links(None, None, &["list.md".into()]).text,
            },
            _ => {
                let doc = Path::new("Trip.md");
                let (context, input, output) = match setting {
                    Setting::ImageName => {
                        let template = "${filename}-${date}";
                        let name =
                            paste::image_name(doc, Some(template), || "20260501-080000".into());
                        ("Trip.md", template, name)
                    }
                    Setting::ImageRelativePath => (
                        ImageSource::NOTE,
                        ImageSource::SAVED,
                        link(Path::new(ImageSource::SAVED), links),
                    ),
                    Setting::ImageEscapeUrl => {
                        let file = "bay 1#2.png";
                        let output = link(
                            &Path::new(ImageSource::NOTE).with_file_name(file),
                            ImageLinkOptions {
                                escape_url: !workspace_controlled || links.escape_url,
                                ..links
                            },
                        );
                        ("Trip.md", file, output)
                    }
                    _ => unreachable!("unknown file preview"),
                };
                Self::Attachment {
                    context,
                    input,
                    output,
                    folder: (setting == Setting::ImageName).then(|| {
                        paste::image_folder(doc, Some(Self::FOLDER))
                            .to_string_lossy()
                            .into_owned()
                    }),
                    setting,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::preview::strip_markdown_ext;

    #[test]
    fn writing_preview_resolves_only_sample_names_and_links() {
        let mut config = Config::default();
        let FileSample::Rename { after, updated, .. } = FileSample::new(
            Setting::AutoUpdateLinksOnRename,
            &config,
            ImageDemo::default(),
        ) else {
            unreachable!()
        };
        assert_eq!(updated, format!("[[{}]]", strip_markdown_ext(&after)));
        let output = |setting, config: &Config| {
            let mut images = ImageDemo::default();
            images.links.style = config.markdown_image_path_style.unwrap_or_default();
            let FileSample::Attachment { output, .. } = FileSample::new(setting, config, images)
            else {
                unreachable!()
            };
            output
        };
        assert_eq!(
            output(Setting::ImageEscapeUrl, &config),
            "![bay 1#2](bay%201%232.png)"
        );
        assert_eq!(
            output(Setting::ImageName, &config),
            "Trip-20260501-080000.png"
        );
        config.markdown_image_path_style = Some(ImagePathStyle::DotSlash);
        assert_eq!(
            output(Setting::ImageRelativePath, &config),
            "![bay](./img/bay.png)"
        );
    }
}
