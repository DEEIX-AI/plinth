//! 把其他格式的文档（docx、EPUB）转换成 Markdown 时共用的转义与判断。

pub(crate) use plinth_markdown::convert::{destination, escape, html_attr, link_target};

/// 扩展名为 `ext`（小写）的图片是否能在预览中显示。
pub(crate) fn previewable_image(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "jpe" | "gif" | "webp" | "bmp" | "ico" | "svg"
    )
}
