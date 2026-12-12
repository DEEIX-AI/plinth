//! Markdown 写作命令与导航按钮的 Lucide 图标：格式工具栏、`/` 命令列表与导航栏使用，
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
    let icon = match glyph {
        WritingGlyph::Bold => LucideIcon::Bold,
        WritingGlyph::Italic => LucideIcon::Italic,
        WritingGlyph::Strike => LucideIcon::Strikethrough,
        WritingGlyph::Code => LucideIcon::Code,
        WritingGlyph::Highlight => LucideIcon::Highlighter,
        WritingGlyph::Link => LucideIcon::Link,
        WritingGlyph::Heading(1) => LucideIcon::Heading1,
        WritingGlyph::Heading(2) => LucideIcon::Heading2,
        WritingGlyph::Heading(_) => LucideIcon::Heading3,
        WritingGlyph::Bullet => LucideIcon::List,
        WritingGlyph::Ordered => LucideIcon::ListOrdered,
        WritingGlyph::Task => LucideIcon::SquareCheck,
        WritingGlyph::Quote => LucideIcon::Quote,
        WritingGlyph::Callout => LucideIcon::Info,
        WritingGlyph::Details => LucideIcon::SquareChevronRight,
        WritingGlyph::CodeBlock => LucideIcon::CodeXml,
        WritingGlyph::Math => LucideIcon::Sigma,
        WritingGlyph::Diagram => LucideIcon::Workflow,
        WritingGlyph::Table => LucideIcon::Table,
        WritingGlyph::Divider => LucideIcon::Minus,
        WritingGlyph::Image => LucideIcon::Image,
        WritingGlyph::AttachFile => LucideIcon::Paperclip,
        WritingGlyph::Date => LucideIcon::Calendar,
    };
    lucide(frame, icon, center, 14.0, color, clip);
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
        LucideIcon::ArrowRight
    } else {
        LucideIcon::ArrowLeft
    };
    lucide(frame, icon, center, 14.5, color, clip);
}
