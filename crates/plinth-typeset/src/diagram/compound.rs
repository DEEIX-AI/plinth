//! 有独立方向或被连线引用的子图由内向外排。外图只为整个框分配一次空间，
//! 保留各成员的局部坐标，让指向成员的连线仍能穿过框抵达真实节点。
use plinth_markdown::mermaid::{Dir, Edge, Flow, Shape};

use super::rank::Plan;
use super::{Cx, Item, Look, Point, Rect, clip, outline};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Frame {
    pub size: (f32, f32),
    items: Vec<Item>,
    members: BTreeMap<usize, (Shape, Rect)>,
}

impl Frame {
    fn shift(&mut self, dx: f32, dy: f32) {
        for (_, r) in self.members.values_mut() {
            r.x += dx;
            r.y += dy;
        }
        for item in &mut self.items {
            *item = item.moved(dx, dy, 0);
        }
    }
}

/// 将横向图的行列对调，统一在框内以 x 选轨、以 y 判断前后。
fn axes(r: Rect, vertical: bool) -> Rect {
    if vertical {
        r
    } else {
        Rect::new(r.y, r.x, r.h, r.w)
    }
}

/// [`Frame::lane`] 的行进方向与选边标志。
#[derive(Clone, Copy)]
struct LaneDir {
    vertical: bool,
    high: bool,
}

impl Frame {
    /// 从外框到成员边缘寻找离期望接点最近的空列。正面被挡住时从侧边接入。
    fn lane(&self, r: Rect, dir: LaneDir, (wanted, next): Point, used: &[f32], s: f32) -> f32 {
        let width = if dir.vertical {
            self.size.0
        } else {
            self.size.1
        };
        let margin = s * 0.45;
        let mut blocked = Vec::new();
        let (mut left, mut right) = (margin, width - margin);
        let cx = r.x + r.w / 2.;
        let cy = r.y + r.h / 2.;
        let mut avoid = |obstacle: Rect| {
            let o = axes(obstacle, dir.vertical);
            // 从侧边接入时，转弯后不能穿过与目标并排的节点。
            if o.y <= cy && cy <= o.bottom() {
                if o.right() <= r.x {
                    left = left.max(o.right() + margin);
                } else if o.x >= r.right() {
                    right = right.min(o.x - margin);
                }
            }
            // 线可穿过包含成员的外框。成员内部的文字和图形也不会挡住入边。
            let ahead = if dir.high {
                o.bottom() > r.bottom()
            } else {
                o.y < r.y
            };
            if ahead && !o.contains(cx, cy) {
                blocked.push((o.x - margin, o.right() + margin));
            }
        };
        for &(_, rect) in self.members.values() {
            avoid(rect);
        }
        for item in &self.items {
            match item {
                Item::Fill { rect, .. } | Item::Polygon { rect, .. } => avoid(*rect),
                Item::Text { .. } => {
                    let (x, right) = item.span_x();
                    let (y, bottom) = item.span_y();
                    avoid(Rect::new(x, y, right - x, bottom - y));
                }
                _ => {}
            }
        }
        let pitch = s * 0.85;
        blocked.extend(used.iter().map(|&x| (x - pitch, x + pitch)));
        // 角附近既不适合落箭头，也不够在侧面转弯。
        blocked.push((r.x - s * 0.8, r.x + margin));
        blocked.push((r.right() - margin, r.right() + s * 0.8));
        blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
        // 两侧绕行距离相近时选靠近外部折线的一侧，减少交叉。
        let cost = |x: f32| (x - wanted).abs() + (x - next).abs() * 0.1;
        let mut best = None;
        for (start, next) in blocked.into_iter().chain([(right, width)]) {
            let end = start.min(right);
            if left <= end {
                let x = wanted.clamp(left, end);
                if best.is_none_or(|b: f32| cost(x) < cost(b)) {
                    best = Some(x);
                }
            }
            left = left.max(next);
        }
        best.unwrap_or(wanted)
    }
}

#[derive(Default)]
pub(super) struct Layer<'a> {
    pub children: BTreeMap<usize, Frame>,
    ends: Vec<[usize; 2]>,
    nodes: Vec<(usize, Shape)>,
    members: Option<&'a mut BTreeMap<usize, (Shape, Rect)>>,
}

