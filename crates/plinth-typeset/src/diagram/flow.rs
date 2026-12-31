//! 流程图与分栏方框图（类图、实体关系图）的排布与连线绘制。

use plinth_markdown::mermaid::{Dir, Edge, Flow, Head, Line, Shape};
use plinth_render::{Color, Rect};

use super::super::math::polyline;
use super::super::{Cx, Item};
use super::compound;
use super::geom::{
    Point, arrow_head, bounds_shift, clip, cylinder_ry, dashed, draw_shape, outline, self_loop,
    shape_size, smooth,
};
use super::rank::{Plan, Route, layout};
use super::square::{Ports, square_routes};
use super::{Label, Look};

/// [`Cx::boxed`] 共用的字号、折行比例与配色参数。
#[derive(Clone, Copy)]
pub(super) struct BoxStyle {
    pub(super) size: f32,
    pub(super) wrap: f32,
    pub(super) look: Look,
}

/// 为过宽的横向流程图生成纵向（`TB`）候选：先只改顶层方向，若存在横向子图再把子图也转为纵向。
pub(super) fn vertical_flow_candidates(flow: &Flow) -> Vec<Flow> {
    let mut out = Vec::new();
    let top_horizontal = matches!(flow.dir, Dir::Right | Dir::Left);
    if top_horizontal {
        let mut top = flow.clone();
        top.dir = Dir::Down;
        out.push(top);
    }
    if flow
        .groups
        .iter()
        .any(|g| matches!(g.dir, Some(Dir::Right | Dir::Left)))
    {
        let mut all = flow.clone();
        if top_horizontal {
            all.dir = Dir::Down;
        }
        for group in &mut all.groups {
            if matches!(group.dir, Some(Dir::Right | Dir::Left)) {
                group.dir = Some(Dir::Down);
            }
        }
        out.push(all);
    }
    out
}

impl Cx<'_, '_> {
    /// 在 `(cx, cy)` 写连线上的文字 `label`，文字下面垫一块不透明的底色 `bg`：遮住从文字下方
    /// 穿过的连线，底色左右各比文字宽出一段，连线在文字两侧断开。
    pub(super) fn edge_label(
        &mut self,
        label: &Label,
        (cx, cy): (f32, f32),
        s: f32,
        bg: Color,
        out: &mut Vec<Item>,
    ) {
        let (px, py) = (s * 0.3, s * 0.1);
        out.push(Item::Fill {
            rect: Rect::new(
                cx - label.w / 2.0 - px,
                cy - label.h / 2.0 - py,
                label.w + px * 2.0,
                label.h + py * 2.0,
            ),
            color: bg,
            radius: 2.0,
        });
        self.put_label(label, cx, cy, out);
    }

    /// 写出连线上的文字，`placed` 是（连线序号，文字中心，底色）；重叠的文字沿与流向垂直的方向
    /// 错开，不超出图的宽高 `size`。
    fn edge_labels(
        &mut self,
        labels: &[Label],
        mut placed: Vec<(usize, (f32, f32), Color)>,
        dir: Dir,
        size: (f32, f32),
        s: f32,
        out: &mut Vec<Item>,
    ) {
        let (px, py) = (s * 0.3, s * 0.1);
        let gap = s * 0.2;
        let half = |k: usize| (labels[k].w / 2.0 + px, labels[k].h / 2.0 + py);
        let across = matches!(dir, Dir::Down | Dir::Up);
        for i in 1..placed.len() {
            // 与之前的文字重叠时向远离的一侧移动，最多重复 `placed.len()` 轮。
            for _ in 0..placed.len() {
                let (k, (x, y), _) = placed[i];
                let (hw, hh) = half(k);
                let hit = placed[..i].iter().find_map(|&(j, (ox, oy), _)| {
                    let (ow, oh) = half(j);
                    let (dx, dy) = (x - ox, y - oy);
                    let overlap = (hw + ow + gap - dx.abs(), hh + oh + gap - dy.abs());
                    (overlap.0 > 0.0 && overlap.1 > 0.0).then_some((dx, dy, overlap))
                });
                let Some((dx, dy, (ox, oy))) = hit else {
                    break;
                };
                let at = &mut placed[i].1;
                if across {
                    let side = if dx < 0.0 { -1.0 } else { 1.0 };
                    at.0 = (at.0 + side * ox).clamp(hw, (size.0 - hw).max(hw));
                } else {
                    let side = if dy < 0.0 { -1.0 } else { 1.0 };
                    at.1 = (at.1 + side * oy).clamp(hh, (size.1 - hh).max(hh));
                }
            }
        }
        for (k, at, bg) in placed {
            self.edge_label(&labels[k], at, s, bg, out);
        }
    }

