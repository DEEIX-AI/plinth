//! 桥接 `taffy::TaffyTree` 与 [`plinth_render::Frame`]：完成测量、Flexbox 布局、递归绘制与命中收集。

use std::borrow::Cow;

use plinth_render::{Faux, Frame, Rect};
use taffy::LayoutOutput;
use taffy::prelude::{AvailableSpace, NodeId, Size, Style, TaffyTree};
use taffy::style::{AlignItems, Dimension, Display, FlexDirection};

use crate::hit::{FrameInput, HitMap, InputModality};
use crate::node::{
    CardFrame, Node, NodeInteraction, NodeKind, PaintRefinement, PaintStyle, TextAlign, TextSpec,
};
use crate::wrap::{truncate_end, wrap_text};

/// 界面字体垂直视觉居中的参考度量。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextBasis {
    /// 界面正文字号（逻辑像素）。
    pub ui_size: f32,
    /// 界面字体小写 `x` 高度（逻辑像素）。
    pub x_height: f32,
    /// 界面字体大写字母高度（逻辑像素）。
    pub cap_height: f32,
}

impl TextBasis {
    /// 返回字号为 `size` 的文本在 `row` 内垂直居中时的基线 y 坐标（逻辑像素，取整）。
    pub fn baseline(self, row: Rect, size: f32) -> f32 {
        let k = if self.ui_size > 0.0 {
            size / self.ui_size
        } else {
            1.0
        };
        let optical = (self.x_height + self.cap_height) * k / 4.0;
        (row.y + row.h / 2.0 + optical).round()
    }

    /// 返回不含小写字母（如数字、快捷键或纯大写标签）在 `row` 内垂直居中的基线 y 坐标；
    /// 含中日韩字符时退回视觉中心基线 [`Self::baseline`]。
    pub fn caps_baseline(self, row: Rect, size: f32, text: &str) -> f32 {
        if text.chars().any(|c| c >= '\u{2E80}') {
            self.baseline(row, size)
        } else {
            let k = if self.ui_size > 0.0 {
                size / self.ui_size
            } else {
                1.0
            };
            (row.y + row.h / 2.0 + self.cap_height * k / 2.0).round()
        }
    }
}

/// 布局阶段保留在 `TaffyTree` 上下文之外的节点数据。
struct Entry<'a, A> {
    taffy_id: NodeId,
    paint: PaintStyle,
    kind: NodeKind<'a>,
    children: Vec<usize>,
    hit: Option<A>,
    interaction: Option<Box<NodeInteraction>>,
}

struct PrepaintHit {
    node: usize,
    rect: Rect,
    occlude: bool,
}

/// 已完成 Flexbox 布局的界面树。
///
/// 允许调用方先读取 [`LaidOut::root_size`]（例如把弹窗卡片居中），再调用 [`LaidOut::paint_at`]
/// 绘制到指定起点并产出 [`HitMap`]。
pub struct LaidOut<'a, A> {
    tree: TaffyTree<usize>,
    entries: Vec<Entry<'a, A>>,
    root: usize,
    basis: TextBasis,
}

/// 卡片外框阴影与 1px 描边向矩形外扩展的安全边距（逻辑像素），用于裁剪与脏区相交判断。
const CARD_SHADOW_PAD: f32 = 20.0;

/// 矩形是否具有正面积。
fn non_empty(rect: Rect) -> bool {
    rect.w > 0.0 && rect.h > 0.0
}

impl<'a, A> LaidOut<'a, A> {
    /// 返回根节点布局后的 `(宽, 高)`（逻辑像素）。
    pub fn root_size(&self) -> (f32, f32) {
        self.tree
            .layout(self.entries[self.root].taffy_id)
            .map_or((0.0, 0.0), |layout| (layout.size.width, layout.size.height))
    }

    /// 以 `origin` 为左上角把整棵树绘制到 `frame`，超出 `clip` 的部分裁剪，并返回收集到的 [`HitMap`]。
    ///
    /// 完全落在 `clip` 之外的叶节点会跳过文本排版与自定义绘制回调；带裁剪的不可见容器会直接剪枝整棵子树。
    pub fn paint_at(mut self, frame: &mut Frame<'_>, origin: (f32, f32), clip: Rect) -> HitMap<A> {
        self.paint_at_with(frame, origin, clip, clip, &mut Option::take)
    }

