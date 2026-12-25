//! 预览的解析和光栅化：图片解码成像素、SVG 画成像素、Markdown 解析成块、表格读成单元格。
//!
//! `image` 解码位图并缩放，`svg` 解析矢量图并按显示大小绘制，`markdown` 把 Markdown 转成排版
//! 用的块和行内文字，`table` 把 xlsx、csv 读成各行的单元格文字，`docx`、`docxml`、`epub` 把文档
//! 转换成 Markdown 文本。
//!
//! 只认字节和文本，不知道文档、标签和界面；编辑器决定什么时候预览，界面负责排版和绘制。

// 测试直接在本机的临时目录中准备和检查文件。
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "tests operate directly on isolated temporary directories"
    )
)]

mod convert;
pub mod docx;
pub mod docxml;
pub mod epub;
pub mod export;
pub mod image;
pub mod import;
pub mod json;
pub mod links;
pub use plinth_markdown as markdown;
pub use plinth_markdown::base;
pub use plinth_markdown::note_links;
mod ooxml;
pub mod pdf;
mod raster;
pub mod relocate;
pub mod svg;
pub mod table;
pub mod xml;
pub mod zip;
