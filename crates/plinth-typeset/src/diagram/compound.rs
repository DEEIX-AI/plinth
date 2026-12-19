//! 有独立方向或被连线引用的子图由内向外排。外图只为整个框分配一次空间，
//! 保留各成员的局部坐标，让指向成员的连线仍能穿过框抵达真实节点。
use super::{Cx, Dir, Edge, Flow, GROUP_RADIUS, Item, Look, Point, Rect, Shape, clip, outline};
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

    /// 在框内留半个字号的走线间距。直接引用子图 id 时，端点就是框边。
    pub fn connect(&self, k: usize, f: &Flow, rects: &mut [Rect], points: &mut Vec<Point>, s: f32) {
        let edge = &f.edges[k];
        if points.len() < 2 || self.children.is_empty() {
            return;
        }
        for (end, i) in [edge.from, edge.to].into_iter().enumerate() {
            let Some(&(shape, r)) = self
                .children
                .get(&i)
                .and_then(|g| g.members.get(&self.ends[k][end]))
            else {
                continue;
            };
            // 单独一层的叶子节点可与内部出口直接对齐，不必先绕回子图中心。
            let other = [edge.to, edge.from][end];
            let vertical = matches!(f.dir, Dir::Up | Dir::Down);
            let across = |r: Rect| {
                if vertical {
                    r.x + r.w / 2.
                } else {
                    r.y + r.h / 2.
                }
            };
            let along = |r: Rect| {
                if vertical {
                    r.y + r.h / 2.
                } else {
                    r.x + r.w / 2.
                }
            };
            let dest = rects[other];
            if edge.label.is_empty()
                && points.len() == 2
                && !self.children.contains_key(&other)
                && !f
                    .edges
                    .iter()
                    .enumerate()
                    .any(|(j, e)| j != k && (e.from == other || e.to == other))
                && !rects
                    .iter()
                    .enumerate()
                    .any(|(j, &x)| j != other && (along(x) - along(dest)).abs() < 0.1)
            {
                let dy = across(r) - across(dest);
                if vertical {
                    rects[other].x += dy;
                } else {
                    rects[other].y += dy;
                }
                let center = |r: Rect| (r.x + r.w / 2., r.y + r.h / 2.);
                points[end] = clip(shape, r, center(rects[other]));
                points[1 - end] = clip(f.nodes[other].shape, rects[other], center(r));
                return;
            }
            if end == 0 {
                points.reverse();
            }
            let &(x, y) = points.last().unwrap();
            let (px, py) = points[points.len() - 2];
            let (cx, cy) = (r.x + r.w / 2., r.y + r.h / 2.);
            let (corner, turn) = if (px - x).abs() > (py - y).abs() {
                let side = x + (x - px).signum() * s * 0.55;
                ((side, y), (side, cy))
            } else {
                let side = y + (y - py).signum() * s * 0.55;
                ((x, side), (cx, side))
            };
            points.extend([corner, turn, clip(shape, r, turn)]);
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
                        radius: GROUP_RADIUS,
                    },
                    Item::path(outline(r, GROUP_RADIUS), 1., look.group_border),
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