    /// 以 `origin` 为左上角、结合指针/按下/焦点输入快照绘制整棵树：
    /// 在绘制前统一执行 `prepaint` 矩形收集与逆序遮挡判定，从而无须向组件手传 `hovered` 状态。
    pub fn paint_with_input(
        mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        input: FrameInput<'_, A>,
    ) -> HitMap<A>
    where
        A: PartialEq,
    {
        self.paint_with_input_with(frame, origin, clip, clip, input, &mut Option::take)
    }

    /// 以 `origin` 为左上角仅重绘与局部脏区 `dirty` 相交的节点，并仍返回 `clip` 范围内的完整 [`HitMap`]。
    ///
    /// 适合先恢复 [`crate::SurfaceCache`] 静态快照，再仅局部重绘悬停或状态变化的控件区域。
    pub fn paint_dirty(
        mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        dirty: Rect,
    ) -> HitMap<A> {
        self.paint_at_with(
            frame,
            origin,
            clip,
            clip.intersect(dirty),
            &mut Option::take,
        )
    }

    /// 以 `origin` 为左上角、结合 [`FrameInput`] 仅重绘与局部脏区 `dirty` 相交的节点，并仍返回完整 [`HitMap`]。
    pub fn paint_dirty_with_input(
        mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        dirty: Rect,
        input: FrameInput<'_, A>,
    ) -> HitMap<A>
    where
        A: PartialEq,
    {
        self.paint_with_input_with(
            frame,
            origin,
            clip,
            clip.intersect(dirty),
            input,
            &mut Option::take,
        )
    }

    fn paint_at_with<FH>(
        &mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        paint_clip: Rect,
        extract_hit: &mut FH,
    ) -> HitMap<A>
    where
        FH: FnMut(&mut Option<A>) -> Option<A>,
    {
        let mut hits = HitMap::new();
        let mut groups = Vec::new();
        self.paint_node(
            self.root,
            origin,
            clip,
            paint_clip,
            frame,
            &mut hits,
            &[],
            &|_| false,
            &|_| false,
            InputModality::Mouse,
            &mut groups,
            None,
            extract_hit,
        );
        hits
    }

    fn paint_with_input_with<FH>(
        &mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        paint_clip: Rect,
        input: FrameInput<'_, A>,
        extract_hit: &mut FH,
    ) -> HitMap<A>
    where
        A: PartialEq,
        FH: FnMut(&mut Option<A>) -> Option<A>,
    {
        let mut prepaint = Vec::new();
        self.collect_prepaint_hits(self.root, origin, clip, &mut prepaint);
        let hovered = self.resolve_hovered_nodes(&prepaint, input);
        let mut hits = HitMap::new();
        let mut groups = Vec::new();
        let is_pressed = |a: &A| input.pressed.is_some_and(|p| p == a);
        let is_focused = |a: &A| input.focused.is_some_and(|f| f == a);
        self.paint_node(
            self.root,
            origin,
            clip,
            paint_clip,
            frame,
            &mut hits,
            &hovered,
            &is_pressed,
            &is_focused,
            input.modality,
            &mut groups,
            None,
            extract_hit,
        );
        hits
    }

    fn collect_prepaint_hits(
        &self,
        index: usize,
        parent_origin: (f32, f32),
        clip: Rect,
        out: &mut Vec<PrepaintHit>,
    ) {
        let entry = &self.entries[index];
        let Ok(&layout) = self.tree.layout(entry.taffy_id) else {
            return;
        };
        let rect = Rect::new(
            parent_origin.0 + layout.location.x,
            parent_origin.1 + layout.location.y,
            layout.size.width,
            layout.size.height,
        );
        let style = entry.paint;
        let visible = rect.intersect(clip);
        let is_visible = non_empty(visible);
        if style.clip && !is_visible {
            return;
        }

        let static_visible = style.visible && style.opacity > 0.0;
        let can_hover_reveal = entry
            .interaction
            .as_ref()
            .is_some_and(|i| i.group_hover.is_some_and(|(_, r)| r.visible == Some(true)));
        if is_visible && (static_visible || can_hover_reveal) {
            let occlude = static_visible && entry.interaction.as_ref().is_some_and(|i| i.occlude);
            let needs_hit = occlude
                || entry.hit.is_some()
                || entry
                    .interaction
                    .as_ref()
                    .is_some_and(|i| i.hover.is_some() || i.group.is_some());
            if needs_hit {
                out.push(PrepaintHit {
                    node: index,
                    rect: visible,
                    occlude,
                });
            }
        }

        // 未开可见性且无可见精化的容器，其子节点也不会绘制。
        if !static_visible && !can_hover_reveal {
            return;
        }

        let child_clip = if style.clip { visible } else { clip };
        let child_origin = (rect.x, rect.y - style.scroll_y);
        for &child in &entry.children {
            self.collect_prepaint_hits(child, child_origin, child_clip, out);
        }
    }