    /// 在子图框的左上角写标题 `titles`；`boxes`、`order` 同 [`group_frames`] 的返回值。
    fn group_titles(
        &mut self,
        boxes: &[Option<Rect>],
        order: &[usize],
        titles: &[Label],
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) {
        for &g in order {
            let (Some(rect), title) = (boxes[g], &titles[g]) else {
                continue;
            };
            if title.w > 0.0 {
                // 标题放在框的左上角：连线多从框边的中部进出，放在角上可避免与箭头重叠；
                // 框的宽度不足以容纳标题和两侧边距时居中。
                let inset = s * 0.6;
                let cx = if title.w + inset * 2.0 <= rect.w {
                    rect.x + inset + title.w / 2.0
                } else {
                    rect.x + rect.w / 2.0
                };
                let cy = rect.y + s * 0.2 + title.h / 2.0;
                out.push(Item::Fill {
                    rect: Rect::new(
                        cx - title.w / 2.0 - s * 0.2,
                        cy - title.h / 2.0,
                        title.w + s * 0.4,
                        title.h,
                    ),
                    color: look.group_fill,
                    radius: 2.0,
                });
                self.put_label(title, cx, cy, out);
            }
        }
    }

    /// 类图、实体关系图共用的排布：按分层布局排开宽高为 `sizes` 的方框，画出分组的框、连线和
    /// 连线文字，返回各方框的位置和图的宽高（逻辑像素）。
    ///
    /// `flow` 只用到连线的起止、文字和分组，节点的形状均按矩形处理；连线本身由 `draw` 画，参数
    /// 为连线的序号和平滑后经过的点。方框由调用方在之后画出，盖住连线的端点。
    pub(super) fn boxed(
        &mut self,
        flow: &Flow,
        sizes: &[(f32, f32)],
        style: BoxStyle,
        out: &mut Vec<Item>,
        mut draw: impl FnMut(&mut Self, usize, &[(f32, f32)], &mut Vec<Item>),
    ) -> (Vec<Rect>, f32, f32) {
        let BoxStyle {
            size: s,
            wrap,
            look,
        } = style;
        let edge_labels: Vec<Label> = flow
            .edges
            .iter()
            .map(|e| self.label(&e.label, s * 0.85, look.soft_text, s * 10.0 * wrap.max(0.8)))
            .collect();
        let titles: Vec<Label> = flow
            .groups
            .iter()
            .map(|g| self.label(&g.title, s * 0.85, look.title, s * 16.0))
            .collect();
        let heights: Vec<f32> = titles.iter().map(|t| t.h).collect();
        // 横线段排不开的空隙加高后重新布局一次：各点的横坐标不变，轨道的分配也不变。
        let mut plan = layout(flow, sizes, &edge_labels, &heights, s, flow.dir, &[]);
        let (mut squared, room) = square_routes(&plan, flow, sizes, s, Ports::Spread(&[]));
        if room.iter().any(|&more| more > 0.5) {
            plan = layout(flow, sizes, &edge_labels, &heights, s, flow.dir, &room);
            squared = square_routes(&plan, flow, sizes, s, Ports::Spread(&[])).0;
        }
        let rects: Vec<Rect> = plan
            .centers
            .iter()
            .zip(sizes)
            .map(|(&c, &(w, h))| {
                let (cx, cy) = plan.place(c, flow.dir);
                Rect::new(cx - w / 2.0, cy - h / 2.0, w, h)
            })
            .collect();
        let (boxes, outer_first) = group_frames(&plan, flow.dir, look, out);
        let (w, h) = if matches!(flow.dir, Dir::Down | Dir::Up) {
            (plan.cross, plan.along)
        } else {
            (plan.along, plan.cross)
        };
        let mut labels = Vec::new();
        for (k, edge) in flow.edges.iter().enumerate() {
            let Some(route) = plan.routes[k].as_ref() else {
                continue;
            };
            let ends = [edge.from, edge.to].map(|i| (Shape::Rect, rects[i]));
            let (points, label_at) = match &squared[k] {
                Some(squared) => squared.clone(),
                None => curve(&plan, route, flow.dir, ends, edge.from == edge.to, s),
            };
            if points.len() < 2 {
                continue;
            }
            draw(self, k, &points, out);
            if !edge.label.is_empty() {
                let at = label_at.unwrap_or(points[points.len() / 2]);
                labels.push((k, at, look.behind(route)));
            }
        }
        self.edge_labels(&edge_labels, labels, flow.dir, (w, h), s, out);
        self.group_titles(&boxes, &outer_first, &titles, s, look, out);
        (rects, w, h)
    }

