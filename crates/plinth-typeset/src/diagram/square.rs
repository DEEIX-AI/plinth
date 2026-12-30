//! 流程图、类图等分层布局的图中连线的直角走线：把布局给出的各点连成只有横线和竖线的折线。
//!
//! 坐标在布局的方向里计算（见 [`Plan`]），最后按图的方向换成屏幕坐标。

use plinth_markdown::mermaid::{Dir, Flow, Shape};

use super::Point;
use super::rank::{Plan, Route};

/// 相邻两条轨道的间距，以字号为单位。取自调参：0.6 倍字号（字号 14 时约 8 逻辑像素）时并排的
/// 线仍能分辨，更小时看起来连成一片。
const PITCH: f32 = 0.6;
/// 横移量小于这个逻辑像素值时，走线不产生拐角。
const MIN_JOG: f32 = 1.5;
/// 轨道与上下两层之间留出的直线段的长度，以字号为单位：不短于箭头的长度。
const LEAD: f32 = 0.6;
/// 接点排开时留出的直线段的长度，以字号为单位：线端的记号比箭头长，取自调参，1.6 倍字号时
/// 类图和 ER 图的记号都画在直线上。
const LEAD_SPREAD: f32 = 1.6;
/// 拐角的圆角半径，以字号为单位。取自调参：再大时相邻轨道上的拐角互相接触。
pub(super) const RADIUS: f32 = 0.35;
/// 连线经过的点对齐的范围，以字号为单位：等于布局中连线与节点之间的间距，对齐后不与节点接触。
const SNAP: f32 = 0.8;
/// 接点与节点的角之间留出的距离，以字号为单位。取自调参：0.35 倍字号时接点不落在节点的圆角
/// 上，上下两个节点错开不到半个节点宽时连线仍是直线。
const CORNER: f32 = 0.35;

/// 直角连线的排法。
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Ports<'a> {
    /// 流程图按对端顺序分配接点，并沿节点轮廓裁切。
    Flow,
    /// 节点同一侧的连线各用一个接点，沿这一侧排开：线的两端有记号时互不遮挡。
    /// 子图传入首尾接点相对框中心的偏移；其余节点按对端顺序等分。
    Spread(&'a [[Option<f32>; 2]]),
}

/// 一条排成直角的连线：屏幕上经过的点和连线文字的中心。
pub(super) type Squared = (Vec<Point>, Option<Point>);

/// 两个实层之间的通道。按屏幕翻转前的层序比较，回边和正向边才会用同一把尺。
#[derive(Clone, Copy)]
struct Passage {
    edge: usize,
    index: usize,
    upper: f32,
    middle: f32,
    lower: f32,
}

impl Passage {
    /// 估算两个半段的端点逆序数，另记会在中间贴行的线。中点同列不算消掉交叉。
    fn cost(self, others: &[Self], pad: f32) -> (usize, usize) {
        let mut crossings = 0;
        let mut close = 0;
        for other in others {
            if self.edge == other.edge {
                continue;
            }
            let dx = self.middle - other.middle;
            let a = self.upper - other.upper;
            let b = self.lower - other.lower;
            if dx.abs() < pad {
                close += 1;
                crossings += usize::from(a * b < 0.);
            } else {
                crossings += usize::from(a * dx < 0.) + usize::from(dx * b < 0.);
            }
        }
        (crossings, close)
    }

    fn ordered_bend(self, band: &[Self], slots: &[(f32, f32)], s: f32) -> Option<f32> {
        let pad = s * 0.25;
        let score = self.cost(band, pad);
        if score == (0, 0) {
            return None;
        }
        // 标签挡住目标列时，原线可能已拐两次，仍可尝试从另一端直达。
        let mut best = score;
        let mut alt = self;
        // 两端都被标签挡住时，只在已有两处转弯的范围内横移一条轨道。
        let shift = (score.1 > 0 && self.middle != self.upper && self.middle != self.lower)
            .then(|| self.middle + (self.upper - self.middle).signum() * s * PITCH)
            .filter(|&x| (x - self.upper).abs() < (self.middle - self.upper).abs());
        for x in [self.upper, self.lower].into_iter().chain(shift) {
            if (x - self.middle).abs() < MIN_JOG || !clear_column(slots, x, pad) {
                continue;
            }
            let candidate = Passage { middle: x, ..self };
            let next = candidate.cost(band, pad);
            if next < best && next.1 <= score.1 {
                best = next;
                alt = candidate;
            }
        }
        (best < score).then_some(alt.middle)
    }

