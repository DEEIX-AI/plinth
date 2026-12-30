//! Markdown 写作命令与导航按钮的 `MingCute` 图标：格式工具栏、`/` 命令列表与导航栏使用，
//! 以中心点定位。

use super::*;

/// Markdown 写作命令的图形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritingGlyph {
    Bold,
    Italic,
    Strike,
    Code,
    Highlight,
    Link,
    /// 标题，带级别（1–3）。
    Heading(u8),
    Bullet,
    Ordered,
    Task,
    Quote,
    Callout,
    Details,
    CodeBlock,
    Math,
    Diagram,
    Table,
    Divider,
    Image,
    AttachFile,
    Date,
}

/// 绘制写作命令的图标 `glyph`，中心在 `center`。
pub fn writing(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    glyph: WritingGlyph,
    color: Color,
    clip: Rect,
) {
    writing_sized(frame, center, glyph, 14.0, color, clip);
}

/// 在指定的逻辑像素尺寸内绘制写作图标。
pub(crate) fn writing_sized(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    glyph: WritingGlyph,
    size: f32,
    color: Color,
    clip: Rect,
) {
    let icon = match glyph {
        WritingGlyph::Bold => UiIcon::Bold,
        WritingGlyph::Italic => UiIcon::Italic,
        WritingGlyph::Strike => UiIcon::Strikethrough,
        WritingGlyph::Code => UiIcon::Code,
        WritingGlyph::Highlight => UiIcon::Highlighter,
        WritingGlyph::Link => UiIcon::Link,
        WritingGlyph::Heading(1) => UiIcon::Heading1,
        WritingGlyph::Heading(2) => UiIcon::Heading2,
        WritingGlyph::Heading(_) => UiIcon::Heading3,
        WritingGlyph::Bullet => UiIcon::List,
        WritingGlyph::Ordered => UiIcon::ListOrdered,
        WritingGlyph::Task => UiIcon::SquareCheck,
        WritingGlyph::Quote => UiIcon::Quote,
        WritingGlyph::Callout => UiIcon::Info,
        WritingGlyph::Details => UiIcon::SquareChevronRight,
        WritingGlyph::CodeBlock => UiIcon::CodeXml,
        WritingGlyph::Math => UiIcon::Sigma,
        WritingGlyph::Diagram => UiIcon::Workflow,
        WritingGlyph::Table => UiIcon::Table,
        WritingGlyph::Divider => UiIcon::Minus,
        WritingGlyph::Image => UiIcon::Image,
        WritingGlyph::AttachFile => UiIcon::Paperclip,
        WritingGlyph::Date => UiIcon::Calendar,
    };
    ui(frame, icon, center, size, color, clip);
}

/// 前进 / 后退导航箭头（`forward == false` 为 `←`，`true` 为 `→`）。
pub fn nav_arrow(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    forward: bool,
    color: Color,
    clip: Rect,
) {
    let icon = if forward {
        UiIcon::ArrowRight
    } else {
        UiIcon::ArrowLeft
    };
    ui(frame, icon, center, 14.5, color, clip);
}
