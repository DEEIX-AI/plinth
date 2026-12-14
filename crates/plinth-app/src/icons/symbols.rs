//! 大纲中各类符号的图标：与文件树的文件图标同宽、同系列（MingCute），按种类着色。

use super::*;

/// 符号图标的图形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolGlyph {
    /// 函数、方法：一个立方体。
    Cube,
    /// 类型（类、结构体、接口……）：一张卡片，上沿下面一道横线隔出表头。
    Card,
    /// 模块、命名空间：一对花括号。
    Braces,
    /// 常量、变量：一个圆，中间一点。
    Field,
    /// Markdown 标题：左对齐段落线。
    Text,
    /// 配置文件的小节：一对方括号。
    Brackets,
}

/// 绘制符号图标：左上角在 `(x, y)`，占 `FILE_WIDTH` × 15 的位置，与 [`file()`] 相同，文件树和
/// 大纲里同一列的图标上下、左右都对齐。
pub fn symbol(
    frame: &mut Frame<'_>,
    (x, y): (f32, f32),
    glyph: SymbolGlyph,
    color: Color,
    clip: Rect,
) {
    let icon = match glyph {
        SymbolGlyph::Cube => UiIcon::Cube,
        SymbolGlyph::Card => UiIcon::LayoutTop,
        SymbolGlyph::Braces => UiIcon::Braces,
        SymbolGlyph::Field => UiIcon::Radiobox,
        SymbolGlyph::Text => UiIcon::AlignLeft,
        SymbolGlyph::Brackets => UiIcon::Brackets,
    };
    ui(
        frame,
        icon,
        (x + FILE_WIDTH / 2.0, y + 7.5),
        13.5,
        color,
        clip,
    );
}