    // 两条线可能在不同位置转弯。中段还要避开相邻连线转弯前后的直线。
    fn near_end(self, others: &[Self], pad: f32) -> bool {
        others.iter().any(|q| {
            self.edge != q.edge
                && ((self.middle - q.upper).abs() < pad || (self.middle - q.lower).abs() < pad)
        })
    }

    fn clear_bend(self, others: &[Self], slots: &[(f32, f32)], s: f32) -> Option<f32> {
        let pad = s * 0.25;
        if !self.near_end(others, pad) {
            return None;
        }
        let ends = [self.upper, self.lower];
        let step = s * PITCH;
        let two_turns = ends.iter().all(|&x| (x - self.middle).abs() >= MIN_JOG);
        let shifts = ends
            .into_iter()
            .filter(|&end| two_turns && (end - self.middle).abs() > step)
            .map(|end| self.middle + (end - self.middle).signum() * step);
        ends.into_iter().chain(shifts).find(|&x| {
            // 不跨越相邻的中段，保留已经确定的顺序。
            (x - self.middle).abs() >= MIN_JOG
                && clear_column(slots, x, pad)
                && others.iter().all(|q| {
                    self.edge == q.edge
                        || ((x - q.middle).abs() >= pad
                            && (x - q.middle) * (self.middle - q.middle) > 0.)
                })
                && !(Self { middle: x, ..self }).near_end(others, pad)
        })
    }
}

/// 长边与回边经过同一行时，分别向自己的终点对齐可能挤到同一列。
/// 比较提前转弯和延后转弯，保留文字占位，平分时保持原线。
fn separate_passages(
    lines: &mut [Option<Vec<Point>>],
    routes: &[Option<&Route>],
    flow: &Flow,
    plan: &Plan,
    s: f32,
) {
    let mut bands = vec![Vec::new(); plan.rows.len()];
    for (edge, line) in lines.iter().enumerate() {
        let Some(points) = line else { continue };
        for index in (1..points.len() - 1).step_by(2) {
            let (a, b) = (points[index - 1], points[index + 1]);
            let (upper, lower) = if a.1 < b.1 { (a.0, b.0) } else { (b.0, a.0) };
            let row = plan.rows.partition_point(|r| r.center < points[index].1);
            bands[row].push(Passage {
                edge,
                index,
                upper,
                middle: points[index].0,
                lower,
            });
        }
    }
    for (row, band) in bands.iter_mut().enumerate() {
        // 逐对检查只用于小通道，限制密集图额外开销。
        if !(2..=64).contains(&band.len()) {
            continue;
        }
        // 先排定转弯顺序，再在不改变顺序的前提下避开相邻的线段。
        for choose in [Passage::ordered_bend, Passage::clear_bend] {
            for i in 0..band.len() {
                let p = band[i];
                let Some(route) = routes[p.edge] else {
                    continue;
                };
                if !flow.edges[p.edge].label.is_empty()
                    && route.label == Some(route.points[p.index])
                {
                    continue;
                }
                if let Some(x) = choose(p, band, &plan.label_slots[row], s)
                    && let Some(points) = &mut lines[p.edge]
                {
                    band[i].middle = x;
                    points[p.index].0 = x;
                }
            }
        }
    }
}

fn clear_column(slots: &[(f32, f32)], x: f32, pad: f32) -> bool {
    let i = slots.partition_point(|&(_, end)| end + pad < x);
    slots.get(i).is_none_or(|&(start, _)| start - pad > x)
}

