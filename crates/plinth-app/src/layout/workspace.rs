//! 打开的目录和文件的几何：侧栏顶上的文件树工具栏、折叠工具、视图切换、红绿灯让出的位置，
//! 以及全局搜索面板。

use super::*;

pub(super) mod panel;
pub(super) mod sidebar;

/// 排版、滚动复用和大纲停靠共用的正文栏。留白是最小边距，居中后实际边距可能更大。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ReadingColumn {
    pub(crate) left: f32,
    pub(crate) width: f32,
    pub(crate) padding_x: f32,
    pub(crate) padding_y: f32,
}

impl ReadingColumn {
    pub(crate) fn compute(area: Rect, max_width: f32, padding: Option<u8>) -> Self {
        use plinth_richtext::{PAD, PAD_NARROW, horizontal_pad};
        const NARROW_VIEWPORT: f32 = 600.0;
        const MAX_PADDING_RATIO: f32 = 0.12;
        let (padding_x, padding_y) = if let Some(px) = padding {
            let pad = f32::from(px).min((area.w * MAX_PADDING_RATIO).floor().max(0.0));
            let pad_x = if area.w < 720.0 {
                pad.min(horizontal_pad(area.w))
            } else {
                pad
            };
            (pad_x, pad)
        } else {
            (
                horizontal_pad(area.w),
                if area.w >= NARROW_VIEWPORT {
                    PAD
                } else {
                    PAD_NARROW
                },
            )
        };
        let width = (area.w - padding_x * 2.0).clamp(1.0, max_width).floor();
        let left = (area.x + (area.w - width) / 2.0).round();
        Self {
            left,
            width,
            padding_x,
            padding_y,
        }
    }
}

#[test]
fn reading_column_respects_breakpoints_and_caps_theme_padding() {
    let column = |w, pad| ReadingColumn::compute(Rect::new(50.0, 0.0, w, 800.0), 720.0, pad);
    for (width, x, y) in [
        (539.0, 24.0, 20.0),
        (540.0, 36.0, 20.0),
        (600.0, 36.0, 32.0),
        (720.0, 48.0, 32.0),
    ] {
        let c = column(width, None);
        assert_eq!((c.padding_x, c.padding_y), (x, y));
    }
    let narrow = column(250.0, Some(96));
    assert_eq!(
        (narrow.left, narrow.width, narrow.padding_y),
        (74.0, 202.0, 30.0)
    );
    let wide = column(1200.0, Some(96));
    assert_eq!(
        (wide.left, wide.width, wide.padding_y),
        (290.0, 720.0, 96.0)
    );
}