    /// 排版流程图，返回宽高（逻辑像素）；`wrap` 为文字折行宽度相对默认宽度的比例（见
    /// `NARROW_WRAP`）。
    pub(super) fn flow_layer(
        &mut self,
        f: &Flow,
        s: f32,
        wrap: f32,
        look: Look,
        out: &mut Vec<Item>,
        mut layer: compound::Layer<'_>,
    ) -> (f32, f32) {
        let vertical = matches!(f.dir, Dir::Down | Dir::Up);
        let node_looks: Vec<Look> = f.nodes.iter().map(|n| look.node_look(n.style)).collect();
        let labels: Vec<Label> = f
            .nodes
            .iter()
            .zip(&node_looks)
            .map(|(n, nl)| {
                let max = s * 14.0 * wrap;
                let label = self.label(&n.label, s, nl.text, max);
                if label.h > s * 1.5
                    && label.h < s * 3.1
                    && !n.label.contains('\n')
                    && short_cjk_tail(&label)
                {
                    // Rebalance within the current cap. Widening one node can shrink the entire chart.
                    let balanced = self.label(&n.label, s, nl.text, max * 0.7);
                    if balanced.h <= label.h && !short_cjk_tail(&balanced) {
                        return balanced;
                    }
                }
                label
            })
            .collect();
        let mut sizes: Vec<(f32, f32)> = f
            .nodes
            .iter()
            .zip(&labels)
            .map(|(n, l)| shape_size(n.shape, l.w, l.h, s, vertical))
            .collect();
        for (&i, child) in &layer.children {
            sizes[i] = child.size;
        }
        let edge_labels: Vec<Label> = f
            .edges
            .iter()
            .map(|e| self.label(&e.label, s * 0.85, look.soft_text, s * 10.0 * wrap.max(0.8)))
            .collect();
        let titles: Vec<Label> = f
            .groups
            .iter()
            .map(|g| self.label(&g.title, s * 0.85, look.title, s * 16.0))
            .collect();
        let heights: Vec<f32> = titles.iter().map(|t| t.h).collect();
        let mut plan = layout(f, &sizes, &edge_labels, &heights, s, f.dir, &[]);
        let offsets;
        let ports = if layer.children.is_empty() {
            Ports::Flow
        } else {
            offsets = layer.ports(f, &plan, s);
            Ports::Spread(&offsets)
        };
        let (mut squared, mut room) = square_routes(&plan, f, &sizes, s, ports);
        let blocked = blocked_bands(&plan, f);
        // 横向图再加层距会挤占正文栏宽，触发全图缩字。
        let flat_vertical = vertical && f.groups.is_empty() && layer.children.is_empty();
        if flat_vertical {
            curve_room(&plan, &blocked, s, &mut room);
        }
        if room.iter().any(|&more| more > 0.5) {
            if flat_vertical {
                expand_bands(&mut plan, &room);
            } else {
                plan = layout(f, &sizes, &edge_labels, &heights, s, f.dir, &room);
            }
            squared = square_routes(&plan, f, &sizes, s, ports).0;
        }
        let place = |p: (f32, f32)| plan.place(p, f.dir);
        let (w, h) = if vertical {
            (plan.cross, plan.along)
        } else {
            (plan.along, plan.cross)
        };
        let mut rects: Vec<_> = (0..f.nodes.len())
            .map(|i| {
                let (cx, cy) = place(plan.centers[i]);
                let (nw, nh) = sizes[i];
                Rect::new(cx - nw / 2.0, cy - nh / 2.0, nw, nh)
            })
            .collect();

        // 子图的框，外面的先画；标题等连线画完再写，不被线压住。
        let (boxes, outer_first) = group_frames(&plan, f.dir, look, out);
        layer.place(|i| rects[i], out);
        let mut placed = Vec::new();
        for (k, edge) in f.edges.iter().enumerate() {
            let Some(route) = plan.routes[k].as_ref() else {
                continue;
            };
            let ends = [edge.from, edge.to].map(|i| (f.nodes[i].shape, rects[i]));
            let (mut points, label_at) = match &squared[k] {
                Some(squared) => squared.clone(),
                None => curve(&plan, route, f.dir, ends, edge.from == edge.to, s),
            };
            if layer.children.is_empty() && (f.groups.is_empty() || route.group.is_some()) {
                curved_branch(&plan, route, f.dir, &mut points, s, &blocked);
            }
            layer.connect(k, f, &mut rects, &mut points, route.points.len() == 3, s);
            self.edge(edge, &points, s, look, out);
            if !edge.label.is_empty() {
                let at = label_at.unwrap_or(points[points.len() / 2]);
                placed.push((k, at, look.behind(route)));
            }
        }
        self.edge_labels(&edge_labels, placed, f.dir, (w, h), s, out);
        self.group_titles(&boxes, &outer_first, &titles, s, look, out);

        // 节点画在连线上面。
        for (i, node) in f.nodes.iter().enumerate() {
            if layer.children.contains_key(&i) {
                continue;
            }
            let r = rects[i];
            draw_shape(node.shape, r, node_looks[i], out);
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let dy = if node.shape == Shape::Cylinder {
                cylinder_ry(r.w) / 2.0
            } else {
                0.0
            };
            self.put_label(&labels[i], cx, cy + dy, out);
        }
        let (w, h, dx, dy) = bounds_shift(out, w, h);
        layer.finish(|i| rects[i], dx, dy);
        (w, h)
    }