impl Layer<'_> {
    pub fn place(&mut self, rect: impl Fn(usize) -> Rect, out: &mut Vec<Item>) {
        for (&i, child) in &mut self.children {
            let r = rect(i);
            child.shift(r.x, r.y);
            out.append(&mut child.items);
        }
    }

    pub fn finish(self, rect: impl Fn(usize) -> Rect, dx: f32, dy: f32) {
        let Some(members) = self.members else { return };
        for (i, (id, shape)) in self.nodes.into_iter().enumerate() {
            members.insert(id, (shape, rect(i)));
        }
        for child in self.children.into_values() {
            members.extend(child.members);
        }
        for (_, r) in members.values_mut() {
            r.x += dx;
            r.y += dy;
        }
    }

    /// 先给框内的真实端点选列，外层才能把折线和标签排到对应的轨道上。
    /// 第二次布局只加大层间距，不改变框内的坐标和接点顺序。
    pub fn ports(&self, f: &Flow, plan: &Plan, s: f32) -> Vec<[Option<f32>; 2]> {
        let vertical = matches!(f.dir, Dir::Up | Dir::Down);
        let mut sides = BTreeMap::<_, Vec<_>>::new();
        for (k, edge) in f.edges.iter().enumerate() {
            let Some(route) = &plan.routes[k] else {
                continue;
            };
            let n = route.points.len();
            if n < 2 {
                continue;
            }
            for (end, i) in [edge.from, edge.to].into_iter().enumerate() {
                if !self.children.contains_key(&i) {
                    continue;
                }
                let next = route.points[if end == 0 { 1 } else { n - 2 }];
                let high = (next.1 > plan.centers[i].1) ^ matches!(f.dir, Dir::Up | Dir::Left);
                sides
                    .entry((i, high, self.ends[k][end]))
                    .or_default()
                    .push((k, end, next.0));
            }
        }

        let mut ports = vec![[None; 2]; f.edges.len()];
        let mut used = BTreeMap::<_, Vec<f32>>::new();
        for ((i, high, id), mut ends) in sides {
            let child = &self.children[&i];
            let outer = Rect::new(0., 0., child.size.0, child.size.1);
            let r = child.members.get(&id).map_or(outer, |&(_, r)| r);
            let r = axes(r, vertical);
            let width = axes(outer, vertical).w;
            let lanes = used.entry((i, high)).or_default();
            ends.sort_by(|a, b| a.2.total_cmp(&b.2));
            for (j, &(k, end, next)) in ends.iter().enumerate() {
                let wanted = r.x + r.w * (j as f32 + 0.5) / ends.len() as f32;
                let next = next - plan.centers[i].0 + width / 2.;
                let at = child.lane(r, LaneDir { vertical, high }, (wanted, next), lanes, s);
                lanes.push(at);
                ports[k][end] = Some(at - width / 2.);
            }
        }
        ports
    }

    /// 框外已经按成员接点分配了轨道。框内沿同一列直行，或在成员侧面转弯。
    pub fn connect(
        &self,
        k: usize,
        f: &Flow,
        rects: &mut [Rect],
        points: &mut Vec<Point>,
        adjacent: bool,
        s: f32,
    ) {
        let edge = &f.edges[k];
        if points.len() < 2 || self.children.is_empty() {
            return;
        }
        let vertical = matches!(f.dir, Dir::Up | Dir::Down);
        let screen = |x, y| if vertical { (x, y) } else { (y, x) };
        for (end, i) in [edge.from, edge.to].into_iter().enumerate() {
            let Some(&(shape, rect)) = self
                .children
                .get(&i)
                .and_then(|g| g.members.get(&self.ends[k][end]))
            else {
                continue;
            };
            if end == 0 {
                points.reverse();
            }
            let r = axes(rect, vertical);
            let &(a, b) = points.last().unwrap();
            let (x, y) = screen(a, b);
            // 单独一层的叶子节点对齐选好的出入口，不再折回外框中心。
            let other = [edge.to, edge.from][end];
            let along = |rect| {
                let r = axes(rect, vertical);
                r.y + r.h / 2.
            };
            if adjacent
                && edge.label.is_empty()
                && !self.children.contains_key(&other)
                && !f
                    .edges
                    .iter()
                    .enumerate()
                    .any(|(j, e)| j != k && (e.from == other || e.to == other))
                && !rects
                    .iter()
                    .enumerate()
                    .any(|(j, &r)| j != other && (along(r) - along(rects[other])).abs() < 0.1)
            {
                let dest = &mut rects[other];
                if vertical {
                    dest.x = x - dest.w / 2.;
                } else {
                    dest.y = x - dest.h / 2.;
                }
                points.clear();
                points.extend([clip(f.nodes[other].shape, *dest, (a, b)), (a, b)]);
            }
            let (cx, cy) = (r.x + r.w / 2., r.y + r.h / 2.);
            if x < r.x || x > r.right() {
                let turn = screen(x, cy);
                let tip = clip(shape, rect, turn);
                let bend = super::square::rounded(&[(a, b), turn, tip], s * super::square::RADIUS);
                points.extend_from_slice(&bend[1..]);
            } else {
                let side = match (vertical, y >= cy) {
                    (true, true) => Dir::Down,
                    (true, false) => Dir::Up,
                    (false, true) => Dir::Right,
                    (false, false) => Dir::Left,
                };
                let dy = super::geom::reach(shape, (rect.w, rect.h), x - cx, side);
                points.push(screen(x, cy + (y - cy).signum() * dy));
            }
            if end == 0 {
                points.reverse();
            }
        }
    }
}