    fn resolve_hovered_nodes(
        &self,
        prepaint: &[PrepaintHit],
        input: FrameInput<'_, A>,
    ) -> Vec<bool> {
        let mut hovered = vec![false; self.entries.len()];
        if input.modality != InputModality::Mouse {
            return hovered;
        }
        let Some((px, py)) = input.pointer else {
            return hovered;
        };
        for hit in prepaint.iter().rev() {
            if hit.rect.contains(px, py) {
                hovered[hit.node] = true;
                if hit.occlude {
                    break;
                }
            }
        }
        hovered
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    fn paint_node<FP, FF, FH>(
        &mut self,
        index: usize,
        parent_origin: (f32, f32),
        clip: Rect,
        paint_clip: Rect,
        frame: &mut Frame<'_>,
        hits: &mut HitMap<A>,
        hovered: &[bool],
        is_pressed: &FP,
        is_focused: &FF,
        modality: InputModality,
        groups: &mut Vec<(&'static str, bool)>,
        inherited_ink: Option<plinth_render::Color>,
        extract_hit: &mut FH,
    ) where
        FP: Fn(&A) -> bool,
        FF: Fn(&A) -> bool,
        FH: FnMut(&mut Option<A>) -> Option<A>,
    {
        let taffy_id = self.entries[index].taffy_id;
        let Ok(&layout) = self.tree.layout(taffy_id) else {
            return;
        };
        let rect = Rect::new(
            parent_origin.0 + layout.location.x,
            parent_origin.1 + layout.location.y,
            layout.size.width,
            layout.size.height,
        );
        let style = self.entries[index].paint;
        let visible = rect.intersect(clip);
        let is_visible = non_empty(visible);
        let node_hovered = hovered.get(index).copied().unwrap_or(false);

        let interaction = self.entries[index].interaction.as_ref();
        let mut refinement = PaintRefinement::default();
        if let Some(inter) = interaction {
            let hit_ref = self.entries[index].hit.as_ref();
            if modality == InputModality::Keyboard
                && let (Some(hit_act), Some(r)) = (hit_ref, inter.focus_visible)
                && is_focused(hit_act)
            {
                refinement.merge(r);
            }
            if let Some((group_name, r)) = inter.group_hover
                && groups
                    .iter()
                    .rev()
                    .find(|(name, _)| *name == group_name)
                    .is_some_and(|(_, is_hovered)| *is_hovered)
            {
                refinement.merge(r);
            }
            if node_hovered && let Some(r) = inter.hover {
                refinement.merge(r);
            }
            if let (Some(hit_act), Some(r)) = (hit_ref, inter.active)
                && is_pressed(hit_act)
            {
                refinement.merge(r);
            }
        }

        let effective_visible = refinement.visible.unwrap_or(style.visible);
        let effective_opacity = refinement.opacity.unwrap_or(style.opacity).clamp(0.0, 1.0);
        if !effective_visible || effective_opacity <= 0.0 {
            return;
        }

        let effective_bg = refinement.bg.or(style.bg);
        let effective_border = refinement.border.or(style.border);
        let occludes = interaction.is_some_and(|i| i.occlude);
        let group_name = interaction.and_then(|i| i.group);

        let paint_visible = rect.intersect(paint_clip);
        let card_touches = style.card.is_some()
            && non_empty(
                rect.inset(-CARD_SHADOW_PAD, -CARD_SHADOW_PAD)
                    .intersect(paint_clip),
            );
        let should_paint = non_empty(paint_visible) || card_touches;

        // 不可见的裁剪容器既不可能命中、也不可能露出子节点，整棵子树直接剪枝。
        if style.clip && !is_visible && !card_touches {
            return;
        }

        if occludes && is_visible {
            hits.push_occlude(visible);
        }
        // 在子节点之前注册本节点的命中区域，因此子节点若也带 hit 会在逆序查找中优先命中。
        let owns_ink = self.entries[index].hit.is_some();
        if is_visible && let Some(action) = extract_hit(&mut self.entries[index].hit) {
            hits.push(visible, action);
        }

        // 容器的状态文字色传递到文字与着色图标。嵌套按钮有自己的状态边界。
        let text_override = refinement
            .text_color
            .or(if owns_ink { None } else { inherited_ink });
        let child_count = self.entries[index].children.len();
        let basis = self.basis;

        let mut draw_contents = |frame: &mut Frame<'_>| {
            if should_paint {
                // 1. 卡片外框阴影与 1px 细边（需在底色之前绘制，覆盖区域跳过内部阴影）。
                if let Some(CardFrame {
                    shadow,
                    border_base,
                    border,
                }) = style.card
                {
                    let covered = frame.covered(rect, style.radius);
                    frame.shadow(
                        rect,
                        style.radius,
                        crate::widgets::CARD_SHADOW_BLUR,
                        crate::widgets::CARD_SHADOW_OFFSET_Y,
                        shadow,
                        Some(covered),
                    );
                    let edge = rect.inset(-1.0, -1.0);
                    frame.rect_except(edge, border_base, style.radius + 1.0, covered);
                    frame.rect_except(edge, border, style.radius + 1.0, covered);
                }

                // 2. 背景底色。
                if let Some(bg) = effective_bg
                    && non_empty(paint_visible)
                {
                    if style.radius > 0.0 {
                        frame.rect_clipped(rect, bg, style.radius, paint_clip);
                    } else {
                        frame.rect(paint_visible, bg);
                    }
                }

                // 3. 普通内侧描边边框。
                if let Some((width, color)) = effective_border
                    && width > 0.0
                    && non_empty(paint_visible)
                {
                    let inset = rect.inset(width / 2.0, width / 2.0);
                    let border_radius = (style.radius - width * 0.5).max(0.0);
                    let shapes = plinth_render::rounded_outline(
                        inset.x,
                        inset.y,
                        inset.w,
                        inset.h,
                        border_radius,
                    );
                    frame.stroke(&shapes, width, color, paint_clip);
                }

                // 4. 叶节点自身内容绘制。
                let leaf_clip = if style.clip {
                    paint_visible
                } else {
                    paint_clip
                };
                if non_empty(leaf_clip) {
                    match &mut self.entries[index].kind {
                        NodeKind::Container => {}
                        NodeKind::Text(spec) => {
                            if let Some(color) = text_override {
                                let saved = spec.color;
                                spec.color = color;
                                paint_text(frame, basis, spec, rect, leaf_clip);
                                spec.color = saved;
                            } else {
                                paint_text(frame, basis, spec, rect, leaf_clip);
                            }
                        }
                        NodeKind::Custom { paint, .. } => {
                            paint(frame, rect, leaf_clip);
                        }
                        NodeKind::TintedCustom { color, paint, .. } => {
                            paint(frame, rect, leaf_clip, text_override.unwrap_or(*color));
                        }
                    }
                }
            }

            if child_count == 0 {
                return;
            }
            if let Some(name) = group_name {
                groups.push((name, node_hovered));
            }
            let child_clip = if style.clip { visible } else { clip };
            let child_paint_clip = if style.clip {
                paint_visible
            } else {
                paint_clip
            };
            let child_origin = (rect.x, rect.y - style.scroll_y);
            if style.clip && non_empty(child_paint_clip) {
                frame.within(child_paint_clip, |frame| {
                    for ci in 0..child_count {
                        let child = self.entries[index].children[ci];
                        self.paint_node(
                            child,
                            child_origin,
                            child_clip,
                            child_paint_clip,
                            frame,
                            hits,
                            hovered,
                            is_pressed,
                            is_focused,
                            modality,
                            groups,
                            text_override,
                            extract_hit,
                        );
                    }
                });
            } else {
                for ci in 0..child_count {
                    let child = self.entries[index].children[ci];
                    self.paint_node(
                        child,
                        child_origin,
                        child_clip,
                        child_paint_clip,
                        frame,
                        hits,
                        hovered,
                        is_pressed,
                        is_focused,
                        modality,
                        groups,
                        text_override,
                        extract_hit,
                    );
                }
            }
            if group_name.is_some() {
                groups.pop();
            }
        };

        if effective_opacity < 1.0 {
            frame.with_opacity(effective_opacity, |frame| draw_contents(frame));
        } else {
            draw_contents(frame);
        }
    }
}

impl<'a, A: Clone> LaidOut<'a, A> {
    /// 非破坏性地把已完成布局的树重新绘制到 `frame`，不消费 [`LaidOut`] 以便跨帧复用布局结果。
    pub fn repaint_at(
        &mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
    ) -> HitMap<A> {
        self.paint_at_with(frame, origin, clip, clip, &mut |slot| slot.clone())
    }