    /// 画一条连线 `points`（已经平滑过）和两头的线头。
    pub(super) fn edge(
        &mut self,
        edge: &Edge,
        points: &[(f32, f32)],
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) {
        let mut look = look;
        if let Some(rgb) = edge.style.stroke {
            look.line = look.stroke_color(rgb);
        }
        if let Some(width) = edge.style.stroke_width {
            look.edge_width = width;
            look.edge_thick = width;
        }
        Self::draw_edge(edge.line, [edge.tail, edge.head], points, s, look, out);
    }

    pub(super) fn draw_edge(
        line: Line,
        heads: [Head; 2],
        points: &[(f32, f32)],
        s: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) {
        if line == Line::Hidden || points.len() < 2 {
            return;
        }
        let width = match line {
            Line::Thick => look.edge_thick,
            _ => look.edge_width,
        };
        let mut points = points.to_vec();
        let len = s * 0.6;
        for (head, at_end) in [(heads[1], true), (heads[0], false)] {
            if head == Head::None {
                continue;
            }
            let n = points.len();
            let (tip, from) = if at_end {
                (points[n - 1], points[n - 2])
            } else {
                (points[0], points[1])
            };
            let base = arrow_head(head, tip, from, len, look.line, out);
            if at_end {
                points[n - 1] = base;
            } else {
                points[0] = base;
            }
        }
        let strokes = if line == Line::Dotted {
            dashed(&points, s * 0.25, s * 0.25)
        } else {
            polyline(&points)
        };
        if !strokes.is_empty() {
            out.push(Item::path(strokes, width, look.line));
        }
    }
}

pub(super) fn group_frame(rect: Rect, look: Look, out: &mut Vec<Item>) {
    out.push(Item::Fill {
        rect,
        color: look.group_fill,
        radius: look.group_radius,
    });
    out.push(Item::path(
        outline(rect, look.group_radius),
        1.0,
        look.group_border,
    ));
}