/// 把各条连线排成只有横线和竖线的折线；连到自己的线为 `None`。同时返回各层之后还需要增加的
/// 高度（逻辑像素）：横线段多到排不开时不为零，调用方据此重新布局。
///
/// 连线从节点朝向下一层的一侧出发，在两层之间的空隙里横向移到下一点所在的列。接点在这一侧
/// 可以移动：对面的点在节点的宽度之内时移到它的正上方，连线不必拐弯。同一个空隙里横向重叠的
/// 线段分到不同的轨道，普通拐角取小圆角，复杂流程图的单轨空隙可用连续曲线。
pub(super) fn square_routes(
    plan: &Plan,
    flow: &Flow,
    sizes: &[(f32, f32)],
    s: f32,
    ports: Ports<'_>,
) -> (Vec<Option<Squared>>, Vec<f32>) {
    let vertical = matches!(flow.dir, Dir::Down | Dir::Up);
    let across = |node: usize| if vertical { sizes[node].0 } else { sizes[node].1 } / 2.0;
    let pointed = |node: usize| {
        let shape = flow.nodes[node].shape;
        let round = matches!(
            shape,
            Shape::Circle | Shape::DoubleCircle | Shape::Start | Shape::End
        );
        ports == Ports::Flow && (round || shape == Shape::Diamond)
    };
    // 接点离中心最远的距离：离角留出 [`CORNER`]，菱形和圆形只用中间的一半。
    let slack = |node: usize| {
        let half = across(node);
        if pointed(node) {
            half * 0.5
        } else {
            (half - s * CORNER).max(half * 0.4)
        }
    };
    let routes: Vec<Option<&Route>> = (plan.routes.iter())
        .map(|route| route.as_ref().filter(|r| r.points.len() >= 2))
        .collect();
    // 节点的一侧（`true` 为朝向下一层）上各条连线的端点：连线、是否为终点、对面一点所在的列。
    type Side = Vec<(usize, bool, f32)>;
    let mut sides: std::collections::BTreeMap<(usize, bool), Side> = Default::default();
    for (k, edge) in flow.edges.iter().enumerate() {
        let Some(route) = routes[k] else { continue };
        let (p, n) = (&route.points, route.points.len());
        let far = 2.min(n - 1);
        sides
            .entry((edge.from, p[1].1 > p[0].1))
            .or_default()
            .push((k, false, p[far].0));
        sides
            .entry((edge.to, p[n - 2].1 > p[n - 1].1))
            .or_default()
            .push((k, true, p[n - 1 - far].0));
    }
    // 先定起点的接点，再定终点的：只隔一层的连线，终点对着起点已经定下的接点。
    let mut tail = vec![0f32; flow.edges.len()];
    let mut head = vec![0f32; flow.edges.len()];
    for heads in [false, true] {
        for (&(node, _), ends) in &sides {
            // 回边会让同一侧既有起点又有终点。两者一起排，避免后分配的箭头压住已有接点。
            // 对向的直连边在两端都按原始边序打破平局，保持相同的相对顺序。
            let mixed = ports == Ports::Flow && ends.iter().any(|end| end.1 != ends[0].1);
            if mixed && heads {
                continue;
            }
            let center = plan.centers[node].0;
            let (low, high) = (center - slack(node), center + slack(node));
            let mut ends: Side = (ends.iter())
                .filter(|end| mixed || end.1 == heads)
                .map(|&(k, is_head, far)| {
                    let direct = heads && routes[k].is_some_and(|r| r.points.len() == 3);
                    (k, is_head, if direct { tail[k] } else { far })
                })
                .collect();
            if ends.is_empty() {
                continue;
            }
            ends.sort_by(|a, b| a.2.total_cmp(&b.2));
            let count = ends.len();
            for (i, &(k, is_head, far)) in ends.iter().enumerate() {
                let at = match ports {
                    Ports::Spread(offsets) => match offsets
                        .get(k)
                        .and_then(|p| p[usize::from(heads)])
                    {
                        Some(offset) => center + offset,
                        None if count > 1 => low + (high - low) * (i as f32 + 0.5) / count as f32,
                        None => far.clamp(low, high),
                    },
                    Ports::Flow if count > 1 => {
                        let pitch = ((high - low) / (count - 1) as f32).min(s * 1.4);
                        center + (i as f32 - (count - 1) as f32 * 0.5) * pitch
                    }
                    Ports::Flow if routes[k].is_some_and(|r| r.points.len() == 3) => center,
                    Ports::Flow if (low..=high).contains(&far) => far,
                    Ports::Flow => center,
                };
                if is_head { head[k] = at } else { tail[k] = at }
            }
        }
    }
    // 一条横线段：所在的连线和段、两端的列、所在的空隙（上面一层的序号）、可用的纵向范围，
    // 以及分到的轨道。
    struct Jog {
        edge: usize,
        at: usize,
        columns: (f32, f32),
        gap: usize,
        band: (f32, f32),
        track: usize,
    }
    // 走线的纵坐标来自布局的层中心，沿用原来的层号查标签，反向边也一样。
    let row_of = |along: f32| plan.rows.partition_point(|r| r.center < along);
    let clear = |along: f32, x: f32| {
        if ports != Ports::Flow {
            return true;
        }
        clear_column(&plan.label_slots[row_of(along)], x, s * 0.25)
    };
    let mut lines: Vec<Option<Vec<Point>>> = vec![None; flow.edges.len()];
    let mut labels: Vec<Option<Point>> = vec![None; flow.edges.len()];
    let mut jogs: Vec<Jog> = Vec::new();
    for (k, edge) in flow.edges.iter().enumerate() {
        let Some(route) = routes[k] else { continue };
        let mut centers = route.points.clone();
        let n = centers.len();
        centers[0].0 = tail[k];
        centers[n - 1].0 = head[k];
        // 分层布局已按标签的实际宽高预留位置。将带文字的中点吸附到端点会让并行边共用同一列。
        let reserved = |i: usize| !edge.label.is_empty() && route.label == Some(route.points[i]);
        // 相邻两个偶数层的点横向相差不到 [`SNAP`] 时对齐。
        for i in (2..n - 1).step_by(2) {
            if !reserved(i)
                && (centers[i].0 - centers[i - 2].0).abs() < s * SNAP
                && clear(centers[i].1, centers[i - 2].0)
            {
                centers[i].0 = centers[i - 2].0;
            }
        }
        // 真节点都在偶数层，奇数层只有连线经过的点：把这些点移到下一点所在的列，连线只在偶数层
        // 之后的空隙里横向移动，不逐层来回。有标签时保留文字所在的列。
        for i in (1..n - 1).step_by(2) {
            if !reserved(i) && clear(centers[i].1, centers[i + 1].0) {
                centers[i].0 = centers[i + 1].0;
            }
        }
        lines[k] = Some(centers);
    }
    // 普通短边由流程图整层插值。带长边或回边时，只在单轨空隙内连成曲线。
    let mixed_routes = ports == Ports::Flow
        && flow.groups.is_empty()
        && routes
            .iter()
            .flatten()
            .any(|r| r.points.len() > 3 || r.points[0].1 > r.points[1].1);
    if mixed_routes {
        separate_passages(&mut lines, &routes, flow, plan, s);
    }
    for (k, edge) in flow.edges.iter().enumerate() {
        let (Some(route), Some(centers)) = (routes[k], lines[k].take()) else {
            continue;
        };
        let n = centers.len();
        let near = |p: Point, q: Point| (p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01;
        labels[k] = route.label.map(|p| {
            let at = route.points.iter().position(|&q| near(p, q));
            plan.place(at.map_or(p, |i| centers[i]), flow.dir)
        });
        let mut points = centers.clone();
        let toward = |node: usize, from: Point, to: Point| {
            let sign = (to.1 - from.1).signum();
            let size = sizes[node];
            let by = if ports == Ports::Flow {
                let off = from.0 - plan.centers[node].0;
                let side = if sign > 0. {
                    flow.dir
                } else {
                    match flow.dir {
                        Dir::Right => Dir::Left,
                        Dir::Left => Dir::Right,
                        Dir::Up => Dir::Down,
                        Dir::Down => Dir::Up,
                    }
                };
                super::geom::reach(flow.nodes[node].shape, size, off, side)
            } else {
                (if vertical { size.1 } else { size.0 }) / 2.
            };
            (from.0, from.1 + by * sign)
        };
        points[0] = toward(edge.from, points[0], points[1]);
        points[n - 1] = toward(edge.to, points[n - 1], points[n - 2]);
        for (at, pair) in centers.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            // 相差不到 1.5 逻辑像素的不拐弯，画成一条几乎竖直的线。
            if (a.0 - b.0).abs() < MIN_JOG {
                continue;
            }
            let gap = row_of(a.1.min(b.1));
            let (above, below) = (
                plan.rows[gap],
                plan.rows[(gap + 1).min(plan.rows.len() - 1)],
            );
            // 横线段走在两层的子图边距之间；没有这样的空隙时用两层之间的全部范围。
            let narrow = (above.bottom + above.clear.1, below.top - below.clear.0);
            let band = if narrow.1 - narrow.0 > s * 0.5 {
                narrow
            } else {
                (above.bottom, below.top)
            };
            jogs.push(Jog {
                edge: k,
                at,
                columns: (a.0, b.0),
                gap,
                band,
                track: 0,
            });
        }
        lines[k] = Some(points);
    }
    // 同一空隙里横向不重叠的线段可以共用轨道。
    let same = |a: f32, b: f32| (a - b).abs() < 0.5;
    let left = |j: &Jog| j.columns.0.min(j.columns.1);
    let right = |j: &Jog| j.columns.0.max(j.columns.1);
    let compound = matches!(ports, Ports::Spread(offsets) if !offsets.is_empty());
    // 子图的接点已经分开。从上一层看，向右拐的线从最右侧开始排，向左则相反，
    // 避免相邻的两条同向折线在弯道上交叉两次。
    let rightward = |j: &Jog| {
        let (a, b) = j.columns;
        let forward = lines[j.edge]
            .as_ref()
            .is_some_and(|p| p[j.at].1 < p[j.at + 1].1);
        (a < b) == forward
    };
    let priority = |j: &Jog| {
        if (compound || ports == Ports::Flow) && rightward(j) {
            -right(j)
        } else {
            left(j)
        }
    };
    let mut order: Vec<usize> = (0..jogs.len()).collect();
    order.sort_by(|&a, &b| priority(&jogs[a]).total_cmp(&priority(&jogs[b])));
    for (i, &j) in order.iter().enumerate() {
        let b = &jogs[j];
        let overlaps = order[..i].iter().map(|&o| &jogs[o]).filter(|a| {
            a.gap == b.gap && right(a) + s * 0.4 >= left(b) && right(b) + s * 0.4 >= left(a)
        });
        jogs[j].track = if compound {
            // 保持弯道顺序。回填较早空出的轨道会让相邻的竖线在转弯前后贴在一起。
            overlaps.map(|a| a.track + 1).max().unwrap_or(0)
        } else {
            // 方向相同、两端次序相同的弯道，倒序回填会产生两次本可避免的交叉。
            let first = if ports == Ports::Flow {
                overlaps
                    .clone()
                    .filter(|a| {
                        rightward(a) == rightward(b)
                            && (left(a) - left(b)) * (right(a) - right(b)) > 0.
                            && left(a).max(left(b)) < right(a).min(right(b))
                    })
                    .map(|a| a.track + 1)
                    .max()
                    .unwrap_or(0)
            } else {
                0
            };
            let fits = |track| {
                overlaps.clone().all(|a| {
                    // 流程图的接点已分开，列坐标相近也可能来自两个不同的节点。
                    a.track != track
                        || (ports != Ports::Flow
                            && (same(a.columns.0, b.columns.0) || same(a.columns.1, b.columns.1)))
                })
            };
            (first..).find(|&t| fits(t)).unwrap_or(first)
        };
    }
    let mut used = vec![0usize; plan.rows.len()];
    for jog in &jogs {
        used[jog.gap] = used[jog.gap].max(jog.track + 1);
    }
    // 轨道与上下两层之间各留一段直线，相邻两条轨道相隔 [`PITCH`]；空隙不够高时报告还需要增加的
    // 高度。
    let lead = s * if matches!(ports, Ports::Spread(_)) {
        LEAD_SPREAD
    } else {
        LEAD
    };
    // 子图内外的粗线在拐弯后仍需留白，间距要大于两个圆角的半径之和。
    let pitch = s * if compound { 2. * RADIUS + 0.2 } else { PITCH };
    let mut room = vec![0f32; plan.rows.len()];
    for jog in &jogs {
        let needed = lead * 2.0 + (used[jog.gap] - 1) as f32 * pitch;
        room[jog.gap] = room[jog.gap].max(needed - (jog.band.1 - jog.band.0));
    }
    let mut bends = Vec::new();
    let mut added = vec![0usize; flow.edges.len()];
    for jog in &jogs {
        // 各轨道在留出两段直线之后的范围内均匀排开；范围不足时都在空隙的正中。
        let inner = (jog.band.1 - jog.band.0 - lead * 2.0).max(0.0);
        let middle = (jog.band.0 + jog.band.1) / 2.0;
        let count = used[jog.gap];
        // 子图的每个端点都有独立的轨道，最外两条用满预留间距，避免圆角贴在一起。
        let slot = if compound && count > 1 {
            jog.track as f32 / (count - 1) as f32 - 0.5
        } else {
            (jog.track as f32 + 0.5) / count as f32 - 0.5
        };
        let along = middle + inner * slot;
        let Some(points) = lines[jog.edge].as_mut() else {
            continue;
        };
        // 每条横线段在原来的两点之间加两个拐点；同一条连线上前面的段已加入的拐点使下标后移。
        let at = jog.at + 1 + added[jog.edge];
        if mixed_routes && count == 1 {
            // 只占用两层之间的空白，节点一端保留完整箭头，经过标签时沿原列直行。
            let (lo, hi) = jog.band;
            let (start, end, sign) = if points[at - 1].1 < points[at].1 {
                (lo, hi, 1.)
            } else {
                (hi, lo, -1.)
            };
            let margin = |tip| if tip { lead } else { s * 0.1 };
            let from = start + sign * margin(at == 1);
            let to = end - sign * margin(at + 1 == points.len());
            if (to - from) * sign >= s * 0.5 {
                bends.push(Bend {
                    edge: jog.edge,
                    corner: at,
                    from,
                    to,
                });
            }
        }
        points.splice(at..at, [(jog.columns.0, along), (jog.columns.1, along)]);
        added[jog.edge] += 2;
    }
    let radius = s * RADIUS;
    // 拐点按边号和路径下标依次加入，逐边消费即可。
    let mut bends = bends.as_slice();
    let squared = lines
        .into_iter()
        .zip(labels)
        .enumerate()
        .map(|(k, (line, label))| {
            let count = bends.iter().take_while(|b| b.edge == k).count();
            let line = rounded_with_bends(&line?, radius, &bends[..count]);
            bends = &bends[count..];
            let line = line.into_iter().map(|p| plan.place(p, flow.dir)).collect();
            Some((line, label))
        })
        .collect();
    (squared, room)
}