    /// 非破坏性地结合 [`FrameInput`] 重新绘制整棵树；仅更新指针悬停、激活与焦点状态，跳过 `Taffy` 重排。
    pub fn repaint_with_input(
        &mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        input: FrameInput<'_, A>,
    ) -> HitMap<A>
    where
        A: PartialEq,
    {
        self.paint_with_input_with(frame, origin, clip, clip, input, &mut |slot| slot.clone())
    }

    /// 非破坏性地仅重绘与脏区 `dirty` 相交的节点，并仍返回完整 [`HitMap`]。
    pub fn repaint_dirty(
        &mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        dirty: Rect,
    ) -> HitMap<A> {
        self.paint_at_with(frame, origin, clip, clip.intersect(dirty), &mut |slot| {
            slot.clone()
        })
    }

    /// 非破坏性地结合 [`FrameInput`] 仅重绘与脏区 `dirty` 相交的节点，并仍返回完整 [`HitMap`]。
    pub fn repaint_dirty_with_input(
        &mut self,
        frame: &mut Frame<'_>,
        origin: (f32, f32),
        clip: Rect,
        dirty: Rect,
        input: FrameInput<'_, A>,
    ) -> HitMap<A>
    where
        A: PartialEq,
    {
        self.paint_with_input_with(
            frame,
            origin,
            clip,
            clip.intersect(dirty),
            input,
            &mut |slot| slot.clone(),
        )
    }
}

/// 在可用空间 `available`（逻辑像素，`None` 表示按内容自适应）下对声明式树执行 Flexbox 布局。
///
/// 当节点需要按内容自适应宽度（shrink-to-fit）同时受自身 `max_w` 约束并触发内部文本折行时，
/// 通过一层不拉伸子项的外壳把最大可用宽度以 `Definite` 传入，确保折行文本得到准确高度。
pub fn layout<'a, A>(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    available: (Option<f32>, Option<f32>),
    root: Node<'a, A>,
) -> LaidOut<'a, A> {
    let mut tree: TaffyTree<usize> = TaffyTree::new();
    let mut entries: Vec<Entry<'a, A>> = Vec::new();
    let root_max_w = match root.style.max_size.width.expand() {
        taffy::style::ExpandedLengthPercentageAuto::Length(v) => Some(v),
        _ => None,
    };
    let root_idx = build_tree(&mut tree, &mut entries, root);
    let root_taffy = entries[root_idx].taffy_id;

    let wrap_w = match (available.0, root_max_w) {
        (Some(a), Some(m)) => Some(a.min(m)),
        (Some(a), None) => Some(a),
        (None, Some(m)) => Some(m),
        (None, None) => None,
    };

    let (compute_root, space) = if let Some(max_w) = wrap_w
        && available.0.is_none()
        && let Ok(wrapper) = tree.new_with_children(
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::START,
                size: Size {
                    width: Dimension::length(max_w),
                    height: Dimension::auto(),
                },
                ..Style::default()
            },
            &[root_taffy],
        ) {
        // 用 `align-items: start` 的外壳把 `max_w` 作为确定上限传给子树：
        // 短内容按自身宽度收缩，长内容在 `max_w` 处折行并重新计算高度。
        (
            wrapper,
            Size {
                width: AvailableSpace::Definite(max_w),
                height: available
                    .1
                    .map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
            },
        )
    } else {
        (
            root_taffy,
            Size {
                width: available
                    .0
                    .map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
                height: available
                    .1
                    .map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
            },
        )
    };

    let _ = tree.compute_layout_with_measure(
        compute_root,
        space,
        |inputs, _node_id, context, _style| {
            let Some(&entry_idx) = context.as_deref() else {
                return LayoutOutput::HIDDEN;
            };
            let size = measure_leaf(
                &mut entries[entry_idx].kind,
                inputs.known_dimensions,
                inputs.available_space,
                frame,
            );
            LayoutOutput::from_outer_size(size)
        },
    );

    LaidOut {
        tree,
        entries,
        root: root_idx,
        basis,
    }
}