/// 画分层布局中各子图的框（填色和边框），外面的先画。
///
/// 返回各框的位置（框内没有节点时为 `None`，与 [`Plan::boxes`] 一一对应）和由外到内的顺序。
fn group_frames(
    plan: &Plan,
    dir: Dir,
    look: Look,
    out: &mut Vec<Item>,
) -> (Vec<Option<Rect>>, Vec<usize>) {
    let boxes: Vec<Option<Rect>> = plan
        .boxes
        .iter()
        .map(|b| {
            (b[0] <= b[2]).then(|| {
                let (x0, y0) = plan.place((b[0], b[1]), dir);
                let (x1, y1) = plan.place((b[2], b[3]), dir);
                Rect::new(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
            })
        })
        .collect();
    let mut outer_first: Vec<usize> = (0..boxes.len()).collect();
    outer_first.sort_by(|&a, &b| {
        let area = |g: usize| boxes[g].map_or(0.0, |r| r.w * r.h);
        area(b).total_cmp(&area(a))
    });
    for &g in &outer_first {
        let Some(rect) = boxes[g] else { continue };
        group_frame(rect, look, out);
    }
    (boxes, outer_first)
}

/// 把布局排好的一条连线换成屏幕上的平滑曲线，返回曲线经过的点和连线文字的中心（布局没有为
/// 文字留位置时为 `None`）。
///
/// `ends` 是起点、终点节点的形状和位置，曲线两端裁到形状的边缘；`to_self` 为真时画成从节点
/// 右侧绕出又绕回的环。
fn curve(
    plan: &Plan,
    route: &Route,
    dir: Dir,
    ends: [(Shape, Rect); 2],
    to_self: bool,
    s: f32,
) -> (Vec<Point>, Option<Point>) {
    let mut points: Vec<(f32, f32)> = route.points.iter().map(|&p| plan.place(p, dir)).collect();
    if to_self {
        points = self_loop(ends[0].1, s);
    } else if points.len() >= 2 {
        let n = points.len();
        points[0] = clip(ends[0].0, ends[0].1, points[1]);
        points[n - 1] = clip(ends[1].0, ends[1].1, points[n - 2]);
    }
    // 布局为连线文字预留了位置，曲线必须经过该点：在该点分成两段分别平滑，两段的接缝被文字的
    // 底色遮住。
    let label_at = route.label.map(|p| plan.place(p, dir));
    let split = label_at.and_then(|p| {
        let near = |q: &(f32, f32)| (q.0 - p.0).abs() < 0.01 && (q.1 - p.1).abs() < 0.01;
        (1..points.len().saturating_sub(1)).find(|&i| near(&points[i]))
    });
    let points = match split {
        Some(i) => {
            let mut curve = smooth(&points[..=i]);
            curve.extend(smooth(&points[i..]).into_iter().skip(1));
            curve
        }
        None => smooth(&points),
    };
    (points, label_at)
}

/// 每个奇数层对应上下两个实层之间的通道。长边、回边沿用原走线，
/// 只禁用它们穿过的通道。嵌套子图仍需按边框绕行。
fn blocked_bands(plan: &Plan, flow: &Flow) -> Vec<bool> {
    let mut grouped = std::collections::HashSet::new();
    let nested = flow
        .groups
        .iter()
        .flat_map(|g| &g.members)
        .any(|&node| !grouped.insert(node));
    let mut blocked = vec![nested; plan.rows.len()];
    let row = |node: usize| {
        plan.rows
            .partition_point(|r| r.center < plan.centers[node].1)
    };
    for (edge, route) in flow.edges.iter().zip(&plan.routes) {
        let (a, b) = (row(edge.from), row(edge.to));
        if a == b {
            for i in [a.saturating_sub(1), a + 1] {
                if let Some(slot) = blocked.get_mut(i) {
                    *slot = true;
                }
            }
        } else if b != a + 2
            || (!flow.groups.is_empty()
                && (route.as_ref().is_none_or(|r| r.group.is_none()) || !edge.label.is_empty()))
        {
            blocked[a.min(b)..a.max(b)].fill(true);
        }
    }
    blocked
}

/// 没有子图边框时，增加层距只涉及纵坐标，沿用已经排好的节点和接点。
fn expand_bands(plan: &mut Plan, room: &[f32]) {
    debug_assert!(plan.boxes.is_empty());
    let mut total = 0.;
    let shifts: Vec<_> = room
        .iter()
        .map(|&gap| {
            let shift = total;
            total += gap;
            shift
        })
        .collect();
    let shift = |p: &mut Point| {
        let row = plan.rows.partition_point(|row| row.center < p.1);
        p.1 += shifts[row];
    };
    plan.centers.iter_mut().for_each(shift);
    for route in plan.routes.iter_mut().flatten() {
        route
            .points
            .iter_mut()
            .chain(&mut route.label)
            .for_each(shift);
    }
    for (row, by) in plan.rows.iter_mut().zip(shifts) {
        row.top += by;
        row.center += by;
        row.bottom += by;
    }
    plan.along += total;
}

/// 以字号为单位限定增量。按起点、终点依次排序，扫描终点倒序即可
/// 识别交叉，不必两两比较。共用起点的扇出不算交叉。
fn curve_room(plan: &Plan, blocked: &[bool], s: f32, room: &mut [f32]) {
    let mut spans = Vec::new();
    for route in plan.routes.iter().flatten() {
        let [a, mid, b] = route.points.as_slice() else {
            continue;
        };
        if a.1 >= b.1 {
            continue;
        }
        let r = plan.rows.partition_point(|row| row.center < mid.1);
        if blocked[r] {
            continue;
        }
        let row = plan.rows[r];
        if row.bottom > row.top {
            // 短线保留原间距，横移较远时把两段转弯各加宽至多一个字号。
            for (gap, x) in [(r - 1, a.0), (r, b.0)] {
                let extra = ((mid.0 - x).abs() * 0.25 - s * 0.35).clamp(0., s);
                room[gap] = room[gap].max(extra);
            }
        }
        spans.push((r, a.0, b.0));
    }
    spans.sort_unstable_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.total_cmp(&b.1))
            .then_with(|| a.2.total_cmp(&b.2))
    });
    for band in spans.chunk_by(|a, b| a.0 == b.0) {
        let mut right = f32::NEG_INFINITY;
        let mut reversed = 0;
        for &(_, _, x) in band {
            if x < right {
                reversed += 1;
            }
            right = right.max(x);
        }
        let r = band[0].0;
        let extra = s * 0.45 * reversed.min(3) as f32;
        for gap in &mut room[r - 1..=r] {
            *gap = gap.max(extra);
        }
    }
}

