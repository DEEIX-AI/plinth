//! 多源批量导入：Notion / 飞书 / Word (`.docx`) / Markdown 文件夹与压缩包迁入新目录，并输出结构化报告。

#[cfg(target_arch = "wasm32")]
use plinth_i18n::t;

use crate::app::App;

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::ImportOutcome;
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::ImportRequest;
#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub(in crate::app) use desktop::curl_fetch_image;

/// 界面触发的导入来源类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    /// 自动探测来源格式（`.zip` / `.docx` / `.html` / `.epub` / 目录）。
    Auto,
    /// Notion 导出压缩包或目录。
    Notion,
    /// 飞书 / Lark 导出包或 `.docx`。
    Feishu,
    /// Word / 金山 / 腾讯导出的 `.docx` 文档。
    Docx,
    /// 通用 / Obsidian Markdown 文件夹。
    MarkdownFolder,
}

impl App {
    /// 打开系统文件/目录选择框以开始导入。
    pub(crate) fn start_import(&mut self, format: ImportFormat) {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = format;
            self.flash(t!("import-web-unsupported"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.offer_cancel_import() {
                return;
            }
            self.pick(crate::app::Pick::Desktop(crate::app::DesktopPick::Import(
                format,
            )));
        }
    }
}