/// 把折线 `points` 的各个拐角换成半径不超过 `radius` 的圆角（以二次贝塞尔曲线近似，各取 4 点）。
pub(super) fn rounded(points: &[Point], radius: f32) -> Vec<Point> {
    rounded_with_bends(points, radius, &[])
}

struct Bend {
    edge: usize,
    corner: usize,
    from: f32,
    to: f32,
}

fn rounded_with_bends(points: &[Point], radius: f32, mut bends: &[Bend]) -> Vec<Point> {
    let mut out = vec![points[0]];
    let mut corners = points.windows(3).enumerate();
    while let Some((i, w)) = corners.next() {
        if let Some((bend, rest)) = bends.split_first()
            && bend.corner == i + 1
        {
            // 两个直角合成一个连续弯道，起止切线与原来的直线同向。
            // 端点沿用原列坐标，避免插值误差把箭头前的直线画歪。
            out.push((w[1].0, bend.from));
            let height = bend.to - bend.from;
            let width = w[2].0 - w[1].0;
            // 宽弯道把更多纵向空间留给两端，中部仍然单调前进。
            let ease = (width.abs() / height.abs() - 1.).clamp(0., 1.);
            for k in 1..16 {
                let u = k as f32 / 16.;
                // 宽而扁的弯道两端曲率大，把采样点向两端集中。
                let t = u * u * (3. - 2. * u);
                let x = w[1].0 + width * t * t * (3. - 2. * t);
                let y = bend.from + height * (t + ease * t * (1. - t) * (1. - 2. * t));
                out.push((x, y));
            }
            out.push((w[2].0, bend.to));
            bends = rest;
            corners.next();
            continue;
        }
        let (a, corner, b) = (w[0], w[1], w[2]);
        // 三点共线时不是拐角，中间一点不必保留。
        let turn = (corner.0 - a.0) * (b.1 - corner.1) - (corner.1 - a.1) * (b.0 - corner.0);
        if turn.abs() < 0.01 {
            continue;
        }
        let length = |p: Point, q: Point| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
        let r = radius
            .min(length(a, corner) / 2.0)
            .min(length(corner, b) / 2.0);
        let back = |from: Point| {
            let d = length(from, corner).max(1e-3);
            (
                corner.0 + (from.0 - corner.0) * r / d,
                corner.1 + (from.1 - corner.1) * r / d,
            )
        };
        let (start, end) = (back(a), back(b));
        for k in 0..=4 {
            let t = k as f32 / 4.0;
            let u = 1.0 - t;
            out.push((
                u * u * start.0 + 2.0 * u * t * corner.0 + t * t * end.0,
                u * u * start.1 + 2.0 * u * t * corner.1 + t * t * end.1,
            ));
        }
    }
    out.push(points[points.len() - 1]);
    out.dedup_by(|a, b| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
    out
}

#[cfg(test)]
mod tests;