/// 在固定矩形 `bounds` 内完成布局并直接绘制整棵声明式树，返回收集到的 [`HitMap`]。
pub fn render<'a, A>(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    bounds: Rect,
    root: Node<'a, A>,
) -> HitMap<A> {
    let laid = layout(frame, basis, (Some(bounds.w), Some(bounds.h)), root);
    laid.paint_at(frame, (bounds.x, bounds.y), bounds)
}

/// 在固定矩形 `bounds` 内完成布局，并结合 [`FrameInput`] 自动解析悬停、激活与键盘焦点环后绘制。
pub fn render_with_input<'a, A: PartialEq>(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    bounds: Rect,
    root: Node<'a, A>,
    input: FrameInput<'_, A>,
) -> HitMap<A> {
    let laid = layout(frame, basis, (Some(bounds.w), Some(bounds.h)), root);
    laid.paint_with_input(frame, (bounds.x, bounds.y), bounds, input)
}

/// 在固定矩形 `bounds` 内完成布局，但仅重绘与脏区 `dirty` 相交的节点，返回完整 [`HitMap`]。
pub fn render_dirty<'a, A>(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    bounds: Rect,
    dirty: Rect,
    root: Node<'a, A>,
) -> HitMap<A> {
    let laid = layout(frame, basis, (Some(bounds.w), Some(bounds.h)), root);
    laid.paint_dirty(frame, (bounds.x, bounds.y), bounds, dirty)
}