/// 同一空隙共用插值参数，保留两端的直线给箭头。有标签时所有边都
/// 竖直穿过各自的虚点，再从文字另一侧转弯。
fn curved_branch(
    plan: &Plan,
    route: &Route,
    dir: Dir,
    points: &mut Vec<Point>,
    s: f32,
    blocked: &[bool],
) {
    let [start, mid, end] = route.points.as_slice() else {
        return;
    };
    let row = plan.rows.partition_point(|r| r.center < start.1);
    let Some([upper, middle, lower]) = plan.rows.get(row..row + 3) else {
        return;
    };
    if blocked[row + 1] || end.1 <= start.1 {
        return;
    }
    let along = |p: Point| match dir {
        Dir::Down => p,
        Dir::Up => (p.0, plan.along - p.1),
        Dir::Right => (p.1, p.0),
        Dir::Left => (p.1, plan.along - p.0),
    };
    let [first, .., last] = points.as_slice() else {
        return;
    };
    let (a, b) = (along(*first), along(*last));
    let top = upper.bottom + upper.clear.1 + s * 0.65;
    let bottom = lower.top - lower.clear.0 - s * 0.65;
    let labeled = middle.bottom > middle.top;
    let tight = if labeled {
        (middle.top - top).min(bottom - middle.bottom) < s * 0.5
    } else {
        bottom - top < s * 0.5 || (a.0 - b.0).abs() < 1.5
    };
    if tight || a.1 + s * 0.6 > top || b.1 - s * 0.6 < bottom {
        return;
    }
    let last = *last;
    points.truncate(1);
    let mut bend = |(x0, y0): Point, (x1, y1): Point| {
        let steps = if x0 == x1 { 1 } else { 16 };
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = x0 + (x1 - x0) * t * t * (3. - 2. * t);
            let y = y0 + (y1 - y0) * t;
            points.push(plan.place((x, y), dir));
        }
    };
    if labeled {
        bend((a.0, top), (mid.0, middle.top));
        bend((mid.0, middle.bottom), (b.0, bottom));
    } else {
        bend((a.0, top), (b.0, bottom));
    }
    points.push(last);
}

