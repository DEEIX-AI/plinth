//! 桌面端字库字样解码、后台下载/导入、本地磁盘管理与运行时字体发布。

use plinth_render::FontFamily;

use super::{Failure, Library, Managed, Status, imports, storage};

pub(crate) use super::catalog::PACKAGES;

/// 内置字样是每个字族一行的灰度蒙版，必须原样取出，不能经过照片预览的等比缩小。
pub(crate) mod specimens {
    use std::sync::OnceLock;
    pub const WIDTH: usize = 80;
    pub const HEIGHT: usize = 48;
    const LENGTH: usize = WIDTH * HEIGHT;

    fn decode() -> Option<Vec<u8>> {
        let bytes = include_bytes!("specimens.png");
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .ok()?;
        let info = reader.info();
        if info.width as usize != WIDTH
            || info.height as usize != super::PACKAGES.len() * HEIGHT
            || reader.output_color_type() != (png::ColorType::Grayscale, png::BitDepth::Eight)
        {
            return None;
        }
        let mut masks = vec![0; LENGTH * super::PACKAGES.len()];
        reader.next_frame(&mut masks).ok()?;
        Some(masks)
    }

    pub fn mask(index: usize) -> Option<&'static [u8]> {
        static MASKS: OnceLock<Option<Vec<u8>>> = OnceLock::new();
        MASKS
            .get_or_init(decode)
            .as_ref()?
            .as_chunks::<LENGTH>()
            .0
            .get(index)
            .map(<[_; LENGTH]>::as_slice)
    }
}

#[derive(Debug)]
pub(crate) enum Change {
    Progress(usize, u8),
    Installed(usize, Box<FontFamily>),
    Failed(usize, Failure),
    Imported(Result<Vec<FontFamily>, Failure>),
    Removed(Managed),
}

impl Library {
    pub fn remove(&self, family: &str) -> Result<Managed, Failure> {
        let dir = storage::directory().ok_or(Failure::Disk)?;
        if let Some(font) = self.imported.get(family) {
            imports::remove(&dir, font.source_path())?;
            return Ok(Managed::Import(family.to_owned()));
        }
        let index = self
            .installed
            .iter()
            .find_map(|(&i, f)| (f.name == family).then_some(i))
            .ok_or(Failure::Disk)?;
        storage::remove(&dir, &PACKAGES[index])?;
        Ok(Managed::Download(index))
    }

    pub fn edit_tags(
        &mut self,
        family: &str,
        change: Option<(plinth_theme::font_catalog::FontTag, bool)>,
    ) -> Result<(), Failure> {
        let dir = storage::directory().ok_or(Failure::Disk)?;
        self.tag_edits = storage::save_tag_edit(&dir, family, change)?;
        Ok(())
    }

    pub fn restore(&mut self) {
        if let Some(dir) = storage::directory() {
            self.tag_edits = storage::read_tag_edits(&dir).unwrap_or_default();
            self.imported = imports::restore(&dir)
                .into_iter()
                .map(|f| (f.name.clone(), f))
                .collect();
            self.installed = PACKAGES
                .iter()
                .enumerate()
                .filter_map(|(i, pkg)| storage::load(&dir, pkg).ok().map(|font| (i, font)))
                .collect();
            self.publish();
        }
    }

    fn publish(&self) {
        plinth_render::set_application_fonts(
            self.installed
                .values()
                .chain(self.imported.values())
                .cloned()
                .collect(),
        );
    }

    pub fn update(&mut self, change: Change) -> bool {
        match change {
            Change::Installed(index, font) => {
                self.installed.insert(index, *font);
                self.transfers.remove(&index);
            }
            Change::Removed(Managed::Download(index)) => {
                self.installed.remove(&index);
            }
            Change::Removed(Managed::Import(name)) => {
                self.imported.remove(&name);
            }
            Change::Imported(result) => {
                self.importing = false;
                let Ok(fonts) = result else {
                    return false;
                };
                if fonts.is_empty() {
                    return false;
                }
                self.imported
                    .extend(fonts.into_iter().map(|f| (f.name.clone(), f)));
            }
            Change::Progress(index, percent) => {
                self.transfers.insert(index, Status::Progress(percent));
                return false;
            }
            Change::Failed(index, reason) => {
                self.transfers.insert(index, Status::Failed(reason));
                return false;
            }
        }
        self.publish();
        true
    }
}

pub(crate) fn import(path: std::path::PathBuf, proxy: crate::plinth::WindowProxy) {
    plinth_editor::background::spawn_blocking(move || {
        let result = storage::directory()
            .ok_or(Failure::Disk)
            .and_then(|root| imports::install(&root, &path));
        let _ = proxy.send_process(crate::plinth::ProcessEvent::FontTransfer(Change::Imported(
            result,
        )));
    });
}

pub(crate) enum Download {
    Single(usize),
}

impl Download {
    /// 单个后台任务验证并安装字体包。
    pub fn start(self, proxy: crate::plinth::WindowProxy) {
        plinth_editor::background::spawn_blocking(move || {
            self.run(storage::directory().as_deref(), |change| {
                let _ = proxy.send_process(crate::plinth::ProcessEvent::FontTransfer(change));
            });
        });
    }

    fn run(self, root: Option<&std::path::Path>, mut send: impl FnMut(Change)) {
        let Self::Single(index) = self;
        let outcome = root.ok_or(Failure::Disk).and_then(|dir| {
            storage::install(dir, &PACKAGES[index], |percent| {
                send(Change::Progress(index, percent))
            })
        });
        send(match outcome {
            Ok(font) => Change::Installed(index, Box::new(font)),
            Err(reason) => Change::Failed(index, reason),
        });
    }
}