/// 在固定矩形 `bounds` 内完成布局，结合 [`FrameInput`] 仅重绘与脏区 `dirty` 相交的节点并返回完整 [`HitMap`]。
pub fn render_dirty_with_input<'a, A: PartialEq>(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    bounds: Rect,
    dirty: Rect,
    root: Node<'a, A>,
    input: FrameInput<'_, A>,
) -> HitMap<A> {
    let laid = layout(frame, basis, (Some(bounds.w), Some(bounds.h)), root);
    laid.paint_dirty_with_input(frame, (bounds.x, bounds.y), bounds, dirty, input)
}

fn build_tree<'a, A>(
    tree: &mut TaffyTree<usize>,
    entries: &mut Vec<Entry<'a, A>>,
    node: Node<'a, A>,
) -> usize {
    let mut child_indices = Vec::with_capacity(node.children.len());
    let mut child_taffy_ids = Vec::with_capacity(node.children.len());
    for child in node.children {
        let idx = build_tree(tree, entries, child);
        child_taffy_ids.push(entries[idx].taffy_id);
        child_indices.push(idx);
    }

    let entry_idx = entries.len();
    let taffy_id = if child_taffy_ids.is_empty() {
        tree.new_leaf_with_context(node.style, entry_idx)
    } else {
        tree.new_with_children(node.style, &child_taffy_ids)
    }
    .unwrap_or_else(|_| {
        tree.new_leaf(Style::default())
            .expect("empty taffy leaf creation succeeds")
    });

    entries.push(Entry {
        taffy_id,
        paint: node.paint,
        kind: node.kind,
        children: child_indices,
        hit: node.hit,
        interaction: node.interaction,
    });
    entry_idx
}

fn measure_leaf(
    kind: &mut NodeKind<'_>,
    known: Size<Option<f32>>,
    avail: Size<AvailableSpace>,
    frame: &mut Frame<'_>,
) -> Size<f32> {
    let avail_w = match avail.width {
        AvailableSpace::Definite(w) => Some(w.max(0.0)),
        AvailableSpace::MinContent => Some(0.0),
        AvailableSpace::MaxContent => None,
    };

    match kind {
        NodeKind::Container => Size {
            width: known.width.unwrap_or(0.0),
            height: known.height.unwrap_or(0.0),
        },
        NodeKind::Text(spec) => {
            let line_h = spec.line_height.unwrap_or(spec.size + 7.0);
            let limit = known.width.or(avail_w);
            let (measured_w, line_count) = measure_text(frame, spec, limit);
            Size {
                width: known.width.unwrap_or(measured_w),
                height: known.height.unwrap_or(line_count as f32 * line_h),
            }
        }
        NodeKind::Custom { measure, .. } => {
            let (w, h) = measure(known.width, avail_w, frame);
            Size {
                width: known.width.unwrap_or(w),
                height: known.height.unwrap_or(h),
            }
        }
        NodeKind::TintedCustom { width, height, .. } => Size {
            width: known.width.unwrap_or(*width),
            height: known.height.unwrap_or(*height),
        },
    }
}

