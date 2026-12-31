//! mermaid 图的布局与绘制；解析见 `plinth_markdown::mermaid`。
//!
//! 配色与主题覆盖见 `look`，共用几何图元见 `geom`，流程图与分栏方框排布见 `flow`；各图种的
//! 专用布局和绘制见同名子模块。坐标单位均为逻辑像素。

use plinth_markdown::Align;
use plinth_markdown::mermaid::{self, Diagram};
use plinth_render::{Color, FontKind, Rect, Stroke};

use super::memo::Piece;
use super::{Cx, Env, Flow as Laid, Item, Out, Para, Scroller, SourceBlockKind, TextDirection};

mod architecture;
mod c4;
mod class;
mod compound;
mod er;
mod flow;
mod gantt;
mod geom;
mod git;
mod kanban;
mod look;
mod mindmap;
mod packet;
mod pie;
mod quadrant;
mod radar;
mod rank;
mod sankey;
mod sequence;
mod square;
mod timeline;
mod xychart;

use flow::vertical_flow_candidates;
use geom::{Point, bounds, clip, closed, draw_shape, ellipse, outline};
pub(crate) use geom::{arrow_head, dashed};
pub(crate) use look::Look;
use look::mix;
#[cfg(test)]
use look::{EDGE_THICK, EDGE_WIDTH};
use plinth_render::rounded_outline;

/// 流程图宽于可用宽度时，节点与连线文字的折行宽度相对原宽度的比例。
///
/// 先按该比例折行重排，仍然过宽才缩小字号：多折一行对可读性的影响小于整体缩小字号。取自
/// 调参：0.7 时常见的横向架构图宽度可减少约四分之一，节点高度增加不超过一行。
const NARROW_WRAP: f32 = 0.7;

/// 高于上限（`Cx::tall`）的图字号缩小的下限，为默认字号的比例。
const TALL_MIN_SCALE: f32 = 0.6;
/// 横向流程图（`LR`/`RL`）缩放至低于该比例时，优先尝试切换为纵向（`TB`）排布以保持可读字号。
const LR_READABLE_SCALE: f32 = 0.80;
/// 收起的图底部渐隐的高度（逻辑像素）。
const FADE: f32 = 48.0;
/// 渐隐的层数。
const FADE_STEPS: usize = 12;
/// 「展开全部」「收起」一行的高度（逻辑像素）。
const TOGGLE_ROW: f32 = 40.0;

/// 解析一张图；无法识别、超出上限或不支持绘制的图返回 `None`。
pub(super) fn supported(source: &str) -> Option<Diagram> {
    mermaid::parse_detailed(source).ok()
}

/// 返回 Mermaid 源码无法绘制时的本地化原因说明；可正常绘制时返回 `None`。
pub(super) fn error_message(source: &str) -> Option<String> {
    use mermaid::ParseError;
    let err = mermaid::parse_detailed(source).err()?;
    Some(match err {
        ParseError::Empty => plinth_i18n::t!("preview-mermaid-error-empty").to_owned(),
        ParseError::UnknownKind(kind) => {
            plinth_i18n::t!("preview-mermaid-error-unknown", kind = kind.as_str())
        }
        ParseError::Unsupported(kind) => {
            plinth_i18n::t!("preview-mermaid-error-unsupported", kind = kind.as_str())
        }
        ParseError::LimitExceeded => plinth_i18n::t!("preview-mermaid-error-limit").to_owned(),
        ParseError::InvalidSyntax => plinth_i18n::t!("preview-mermaid-error-syntax").to_owned(),
    })
}

/// 判断源码是否能渲染为受支持的 Mermaid 图表。
pub(super) fn is_supported(source: &str) -> bool {
    supported(source).is_some()
}

/// 排好的一段图里的文字：单独排好的段和它的宽高（逻辑像素）。
pub(crate) struct Label {
    /// 单独排好的这一段（坐标从 0 起）。
    piece: Piece,
    /// 段的宽度（逻辑像素）。
    w: f32,
    /// 段的高度（逻辑像素）。
    h: f32,
}

/// 返回图的源码哈希，用于开合标识（见 `Cx::toggle_id`）。
fn tall_id(source: &str) -> u64 {
    use std::hash::Hash;
    super::memo::key(|h| ("mermaid-tall", source).hash(h))
}