fn short_cjk_tail(label: &Label) -> bool {
    let mut last = None;
    let mut count = 0;
    let mut cjk = false;
    for item in label.piece.items.iter().rev() {
        if let Item::Text { baseline, text, .. } = item {
            if last.is_some_and(|y: f32| (y - baseline).abs() > 0.5) {
                break;
            }
            last = Some(*baseline);
            for ch in text.chars().filter(|ch| !ch.is_whitespace()) {
                count += 1;
                if count > 2 {
                    return false;
                }
                cjk |= plinth_markdown::is_cjk(ch);
            }
        }
    }
    cjk
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_markdown::mermaid::{self, Diagram};

    #[test]
    fn mermaid_branch_keeps_tips_and_straight_leads() {
        for dir in ["TB", "BT", "LR", "RL"] {
            let Some(Diagram::Flow(flow)) =
                mermaid::parse(&format!("flowchart {dir}\n A --> B & C"))
            else {
                panic!()
            };
            let sizes = [(80., 40.); 3];
            let plan = layout(&flow, &sizes, &[], &[], 14., flow.dir, &[]);
            let (routes, _) = square_routes(&plan, &flow, &sizes, 14., Ports::Flow);
            let mut line = routes[0].as_ref().unwrap().0.clone();
            let tips = (line[0], *line.last().unwrap());
            curved_branch(
                &plan,
                plan.routes[0].as_ref().unwrap(),
                flow.dir,
                &mut line,
                14.,
                &blocked_bands(&plan, &flow),
            );
            assert_eq!(tips, (line[0], *line.last().unwrap()));
            let across = |p: Point| if matches!(dir, "TB" | "BT") { p.0 } else { p.1 };
            assert_eq!(across(line[1]), across(tips.0));
            assert_eq!(across(line[line.len() - 2]), across(tips.1));
            assert!(
                line.windows(2)
                    .filter(|w| (w[0].0 - w[1].0).abs() > 0.01 && (w[0].1 - w[1].1).abs() > 0.01)
                    .count()
                    >= 10
            );
        }
    }

    #[test]
    fn mermaid_balances_a_short_final_line_without_losing_text() {
        let text = "春夏秋冬春夏秋冬春夏秋冬春夏秋";
        let doc = format!("```mermaid\nflowchart TD\n A[{text}]\n```");
        let laid = crate::tests::lay(&doc, 750.);
        let mut rows: Vec<(f32, String)> = Vec::new();
        for item in &laid[0].0.items {
            if let Item::Text { baseline, text, .. } = item {
                if rows.last().is_none_or(|(y, _)| (y - baseline).abs() > 0.5) {
                    rows.push((*baseline, String::new()));
                }
                rows.last_mut().unwrap().1.push_str(text);
            }
        }
        assert_eq!(
            rows.iter()
                .map(|(_, line)| line.as_str())
                .collect::<String>(),
            text
        );
        assert!(rows.iter().all(|(_, line)| line.chars().count() > 2));
    }

    #[test]
    fn mermaid_curves_follow_separate_label_slots_in_each_direction() {
        for dir in [Dir::Down, Dir::Up, Dir::Right, Dir::Left] {
            let Some(Diagram::Flow(flow)) = mermaid::parse("flowchart TB\nA --> B & C") else {
                panic!()
            };
            let sizes = [(80., 40.); 3];
            let mut plan = layout(&flow, &sizes, &[], &[], 14., dir, &[16., 16.]);
            // 固定标签区高度，单独检验路径，不依赖字体测量。
            plan.rows[1].top -= 8.;
            plan.rows[1].bottom += 8.;
            let mid = plan.rows[1];
            let blocked = blocked_bands(&plan, &flow);
            for (i, route) in plan.routes.iter().flatten().enumerate() {
                let x = route.points[1].0;
                let other = plan.routes[1 - i].as_ref().unwrap().points[1].0;
                assert!((x - other).abs() > 1.);
                let start = plan.place((route.points[0].0, plan.rows[0].bottom), dir);
                let tip = plan.place((route.points[2].0, plan.rows[2].top), dir);
                let mut path = vec![start, tip];
                curved_branch(&plan, route, dir, &mut path, 14., &blocked);
                assert!(path.windows(2).any(|p| p
                    == [
                        plan.place((x, mid.top), dir),
                        plan.place((x, mid.bottom), dir)
                    ]));
                assert_eq!((path[0], *path.last().unwrap()), (start, tip));
                let mut fallback = vec![start, tip];
                curved_branch(&plan, route, dir, &mut fallback, 100., &blocked);
                assert_eq!(fallback, [start, tip]);
            }
        }
    }

    #[test]
    fn mermaid_long_edge_only_blocks_the_bands_it_traverses() {
        let Some(Diagram::Flow(flow)) =
            mermaid::parse("flowchart TB\nA --> B --> C --> D --> E\nB --> D")
        else {
            panic!()
        };
        let plan = layout(&flow, &[(80., 40.); 5], &[], &[], 14., flow.dir, &[]);
        let blocked = blocked_bands(&plan, &flow);
        assert_eq!(
            [blocked[1], blocked[3], blocked[5], blocked[7]],
            [false, true, true, false]
        );
    }

    #[test]
    fn mermaid_extra_room_is_local_and_bounded() {
        let Some(Diagram::Flow(flow)) =
            mermaid::parse("flowchart TB\nA --> B & C\nB --> D\nC --> D")
        else {
            panic!()
        };
        let mut plan = layout(&flow, &[(80., 40.); 4], &[], &[], 14., flow.dir, &[]);
        let mut room = vec![0.; plan.rows.len()];
        let mut blocked = blocked_bands(&plan, &flow);
        curve_room(&plan, &blocked, 14., &mut room);
        assert!(room.iter().all(|&v| v == 0.));
        plan.rows[1].top -= 8.;
        plan.rows[1].bottom += 8.;
        plan.routes[0].as_mut().unwrap().points[1].0 += 500.;
        curve_room(&plan, &blocked, 14., &mut room);
        assert_eq!(&room[..4], &[14., 14., 0., 0.]);
        blocked[1] = true;
        room.fill(0.);
        curve_room(&plan, &blocked, 14., &mut room);
        assert!(room.iter().all(|&v| v == 0.));
    }

    #[test]
    fn mermaid_crossing_leaves_existing_lane_room_intact() {
        let Some(Diagram::Flow(flow)) = mermaid::parse("flowchart TB\nA --> C & D\nB --> C & D")
        else {
            panic!()
        };
        let plan = layout(&flow, &[(80., 40.); 4], &[], &[], 14., flow.dir, &[]);
        let mut room = vec![0.; plan.rows.len()];
        room[0] = 50.;
        curve_room(&plan, &blocked_bands(&plan, &flow), 14., &mut room);
        assert_eq!(room[0], 50.);
        assert!(room[1] > 0.);
    }

    #[test]
    fn mermaid_expanding_bands_matches_full_layout() {
        let Some(Diagram::Flow(flow)) =
            mermaid::parse("flowchart BT\nA --> B --> C\nA --> C\nC --> A")
        else {
            panic!()
        };
        let sizes = [(80., 40.); 3];
        let mut plan = layout(&flow, &sizes, &[], &[], 14., flow.dir, &[]);
        let mut room = vec![0.; plan.rows.len()];
        room[0] = 9.;
        room[1] = 6.;
        expand_bands(&mut plan, &room);
        let full = layout(&flow, &sizes, &[], &[], 14., flow.dir, &room);
        assert!((full.along - plan.along).abs() < 0.001);
        let check = |a: &Point, b: &Point| assert!(a.0 == b.0 && (a.1 - b.1).abs() < 0.001);
        for (a, b) in plan.centers.iter().zip(&full.centers) {
            check(a, b);
        }
        for (a, b) in plan
            .routes
            .iter()
            .flatten()
            .zip(full.routes.iter().flatten())
        {
            for (p, q) in a
                .points
                .iter()
                .chain(&a.label)
                .zip(b.points.iter().chain(&b.label))
            {
                check(p, q);
            }
        }
    }
}