fn measure_text(
    frame: &mut Frame<'_>,
    spec: &TextSpec<'_>,
    width_limit: Option<f32>,
) -> (f32, usize) {
    let text = spec.content.as_ref();
    if text.is_empty() {
        return (0.0, 0);
    }
    let measure = |s: &str, frame: &mut Frame<'_>| -> f32 {
        if spec.faux == Faux::default() {
            frame.measure(spec.font, spec.size, s)
        } else {
            frame.measure_faux(spec.font, spec.faux, spec.size, s)
        }
    };

    if !spec.wrap || width_limit.is_none() {
        let mut widest = 0.0_f32;
        let mut count = 0usize;
        for line in text.split('\n') {
            widest = widest.max(measure(line, frame));
            count += 1;
        }
        // 向上取整避免浮点舍入导致绘制时右边缘裁掉 1 像素或误折行。
        return (widest.ceil(), count);
    }

    let max_w = width_limit.unwrap_or(f32::INFINITY);
    let mut widest = 0.0_f32;
    let mut count = 0usize;
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            count += 1;
            continue;
        }
        let wrapped = wrap_with_spec(frame, spec, paragraph, max_w);
        for line in wrapped {
            widest = widest.max(measure(line, frame));
            count += 1;
        }
    }
    (widest.ceil().min(max_w.ceil()), count)
}

fn wrap_with_spec<'t>(
    frame: &mut Frame<'_>,
    spec: &TextSpec<'_>,
    paragraph: &'t str,
    width: f32,
) -> Vec<&'t str> {
    let (font, faux, size) = (spec.font, spec.faux, spec.size);
    wrap_text(paragraph, width, |s| {
        if faux == Faux::default() {
            frame.measure(font, size, s)
        } else {
            frame.measure_faux(font, faux, size, s)
        }
    })
}

fn paint_text(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    spec: &TextSpec<'_>,
    rect: Rect,
    clip: Rect,
) {
    let text = spec.content.as_ref();
    if text.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let line_h = spec.line_height.unwrap_or(spec.size + 7.0);
    // 略微放宽 0.5 像素抵消浮点误差，避免单行测量后在绘制阶段意外折行。
    let wrap_w = rect.w + 0.5;
    let mut y = rect.y;

    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            y += line_h;
            continue;
        }
        let lines: Vec<&str> = if spec.wrap {
            wrap_with_spec(frame, spec, paragraph, wrap_w)
        } else {
            vec![paragraph]
        };
        for line in lines {
            let drawn: Cow<'_, str> =
                if !spec.wrap && spec.truncate && measure_line(frame, spec, line) > wrap_w {
                    truncate_end(line, rect.w.max(0.0), |s| measure_line(frame, spec, s))
                } else {
                    Cow::Borrowed(line)
                };
            let row = Rect::new(rect.x, y, rect.w, line_h);
            let x = match spec.align {
                TextAlign::Start => row.x,
                TextAlign::Center => {
                    let w = measure_line(frame, spec, drawn.as_ref());
                    (row.x + (row.w - w) / 2.0).round()
                }
                TextAlign::End => {
                    let w = measure_line(frame, spec, drawn.as_ref());
                    (row.right() - w).round()
                }
            };
            let baseline = basis.baseline(row, spec.size);
            if spec.faux == Faux::default() {
                frame.text(
                    spec.font,
                    spec.size,
                    x,
                    baseline,
                    drawn.as_ref(),
                    spec.color,
                    clip,
                );
            } else {
                frame.text_faux(
                    spec.font,
                    spec.faux,
                    spec.size,
                    x,
                    baseline,
                    drawn.as_ref(),
                    spec.color,
                    clip,
                );
            }
            y += line_h;
        }
    }
}

fn measure_line(frame: &mut Frame<'_>, spec: &TextSpec<'_>, line: &str) -> f32 {
    if spec.faux == Faux::default() {
        frame.measure(spec.font, spec.size, line)
    } else {
        frame.measure_faux(spec.font, spec.faux, spec.size, line)
    }
}
