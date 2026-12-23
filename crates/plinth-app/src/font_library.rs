#![cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "桌面端专用，wasm32 目标不调用")
)]
//! Plinth 私有字库。目录随应用发布，只有点击下载才访问上游。
use std::collections::BTreeMap;

pub(crate) mod advice;

use crate::app::settings::FontFilter;
use plinth_render::FontFamily;

#[cfg(not(target_arch = "wasm32"))]
mod catalog;
#[cfg(not(target_arch = "wasm32"))]
mod imports;
#[cfg(not(target_arch = "wasm32"))]
mod storage;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::catalog::PACKAGES;
#[cfg(target_arch = "wasm32")]
pub(crate) static PACKAGES: &[Package] = &[];

/// 内置字样是每个字族一行的灰度蒙版，必须原样取出，不能经过照片预览的等比缩小。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod specimens {
    use std::sync::OnceLock;
    pub const WIDTH: usize = 80;
    pub const HEIGHT: usize = 48;
    const LENGTH: usize = WIDTH * HEIGHT;

    fn decode() -> Option<Vec<u8>> {
        let bytes = include_bytes!("font_library/specimens.png");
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

pub(crate) fn size_label(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}

#[derive(Debug)]
pub(crate) struct Asset {
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

#[derive(Debug)]
enum License {
    Remote(Asset),
    Bundled(&'static [&'static str]),
}

#[derive(Debug)]
pub(crate) struct Package {
    id: &'static str,
    pub family: &'static str,
    pub label: &'static str,
    pub tags: &'static [FontFilter],
    pub source: Asset,
    license: License,
    member: Option<&'static str>,
    filename: &'static str,
    pub bytes: u64,
    sha256: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    Network,
    Integrity,
    Archive,
    Disk,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Progress(u8),
    Failed(Failure),
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(crate) enum Change {
    Progress(usize, u8),
    Installed(usize, Box<FontFamily>),
    Failed(usize, Failure),
    Imported(Result<Vec<FontFamily>, Failure>),
    Removed(Managed),
}

#[derive(Debug)]
pub(crate) enum Managed {
    Download(usize),
    Import(String),
}

/// 所有窗口共享同一份下载进度。关闭设置窗口不会丢弃后台任务的结果。
#[derive(Default, Debug)]
pub(crate) struct Library {
    pub tag_edits: advice::TagEdits,
    pub imported: BTreeMap<String, FontFamily>,
    pub importing: bool,
    pub installed: BTreeMap<usize, FontFamily>,
    pub transfers: BTreeMap<usize, Status>,
    /// 关闭设置窗口后也能完成应用。改选只取消对应位置的意图，不终止共享下载。
    #[cfg(not(target_arch = "wasm32"))]
    pub pending: std::collections::HashMap<crate::layout::QuickFont, usize>,
}

impl Library {
    // 只按已注册的字族名查找私有副本，避免别名命中同名的其他字体。
    pub fn owns(&self, family: &str) -> bool {
        self.imported.contains_key(family) || self.installed.values().any(|f| f.name == family)
    }

    #[cfg(not(target_arch = "wasm32"))]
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
}

#[cfg(not(target_arch = "wasm32"))]
impl Library {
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

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn import(path: std::path::PathBuf, proxy: crate::plinth::WindowProxy) {
    plinth_editor::background::spawn_blocking(move || {
        let result = storage::directory()
            .ok_or(Failure::Disk)
            .and_then(|root| imports::install(&root, &path));
        let _ = proxy.send_event(crate::app::UserEvent::FontTransfer(Change::Imported(
            result,
        )));
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) enum Download {
    Single(usize),
}

#[cfg(not(target_arch = "wasm32"))]
impl Download {
    /// 单个后台任务验证并安装字体包。
    pub fn start(self, proxy: crate::plinth::WindowProxy) {
        plinth_editor::background::spawn_blocking(move || {
            self.run(storage::directory().as_deref(), |change| {
                let _ = proxy.send_event(crate::app::UserEvent::FontTransfer(change));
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
