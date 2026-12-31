//! 桌面端资源与模板扩展事件和后台任务管理。
use super::lifecycle::alert::AlertButton;
use super::{App, UserEvent};
use plinth_i18n::t;
use std::path::PathBuf;
#[cfg(test)]
use std::sync::mpsc;

pub(crate) mod catalog;
mod keyboard;
pub(super) mod languages;
mod manager;

#[cfg(all(test, unix, feature = "resource-extensions"))]
mod language_tests;
#[cfg(all(test, unix, feature = "resource-extensions"))]
mod resource_tests;
#[cfg(all(test, unix, feature = "resource-extensions"))]
mod store_tests;
#[cfg(all(test, unix, feature = "resource-extensions"))]
pub(super) mod template_tests;

/// 资源扩展子系统送回事件循环的事件。
#[derive(Debug)]
pub enum PluginEvent {
    /// 用户扩展目录有变化。
    FilesChanged,
    Readme {
        repository: String,
        text: Result<String, catalog::ReadmeError>,
    },
    /// 选择本机目录或压缩包。
    Source(Option<String>, usize),
    /// 已验证的公共扩展索引。
    Catalog {
        request_id: u64,
        interactive: bool,
        result: Result<(Vec<plinth_plugin::catalog::Release>, Option<Vec<u8>>), String>,
    },
    /// 已校验的副本和实际来源。
    Prepared(Result<(Box<plinth_plugin::Change>, String), String>),
    /// 单次确认后提交暂存的副本。
    Approved(Box<plinth_plugin::Change>),
    /// 文件系统操作完成。只有新装时才携带已审阅副本的身份。
    Finished {
        result: Result<String, String>,
        installed: Option<plinth_plugin::Installation>,
    },
}

impl From<PluginEvent> for UserEvent {
    fn from(event: PluginEvent) -> Self {
        Self::Plugin(event)
    }
}

impl App {
    pub(in crate::app) fn handle_plugin_event(&mut self, event: PluginEvent) {
        match event {
            PluginEvent::Readme { repository, text } => self.finish_readme(repository, text),
            PluginEvent::FilesChanged => self.reload_extensions(),
            PluginEvent::Source(target, index) => self.plugin_source(target, index),
            PluginEvent::Catalog {
                request_id,
                interactive,
                result,
            } => self.finish_catalog_with(request_id, interactive, result),
            PluginEvent::Prepared(result) => self.review_plugin_change(result),
            PluginEvent::Approved(change) => self.apply_plugin_change(*change),
            PluginEvent::Finished { result, installed } => {
                self.finish_plugin_change(result, installed)
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Runs {
    transferring: bool,
    #[cfg(test)]
    defer_completion: Option<mpsc::Sender<UserEvent>>,
    browser: catalog::Browser,
}

// 不能让插件提供的标签或文件名给确认框插入假字段、换行或方向控制字符。
fn literal(s: &str) -> String {
    format!("{s:?}")
}