impl Cx<'_, '_> {
    pub(super) fn flowchart(
        &mut self,
        f: &Flow,
        s: f32,
        wrap: f32,
        look: Look,
        out: &mut Vec<Item>,
    ) -> (f32, f32) {
        let anchors: Vec<_> = f
            .groups
            .iter()
            .map(|g| {
                g.id.as_ref()
                    .and_then(|id| f.nodes.iter().position(|n| &n.id == id))
            })
            .collect();
        if f.groups.iter().all(|g| g.dir.is_none()) && anchors.iter().all(Option::is_none) {
            return self.flow_layer(f, s, wrap, look, out, Layer::default());
        }

        // 每个原始节点只归属一个已排好的框。解析器按声明顺序保存框，父框包含后代成员。
        let mut owner: Vec<_> = (0..f.nodes.len()).collect();
        let mut frames = BTreeMap::new();
        let mut drawn = vec![false; f.edges.len()];
        for scope in (0..f.groups.len()).rev().map(Some).chain([None]) {
            let group = scope.map(|i| &f.groups[i]);
            let mut frame = Frame::default();
            let mut layer = Layer {
                members: scope.map(|_| &mut frame.members),
                ..Default::default()
            };
            let mut flow = Flow {
                title: None,
                dir: group.and_then(|g| g.dir).unwrap_or(f.dir),
                nodes: vec![],
                edges: vec![],
                groups: vec![],
            };
            let mut ids = BTreeMap::new();
            let indices = group.map_or_else(|| (0..owner.len()).collect(), |g| g.members.clone());
            for i in indices {
                let rep = owner[i];
                if ids.contains_key(&rep) {
                    continue;
                }
                let j = flow.nodes.len();
                ids.insert(rep, j);
                let mut node = f.nodes[rep].clone();
                if let Some(child) = frames.remove(&rep) {
                    layer.children.insert(j, child);
                    node.shape = Shape::Rect;
                    node.label.clear();
                }
                layer.nodes.push((rep, node.shape));
                flow.nodes.push(node);
            }
            for (k, e) in f.edges.iter().enumerate() {
                if drawn[k] {
                    continue;
                }
                if let (Some(&from), Some(&to)) = (ids.get(&owner[e.from]), ids.get(&owner[e.to])) {
                    layer.ends.push([e.from, e.to]);
                    flow.edges.push(Edge {
                        from,
                        to,
                        ..e.clone()
                    });
                    drawn[k] = true;
                }
            }
            let (Some(i), Some(g)) = (scope, group) else {
                return self.flow_layer(&flow, s, wrap, look, out, layer);
            };
            let (w, h) = self.flow_layer(
                &flow,
                s,
                wrap,
                Look {
                    label_bg: look.group_fill,
                    ..look
                },
                &mut frame.items,
                layer,
            );
            let title = self.label(&g.title, s * 0.85, look.title, s * 16.);
            let pad = s * 1.1;
            frame.size = (w.max(title.w) + 2. * pad, h + title.h + 2.5 * pad);
            let r = Rect::new(0., 0., frame.size.0, frame.size.1);
            frame.shift((r.w - w) / 2., title.h + 1.5 * pad);
            frame.items.splice(
                0..0,
                [
                    Item::Fill {
                        rect: r,
                        color: look.group_fill,
                        radius: look.group_radius,
                    },
                    Item::path(outline(r, look.group_radius), 1., look.group_border),
                ],
            );
            self.put_label(
                &title,
                r.w / 2.,
                pad * 0.75 + title.h / 2.,
                &mut frame.items,
            );
            let rep = anchors[i].unwrap_or(g.members[0]);
            for root in &mut owner {
                if ids.contains_key(root) {
                    *root = rep;
                }
            }
            frames.insert(rep, frame);
        }
        unreachable!()
    }
}

#[cfg(test)]
mod tests;
