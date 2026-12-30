//! 格式工具栏的绘制：选区上方（放不下时在下方）的一行按钮。

use plinth_render::{Frame, Rect};

use crate::app::App;
use crate::app::Hover;
use crate::app::MarkdownHover;
use crate::app::preview::markdown::toolbar::Tool;
use crate::icons;
use crate::theme::{Palette, ShadowLevel};

/// 按钮组之间分隔线所占的宽度（逻辑像素）。
const SEPARATOR: f32 = 1.0;
/// 工具栏与选区之间的距离（逻辑像素）。
const OFFSET: f32 = 6.0;

pub(in crate::view) enum SelectionToolbarOutput {
    Cleared,
    Hidden,
    Drawn(plinth_cpui::HitMap<crate::app::hits::SelectionBarHit>),
}

/// 绘制格式工具栏，返回命中表或显隐状态；选区已改变或不在视口中时不绘制。
pub(in crate::view) fn draw_selection_toolbar(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
) -> SelectionToolbarOutput {
    let Some(selection) = app.selection_toolbar() else {
        return SelectionToolbarOutput::Cleared;
    };
    let Some(rope) = app.editor.active().and_then(|d| d.text().rope()) else {
        return SelectionToolbarOutput::Hidden;
    };
    let chars = rope.len_chars();
    let byte = |pos: usize| rope.char_to_byte(pos.min(chars));
    let (from, to) = (byte(selection.from()), byte(selection.to()));
    let Some(laid) = app.preview.markdown.session.layout.as_ref() else {
        return SelectionToolbarOutput::Hidden;
    };
    let (Some(start), Some(end)) = (laid.caret_point(from), laid.caret_point(to)) else {
        return SelectionToolbarOutput::Hidden;
    };
    let top = app.preview.markdown.drawn.screen_y(0.0);
    let left = laid.column_bounds().0;
    let (w, h) = toolbar_size(&app.palette);
    if area.w < w + 16.0 {
        return SelectionToolbarOutput::Hidden;
    }
    let x = if (start.1 - end.1).abs() < 0.5 {
        left + (start.0 + end.0) / 2.0 - w / 2.0
    } else {
        left + start.0
    };
    let x = app.preview.markdown.toolbar_left.unwrap_or(x);
    let x = x.clamp(area.x + 8.0, area.right() - w - 8.0).round();
    let above = top + start.1 - OFFSET - h;
    let y = if above >= area.y + 4.0 {
        above
    } else {
        top + end.1 + end.2 + OFFSET
    };
    if y < area.y || y + h > area.bottom() {
        return SelectionToolbarOutput::Hidden;
    }
    let card = Rect::new(x, y.round(), w, h);
    let active = app.active_tools();
    let hovered = match app.pointer.hover {
        Hover::Markdown(MarkdownHover::SelectionTool(tool)) => Some(tool),
        _ => None,
    };
    let mut hits = plinth_cpui::HitMap::new();
    // 先追加卡片背景，再追加各工具按钮，确保 `HitMap::at` 逆序查找时按钮优先命中。
    hits.push(card, crate::app::hits::SelectionBarHit::Card);
    draw_strip(
        frame,
        &app.palette,
        card,
        &active,
        hovered,
        |button, tool| {
            hits.push(button, crate::app::hits::SelectionBarHit::Tool(tool));
        },
    );
    SelectionToolbarOutput::Drawn(hits)
}

pub(in crate::view) fn toolbar_size(p: &Palette) -> (f32, f32) {
    let s = &p.selection_toolbar;
    let groups = Tool::ALL.iter().filter(|t| t.starts_group()).count() as f32;
    let n = Tool::ALL.len() as f32;
    (
        n * s.button + 2.0 * s.padding + (n - 1.0) * s.gap + groups * (SEPARATOR + s.gap),
        s.button + s.padding * 2.0,
    )
}

/// 预览与真实选区共用图标、分隔和选中样式，只有编辑器登记点击区域。
pub(in crate::view) fn draw_strip(
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    card: Rect,
    active: &[Tool],
    hovered: Option<Tool>,
    mut register: impl FnMut(Rect, Tool),
) {
    let s = &p.selection_toolbar;
    let radius = s.radius.min(card.h / 2.0);
    let covered = frame.covered(card, radius);
    if s.shadow {
        crate::view::draw_shadow(frame, p, card, radius, ShadowLevel::Subtle, Some(covered));
    }
    if let Some(border) = s.border {
        frame.rect_except(card.inset(-1.0, -1.0), border, radius + 1.0, covered);
    }
    frame.rounded(
        card,
        s.background.unwrap_or_else(|| p.toolbar_bg(false)),
        radius,
    );
    let mut x = card.x + s.padding;
    for tool in Tool::ALL {
        if tool.starts_group() {
            let line = Rect::new(
                x + s.gap / 2.0 - 0.5,
                card.y + card.h / 2.0 - 8.0,
                1.0,
                16.0,
            );
            frame.rect_clipped(line, p.separator, 0.0, card);
            x += SEPARATOR + s.gap;
        }
        let button = Rect::new(x, card.y + s.padding, s.button, s.button);
        let hovered = hovered == Some(tool);
        let on = active.contains(&tool);
        let color = if on {
            s.active
        } else if hovered {
            s.hover
        } else {
            s.icon
        };
        if s.background.is_some() {
            // 自定义底色可能与编辑区明暗相反，让按钮底色跟随工具栏。
            if on || hovered {
                let tint = if on { 0.14 } else { 0.08 };
                frame.rect_clipped(
                    button,
                    color.alpha(tint * color.a),
                    crate::theme::RADIUS_ROW,
                    card,
                );
            }
        } else {
            crate::view::draw_toolbar_button(
                frame,
                p,
                button,
                card,
                crate::view::ButtonState {
                    hovered,
                    active: on,
                },
            );
        }
        let center = (button.x + s.button / 2.0, button.y + s.button / 2.0);
        icons::with_emphasized(on, || {
            icons::writing_sized(frame, center, tool.glyph(), s.icon_size, color, card);
        });
        register(button, tool);
        x += s.button + s.gap;
    }
}
