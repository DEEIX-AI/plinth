#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
//! Plinth 私有字库。目录随应用发布，只有点击下载才访问上游。
use std::collections::BTreeMap;

use crate::app::settings::FontFilter;
use plinth_render::FontFamily;

#[cfg(not(target_arch = "wasm32"))]
mod catalog;
#[cfg(not(target_arch = "wasm32"))]
mod storage;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::catalog::PACKAGES;
#[cfg(target_arch = "wasm32")]
pub(crate) static PACKAGES: &[Package] = &[];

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

#[cfg(not(target_arch = "wasm32"))]
impl Package {
    pub(crate) fn is_file(&self, name: &str) -> bool {
        storage::directory()
            .is_some_and(|dir| dir.join(self.id).join(self.filename) == std::path::Path::new(name))
    }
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
    Progress(u8),
    Installed(Box<FontFamily>),
    Failed(Failure),
    Removed,
}

/// 所有窗口共享同一份下载进度。关闭设置窗口不会丢弃后台任务的结果。
#[derive(Default, Debug)]
pub(crate) struct Library {
    pub installed: BTreeMap<usize, FontFamily>,
    pub transfers: BTreeMap<usize, Status>,
}

impl Library {
    // 只按已注册的字族名查找私有副本，避免别名命中同名的其他字体。
    pub fn package_for(&self, family: &str) -> Option<usize> {
        self.installed
            .iter()
            .find_map(|(&i, f)| (f.name == family).then_some(i))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Library {
    pub fn restore(&mut self) {
        if let Some(dir) = storage::directory() {
            self.installed = PACKAGES
                .iter()
                .enumerate()
                .filter_map(|(i, pkg)| storage::load(&dir, pkg).ok().map(|font| (i, font)))
                .collect();
            self.publish();
        }
    }

    fn publish(&self) {
        plinth_render::set_application_fonts(self.installed.values().cloned().collect());
    }

    pub fn update(&mut self, index: usize, change: Change) -> bool {
        let state = match change {
            Change::Installed(font) => {
                self.installed.insert(index, *font);
                None
            }
            Change::Removed => {
                self.installed.remove(&index);
                None
            }
            Change::Progress(percent) => Some(Status::Progress(percent)),
            Change::Failed(reason) => Some(Status::Failed(reason)),
        };
        if let Some(state) = state {
            self.transfers.insert(index, state);
            false
        } else {
            self.transfers.remove(&index);
            self.publish();
            true
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn download(index: usize, proxy: crate::plinth::WindowProxy) {
    use crate::app::UserEvent;
    plinth_editor::background::spawn_blocking(move || {
        let send = |change| {
            let _ = proxy.send_event(UserEvent::FontTransfer(index, change));
        };
        let outcome = storage::directory().ok_or(Failure::Disk).and_then(|dir| {
            storage::install(&dir, &PACKAGES[index], |percent| {
                send(Change::Progress(percent))
            })
        });
        send(match outcome {
            Ok(font) => Change::Installed(Box::new(font)),
            Err(reason) => Change::Failed(reason),
        });
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn remove(index: usize) -> Result<(), Failure> {
    storage::remove(
        &storage::directory().ok_or(Failure::Disk)?,
        &PACKAGES[index],
    )
}