/// [`Cx::fit_diagram_width`] 的宽度拟合约束与配色。
#[derive(Clone, Copy)]
struct FitSpec {
    initial_size: f32,
    width: f32,
    width_floor: f32,
    look: Look,
}

/// [`Cx::diagram_parsed`] 的位置、源码与可用宽度信息。
#[derive(Clone, Copy)]
pub(super) struct DiagramSlot<'a> {
    pub(super) source: &'a str,
    pub(super) fence: Option<u32>,
    pub(super) origin: (f32, f32),
    pub(super) width: f32,
}

impl Cx<'_, '_> {
    /// 排一张 mermaid 图，左上角在 `origin`、最宽 `width`（逻辑像素），水平居中。
    ///
    /// 认不出、不会画的图返回 `None`（按代码块显示）。
    pub(crate) fn diagram(
        &mut self,
        source: &str,
        fence: Option<u32>,
        origin: (f32, f32),
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Option<Laid> {
        let diagram = supported(source)?;
        let slot = DiagramSlot {
            source,
            fence,
            origin,
            width,
        };
        Some(self.diagram_parsed(diagram, slot, env, out))
    }

    /// 排版已解析的 Mermaid 图表，避免调用方在预览校验后重复解析源码。
    pub(super) fn diagram_parsed(
        &mut self,
        diagram: Diagram,
        slot: DiagramSlot<'_>,
        env: Env,
        out: &mut Out,
    ) -> Laid {
        let DiagramSlot {
            source,
            fence,
            origin: (x, y),
            width,
        } = slot;
        let look = self.look(env, &diagram);
        let (text_len, chars) = (self.text.len(), self.chars);
        let first_item = out.items.len();
        let mut active_diagram = diagram;
        let initial_size = self.base * self.style.mermaid.font_scale;
        let floor = initial_size * TALL_MIN_SCALE;
        let width_floor = if self.horizontal_scroll { floor } else { 0.0 };
        let fit = FitSpec {
            initial_size,
            width,
            width_floor,
            look,
        };
        let mut items = Vec::new();
        // 图宽于可用宽度时，先按 `NARROW_WRAP` 折窄文字重排，仍然过宽再按超出的比例缩小字号
        // 重排，使整张图无需横向滚动即可完整显示。文字折行不随字号严格按比例变化，一次缩小后
        // 可能仍然过宽。宽度按实际绘制范围计算：子图、连线避让处可能使图左侧留有空白，放置时
        // 去掉这段空白。
        let (mut bounds, mut h, mut size, mut wrap) =
            self.fit_diagram_width(&active_diagram, fit, (text_len, chars), &mut items);
        let mut w = bounds.1 - bounds.0;
        // 横向流程图（LR / RL）即使折窄缩字后仍溢出或字号过小时，自动尝试纵向（TB）候选布局；
        // 只有能消除溢出或在均能放下时带来明显更大字号才切换。
        if let Diagram::Flow(flow) = &active_diagram
            && (w > width + 0.5 || size < initial_size * LR_READABLE_SCALE)
        {
            let mut best_tail = self.text[text_len..].to_owned();
            let mut best_chars = self.chars;
            let candidates = vertical_flow_candidates(flow);
            let mut cand_items = Vec::new();
            for cand in candidates {
                let cand_diagram = Diagram::Flow(cand);
                let (c_bounds, c_h, c_size, c_wrap) =
                    self.fit_diagram_width(&cand_diagram, fit, (text_len, chars), &mut cand_items);
                let c_w = c_bounds.1 - c_bounds.0;
                let best_over = (w - width).max(0.0);
                let cand_over = (c_w - width).max(0.0);
                let better =
                    cand_over + 0.5 < best_over || (cand_over <= 0.5 && c_size > size + 0.25);
                if better {
                    active_diagram = cand_diagram;
                    std::mem::swap(&mut items, &mut cand_items);
                    bounds = c_bounds;
                    h = c_h;
                    size = c_size;
                    wrap = c_wrap;
                    w = c_w;
                    best_tail = self.text[text_len..].to_owned();
                    best_chars = self.chars;
                    if cand_over <= 0.5 && c_size >= initial_size * LR_READABLE_SCALE {
                        break;
                    }
                }
            }
            self.text.truncate(text_len);
            self.text.push_str(&best_tail);
            self.chars = best_chars;
        }
        // 缩到下限以内能放下时缩小字号，否则保持字号并收起。
        let canonical_id = self.toggle_id(tall_id(source));
        let id = self.mermaid_toggle_override.unwrap_or(canonical_id);
        let open = self.toggled.contains(&id);
        let tall = self.tall;
        let shrink = h > tall && size * tall / h * 0.98 >= floor;
        for _ in 0..3 {
            if !shrink || h <= tall || size <= floor {
                break;
            }
            size = (size * tall / h * 0.98).max(floor);
            items.clear();
            self.text.truncate(text_len);
            self.chars = chars;
            (bounds, h) = self.diagram_pass(&active_diagram, size, wrap, look, &mut items);
        }
        let clipped = !open && h > tall;
        let toggle = h > tall;
        let w = bounds.1 - bounds.0;
        let v_pad = if out.options.code_toolbar {
            (self.base * 1.0).round()
        } else {
            0.0
        };
        let inner_y = y + v_pad;
        let dx = x + ((width - w) / 2.0).max(0.0) - bounds.0;
        // 收起时只保留完全位于截断线以上的项。
        let keep = |item: &Item| !clipped || item.span_y().1 <= tall;
        out.items.extend(
            items
                .iter()
                .filter(|i| keep(i))
                .map(|item| item.moved(dx, inner_y, 0)),
        );
        let h = if clipped { tall } else { h };
        let h = if self.horizontal_scroll && w > width + 0.5 {
            let h = h + super::SCROLL_BAR_ROOM;
            out.scrolls.push(Scroller {
                items: first_item as u32..out.items.len() as u32,
                rect: Rect::new(x, y, width, h + v_pad * 2.0),
                content: w,
                clip_to_rect: true,
            });
            h
        } else {
            h
        };
        if clipped {
            let band = FADE / FADE_STEPS as f32;
            for k in 0..FADE_STEPS {
                let alpha = (k + 1) as f32 / FADE_STEPS as f32;
                let top = inner_y + h - FADE + band * k as f32;
                out.items.push(Item::Fill {
                    rect: Rect::new(x, top, width, band + 0.5),
                    color: self.surface.alpha(alpha),
                    radius: 0.0,
                });
            }
        }
        let h = if toggle {
            let label = match clipped {
                true => plinth_i18n::t!("preview-markdown-diagram-expand"),
                false => plinth_i18n::t!("preview-markdown-diagram-collapse"),
            };
            // 开合按钮：文字和指向展开方向的箭头。
            let size = self.base * 0.8125;
            let text_w = self.fonts.measure(FontKind::Ui, size, label);
            let (arrow, gap, pad) = (size * 0.32, size * 0.4, size * 0.9);
            let pill_w = (pad * 2.0 + text_w + gap + arrow * 2.0).round();
            let pill_h = (size * 1.9).round();
            let row_y = inner_y + h + (TOGGLE_ROW - pill_h) / 2.0;
            let pill = Rect::new(
                (x + (width - pill_w) / 2.0).round(),
                row_y.round(),
                pill_w,
                pill_h,
            );
            out.items.push(Item::Fill {
                rect: pill,
                color: self.colors.code_block,
                radius: pill_h / 2.0,
            });
            let color = self.colors.muted;
            out.items.push(Item::Text {
                x: pill.x + pad,
                baseline: pill.y + pill_h / 2.0 + size * 0.35,
                text: label.into(),
                font: FontKind::Ui,
                faux: Default::default(),
                size,
                color,
                span: None,
            });
            let (ax, ay) = (pill.x + pad + text_w + gap + arrow, pill.y + pill_h / 2.0);
            let dy = if clipped { arrow * 0.5 } else { -arrow * 0.5 };
            out.items.push(Item::Path {
                rect: Rect::new(ax - arrow, ay - arrow, arrow * 2.0, arrow * 2.0),
                strokes: std::sync::Arc::from([
                    Stroke::Line(ax - arrow, ay - dy, ax, ay + dy),
                    Stroke::Line(ax, ay + dy, ax + arrow, ay - dy),
                ]),
                width: 1.3,
                color,
            });
            out.items.push(Item::Action {
                rect: pill,
                action: super::PreviewAction::ToggleDetails(id),
            });
            h + TOGGLE_ROW
        } else {
            h
        };
        let total_h = h + v_pad * 2.0;
        // 记录图所在的一栏：鼠标悬停时显示柔和外框与右上角 [放大预览] [</>] 按钮。
        let diagram_rect = Rect::new(x, y, width, total_h);
        out.items.push(Item::Code {
            rect: diagram_rect,
            text: source.into(),
            lang: "mermaid".into(),
            fence,
            diagram: true,
            editing: false,
            label_width: 0.0,
            slot_cy: 0.0,
        });
        let rel_range = if env.depth == 0 {
            0..u32::MAX
        } else {
            let s = fence.unwrap_or(0);
            s..s
        };
        self.push_source_target(
            out,
            diagram_rect,
            rel_range,
            SourceBlockKind::Mermaid,
            source.into(),
        );
        if !self.in_property_panel
            && diagram_rect.w > 0.0
            && diagram_rect.h > 0.0
            && let Some(st) = out.source_targets.last_mut()
        {
            st.toggle_id = Some(id);
            st.canonical_toggle_id = Some(canonical_id);
        }
        self.end_paragraph();
        Laid {
            height: total_h,
            ..Laid::default()
        }
    }

    /// 为全屏查看排版一张图：先按正文中图的默认字号（`1.0x`）排布，再整体等比缩放到
    /// `zoom` 倍，确保缩放期间文字断行和节点布局完全稳定。`narrow` 为真时按 `NARROW_WRAP`
    /// 折窄文字。
    ///
    /// 返回各项（左上角在原点）和宽高（逻辑像素）；无法识别或不支持绘制的图返回 `None`。
    pub fn diagram_alone(
        &mut self,
        source: &str,
        zoom: f32,
        narrow: bool,
        env: Env,
    ) -> Option<(Vec<Item>, f32, f32)> {
        let diagram = supported(source)?;
        let look = self.look(env, &diagram);
        let mut items = Vec::new();
        let base_size = self.base * self.style.mermaid.font_scale;
        let wrap = if narrow { NARROW_WRAP } else { 1.0 };
        let ((left, right), h) = self.diagram_pass(&diagram, base_size, wrap, look, &mut items);
        let scale = (zoom - 1.0).abs() > 1e-6;
        let items = items
            .iter()
            .map(|item| {
                let moved = item.moved(-left, 0.0, 0);
                if scale { moved.scaled(zoom) } else { moved }
            })
            .collect();
        Some((items, (right - left) * zoom, h * zoom))
    }

    /// 最多折窄 1 次、缩小字号 2 次（共 4 轮），尝试让图宽不超过 `fit.width`；返回实际绘制
    /// 边界、高度、最终字号和最终折行比例。
    fn fit_diagram_width(
        &mut self,
        diagram: &Diagram,
        fit: FitSpec,
        (text_len, chars): (usize, usize),
        items: &mut Vec<Item>,
    ) -> ((f32, f32), f32, f32, f32) {
        let mut size = fit.initial_size;
        let mut wrap = 1.0;
        let mut bounds = (0.0, 0.0);
        let mut h = 0.0;
        for _ in 0..4 {
            items.clear();
            self.text.truncate(text_len);
            self.chars = chars;
            (bounds, h) = self.diagram_pass(diagram, size, wrap, fit.look, items);
            let w = bounds.1 - bounds.0;
            if w <= fit.width {
                break;
            }
            if wrap > NARROW_WRAP
                && matches!(
                    diagram,
                    Diagram::Architecture(_)
                        | Diagram::Flow(_)
                        | Diagram::Context(_)
                        | Diagram::Class(_)
                        | Diagram::Er(_)
                )
            {
                wrap = NARROW_WRAP;
                continue;
            }
            let next = (size * fit.width / w * 0.98).max(fit.width_floor);
            if next >= size {
                break;
            }
            size = next;
        }
        (bounds, h, size, wrap)
    }

    /// 按字号 `size`、折行比例 `wrap` 排版一次，各项写入 `items`；返回实际绘制的左右边界和
    /// 高度（逻辑像素）。
    fn diagram_pass(
        &mut self,
        diagram: &Diagram,
        size: f32,
        wrap: f32,
        look: Look,
        items: &mut Vec<Item>,
    ) -> ((f32, f32), f32) {
        let laid = match diagram {
            Diagram::Context(c) => self.context(c, size, wrap, look, items),
            Diagram::Architecture(graph) => self.architecture(graph, size, wrap, look, items),
            Diagram::Flow(flow) => self.flowchart(flow, size, wrap, look, items),
            Diagram::Sequence(seq) => self.sequence(seq, size, look, items),
            Diagram::Pie(pie) => self.pie(pie, size, look, items),
            Diagram::Class(class) => self.class(class, size, wrap, look, items),
            Diagram::Er(er) => self.er(er, size, wrap, look, items),
            Diagram::Mindmap(map) => self.mindmap(map, size, look, items),
            Diagram::Git(git) => self.git(git, size, look, items),
            Diagram::Gantt(gantt) => self.gantt(gantt, size, look, items),
            Diagram::Sankey(sk) => self.sankey(sk, size, look, items),
            Diagram::XyChart(xy) => self.xychart(xy, size, look, items),
            Diagram::Quadrant(q) => self.quadrant(q, size, look, items),
            Diagram::Timeline(tl) => self.timeline(tl, size, look, items),
            Diagram::Kanban(kb) => self.kanban(kb, size, look, items),
            Diagram::Radar(rd) => self.radar(rd, size, look, items),
            Diagram::Packet(pkt) => self.packet(pkt, size, look, items),
            Diagram::Unsupported(_) => (0.0, 0.0),
        };
        let bounds = items
            .iter()
            .map(Item::span_x)
            .fold((f32::MAX, f32::MIN), |(a, b), (l, r)| (a.min(l), b.max(r)));
        let bounds = if bounds.0 > bounds.1 {
            (0.0, laid.0)
        } else {
            bounds
        };
        let front_title = match diagram {
            Diagram::Architecture(graph) => graph.title.as_deref(),
            Diagram::Flow(f) => f.title.as_deref(),
            Diagram::Class(c) => c.title.as_deref(),
            Diagram::Er(e) => e.title.as_deref(),
            Diagram::Mindmap(m) => m.title.as_deref(),
            Diagram::Git(g) => g.title.as_deref(),
            Diagram::Sankey(sk) => sk.title.as_deref(),
            Diagram::Kanban(kb) => kb.title.as_deref(),
            _ => None,
        }
        .filter(|t| !t.is_empty());
        if let Some(title) = front_title {
            let max_w = (bounds.1 - bounds.0).max(size * 24.0);
            let t = self.styled_label(title, size * 1.1, look.text, max_w, true);
            let dy = t.h + size * 0.8;
            for item in items.iter_mut() {
                *item = item.moved(0.0, dy, 0);
            }
            let cx = (bounds.0 + bounds.1) / 2.0;
            self.put_label(&t, cx, t.h / 2.0, items);
            return (
                (bounds.0.min(cx - t.w / 2.0), bounds.1.max(cx + t.w / 2.0)),
                laid.1 + dy,
            );
        }
        (bounds, laid.1)
    }

    /// 单独排一段图里的文字（`\n` 分行），字号 `size`，最宽 `max`，各行居中。
    fn label(&mut self, text: &str, size: f32, color: Color, max: f32) -> Label {
        self.styled_label(text, size, color, max, false)
    }

    /// 同 [`Cx::label`]，`bold` 为真时使用粗体。
    fn styled_label(&mut self, text: &str, size: f32, color: Color, max: f32, bold: bool) -> Label {
        let para = Para {
            font: FontKind::Body,
            weight: None,
            size,
            bold,
            strike: false,
            color,
            line: 1.35,
            letter_spacing: None,
            align: Align::Center,
            keep_spaces: false,
            first_line_indent: 0.0,
            direction: TextDirection::Auto,
            flush_leading_code: false,
        };
        if text.is_empty() {
            let piece = self.isolated(|_, _| Laid::default());
            return Label {
                piece,
                w: 0.0,
                h: 0.0,
            };
        }
        let inline = mermaid::label_inline(text);
        let (word, line) = self.measure(&inline, para);
        let w = line.min(max).max(word.min(max)).ceil();
        let piece = self.isolated(|cx, out| cx.flow_at(&inline, 0.0, 0.0, w, para, out));
        let h = piece.height;
        Label { piece, w, h }
    }

    /// 把排好的文字放在中心 `(cx, cy)`。
    fn put_label(&mut self, label: &Label, cx: f32, cy: f32, out: &mut Vec<Item>) {
        self.paste(&label.piece, cx - label.w / 2.0, cy - label.h / 2.0, 0, out);
    }
}
