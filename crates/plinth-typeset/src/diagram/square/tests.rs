//! 直角走线的测试：连线只有横线和竖线，上下对着的节点之间是一条直线。

use plinth_markdown::mermaid::{self, Diagram};

use super::super::rank::layout;
use super::*;

/// 排好 `source` 的布局并走线，返回各条连线经过的拐角之间的线段（屏幕坐标）。节点宽高取
/// 60 × 24 逻辑像素，字号 14。
fn lines(source: &str, ports: Ports) -> Vec<Vec<Point>> {
    let Some(Diagram::Flow(flow)) = mermaid::parse(source) else {
        panic!("不是流程图");
    };
    let sizes = vec![(60.0, 24.0); flow.nodes.len()];
    let titles = vec![12.0; flow.groups.len()];
    let mut plan = layout(&flow, &sizes, &[], &titles, 14.0, flow.dir, &[]);
    let (mut squared, room) = square_routes(&plan, &flow, &sizes, 14.0, ports);
    if room.iter().any(|&more| more > 0.5) {
        plan = layout(&flow, &sizes, &[], &titles, 14.0, flow.dir, &room);
        (squared, _) = square_routes(&plan, &flow, &sizes, 14.0, ports);
    }
    squared.into_iter().flatten().map(|line| line.0).collect()
}

/// 折线是否只在圆角处改变方向：出发和到达的一段沿 `vertical` 指的方向，其余各点要么与前一点
/// 同列或同行，要么在一段圆角上（相邻两点相距不超过圆角的半径）。
fn square(line: &[Point], vertical: bool) -> bool {
    let along = |a: Point, b: Point| {
        if vertical {
            (a.0 - b.0).abs()
        } else {
            (a.1 - b.1).abs()
        }
    };
    let n = line.len();
    let ends = along(line[0], line[1]) < 1.5 && along(line[n - 1], line[n - 2]) < 1.5;
    let steps = line.windows(2).all(|w| {
        let (dx, dy) = ((w[0].0 - w[1].0).abs(), (w[0].1 - w[1].1).abs());
        dx < 1.5 || dy < 1.5 || dx.hypot(dy) <= 14.0 * RADIUS * 2.0
    });
    ends && steps
}

#[test]
fn edges_run_along_the_axes_in_every_direction() {
    for dir in ["TB", "BT", "LR", "RL"] {
        let source = format!(
            "flowchart {dir}\n a --> b\n a --> c\n a --> d\n b --> e\n c --> e\n d --> e\n\
             e --> a\n a --> f\n subgraph G\n b\n c\n end\n"
        );
        let vertical = matches!(dir, "TB" | "BT");
        for ports in [Ports::Flow, Ports::Spread(&[])] {
            let lines = lines(&source, ports);
            assert_eq!(lines.len(), 8, "{dir}");
            for line in &lines {
                assert!(square(line, vertical), "{dir}: {line:?}");
            }
        }
    }
}

#[test]
fn mermaid_fan_in_keeps_three_distinct_arrow_tips() {
    for dir in ["TB", "BT", "LR", "RL"] {
        let source = format!("flowchart {dir}\n A & B & C --> D");
        let lines = lines(&source, Ports::Flow);
        assert_eq!(lines.len(), 3);
        let mut tips: Vec<_> = lines
            .iter()
            .map(|line| {
                let &(x, y) = line.last().unwrap();
                if matches!(dir, "TB" | "BT") { x } else { y }
            })
            .collect();
        tips.sort_by(f32::total_cmp);
        assert!(tips.windows(2).all(|p| p[1] - p[0] > 5.), "{dir}: {tips:?}");
    }
}

#[test]
fn mermaid_passing_edge_keeps_its_lane_beside_a_label() {
    for dir in ["TB", "BT", "LR", "RL"] {
        let Some(Diagram::Flow(flow)) =
            mermaid::parse(&format!("flowchart {dir}\nA --> B\nC --> D"))
        else {
            panic!()
        };
        let sizes = [(60., 24.); 4];
        let mut plan = layout(&flow, &sizes, &[], &[], 14., flow.dir, &[]);
        // 把另一条边的文字放在第一条边的目标列上，模拟吸附后穿字。
        let column = plan.centers[flow.edges[0].to].0;
        let row = plan.rows[1].center;
        plan.label_slots[1] = vec![(column - 8., column + 8.)];
        plan.routes[0].as_mut().unwrap().points[1].0 = column + 30.;
        let (lines, _) = square_routes(&plan, &flow, &sizes, 14., Ports::Flow);
        let lane = plan.place((column + 30., row), flow.dir);
        let points = &lines[0].as_ref().unwrap().0;
        assert!(
            points.windows(2).any(|p| {
                let distance = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1);
                (distance(p[0], lane) + distance(lane, p[1]) - distance(p[0], p[1])).abs() < 0.01
            }),
            "{dir}: {points:?}"
        );
    }
}

#[test]
fn mermaid_return_edges_share_the_side_without_sharing_tips() {
    for dir in ["TB", "BT", "LR", "RL"] {
        let source = format!("flowchart {dir}\nA --> B\nB --> A\nA --> C\nC --> A");
        let paths = lines(&source, Ports::Flow);
        assert_eq!(paths.len(), 4);
        let across = |&(x, y): &Point| if matches!(dir, "TB" | "BT") { x } else { y };
        let mut ports = Vec::new();
        for pair in paths.as_chunks::<2>().0 {
            let a = across(&pair[0][0]);
            let b = across(pair[0].last().unwrap());
            let back = across(&pair[1][0]);
            let tip = across(pair[1].last().unwrap());
            assert!((a - tip) * (b - back) > 0., "{dir}: {pair:?}");
            ports.extend([a, tip]);
        }
        ports.sort_by(f32::total_cmp);
        assert!(
            ports.windows(2).all(|p| p[1] - p[0] > 1.),
            "{dir}: {ports:?}"
        );
    }
}

#[test]
fn mermaid_horizontal_branches_meet_both_sides_of_the_outline() {
    for dir in ["LR", "RL"] {
        for shape in ["D{{H}}", "D([Step])"] {
            let source = format!("flowchart {dir}\n A & B & C --> {shape}\n D --> E & F & G");
            let paths = lines(&source, Ports::Flow);
            assert_eq!(paths.len(), 6);
            for (side, group) in paths.as_chunks::<3>().0.iter().enumerate() {
                let mut points: Vec<_> = group
                    .iter()
                    .map(|p| if side == 0 { *p.last().unwrap() } else { p[0] })
                    .collect();
                points.sort_by(|a, b| a.1.total_cmp(&b.1));
                let (x, y) = points[1];
                for (px, py) in [points[0], points[2]] {
                    let off = (py - y).abs();
                    assert!(off > 5.);
                    let inset = if shape == "D{{H}}" {
                        off / 2.
                    } else {
                        12. - (144. - off * off).sqrt()
                    };
                    let sign = if (dir == "LR") == (side == 0) {
                        1.
                    } else {
                        -1.
                    };
                    assert!(
                        ((px - x) * sign - inset).abs() < 0.01,
                        "{dir} {shape}: {points:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn mermaid_outline_uses_the_physical_side_of_the_node() {
    use super::super::geom::reach;
    let size = (60., 24.);
    assert_eq!(reach(Shape::Asym, size, 0., Dir::Left), 24.);
    assert_eq!(reach(Shape::Asym, size, 0., Dir::Right), 30.);
    assert_eq!(reach(Shape::Trapezoid, size, 26.4, Dir::Down), 12.);
    assert!(reach(Shape::Trapezoid, size, 26.4, Dir::Up).abs() < 0.01);
    assert_eq!(reach(Shape::Cylinder, size, 18., Dir::Down), 8. + 4. * 0.8);
    assert_eq!(reach(Shape::Cylinder, size, 0., Dir::Left), 30.);
}

#[test]
fn mermaid_long_return_keeps_incoming_arrows_apart() {
    for dir in ["TB", "BT", "LR", "RL"] {
        let source = format!("flowchart {dir}\nA --> B\nA --> C\nB --> D\nC --> D\nD --> A");
        let paths = lines(&source, Ports::Flow);
        let a = *paths[2].last().unwrap();
        let b = *paths[3].last().unwrap();
        let c = paths[4][0];
        for (p, q) in [(a, b), (a, c), (b, c)] {
            assert!((p.0 - q.0).hypot(p.1 - q.1) > 5., "{dir}: {p:?} {q:?}");
        }
    }
}

#[test]
fn mermaid_return_lane_can_turn_after_a_crowded_row() {
    let Some(Diagram::Flow(flow)) = mermaid::parse("flowchart TB\nA --> B\nB --> A") else {
        panic!()
    };
    let mut plan = layout(&flow, &[(60., 24.); 2], &[], &[], 14., flow.dir, &[]);
    let [top, middle, bottom] = [0, 1, 2].map(|i| plan.rows[i].center);
    // 两端顺序一致，两条线却都向目标对齐到中间的同一列。
    let initial = vec![
        Some(vec![(10., top), (40., middle), (40., bottom)]),
        Some(vec![(70., bottom), (40., middle), (40., top)]),
    ];
    let run = |plan: &Plan| {
        let mut lines = initial.clone();
        let routes: Vec<_> = plan.routes.iter().map(Option::as_ref).collect();
        separate_passages(&mut lines, &routes, &flow, plan, 14.);
        lines
    };
    let result = run(&plan);
    let a = result[0].as_ref().unwrap();
    let b = result[1].as_ref().unwrap();
    assert!(a[1].0 < b[1].0);
    assert_eq!(
        [a[0], a[2], b[0], b[2]],
        [(10., top), (40., bottom), (70., bottom), (40., top)]
    );
    plan.label_slots[1] = vec![(5., 15.), (65., 75.)];
    assert_eq!(run(&plan), initial);
}

#[test]
fn mermaid_bend_order_counts_reversed_endpoints_in_both_gaps() {
    let left = Passage {
        edge: 0,
        index: 1,
        upper: 10.,
        middle: 10.,
        lower: 40.,
    };
    let right = Passage {
        edge: 1,
        index: 1,
        upper: 30.,
        middle: 30.,
        lower: 60.,
    };
    assert_eq!(left.cost(&[right], 3.), (0, 0));
    assert_eq!(
        Passage {
            middle: 40.,
            ..left
        }
        .cost(&[right], 3.),
        (2, 0)
    );
    assert_eq!(
        Passage {
            middle: 30.,
            ..left
        }
        .cost(&[right], 3.),
        (0, 1)
    );
}

#[test]
fn mermaid_shift_keeps_clear_of_labels_when_neither_end_is_available() {
    let Some(Diagram::Flow(flow)) = mermaid::parse("flowchart TB\nA --> B\nB --> A") else {
        panic!()
    };
    let mut plan = layout(&flow, &[(60., 24.); 2], &[], &[], 14., flow.dir, &[]);
    let [top, middle, bottom] = [0, 1, 2].map(|i| plan.rows[i].center);
    plan.label_slots[1] = vec![(5., 30.)];
    let mut lines = vec![
        Some(vec![(10., top), (50., middle), (25., bottom)]),
        Some(vec![(50., bottom), (50., middle), (50., top)]),
    ];
    let routes: Vec<_> = plan.routes.iter().map(Option::as_ref).collect();
    separate_passages(&mut lines, &routes, &flow, &plan, 14.);
    let x = lines[0].as_ref().unwrap()[1].0;
    assert!(x > 33.5 && x < 46.5, "{x}");
    assert_eq!(lines[1].as_ref().unwrap()[1].0, 50.);
}

#[test]
fn mermaid_overlapping_turns_do_not_backfill_an_earlier_track() {
    let Some(Diagram::Flow(flow)) = mermaid::parse("flowchart TB\nA --> B\nC --> D\nE --> F")
    else {
        panic!()
    };
    let sizes = [(10., 24.); 6];
    let mut plan = layout(&flow, &sizes, &[], &[], 14., flow.dir, &[]);
    // 第三条线与第一条线不重叠，但复用第一条轨道会与第二条线相交两次。
    for (edge, (from, to)) in flow.edges.iter().zip([(50., 10.), (80., 40.), (110., 70.)]) {
        plan.centers[edge.from].0 = from;
        plan.centers[edge.to].0 = to;
    }
    let (routes, _) = square_routes(&plan, &flow, &sizes, 14., Ports::Flow);
    let turns: Vec<_> = routes
        .iter()
        .flatten()
        .map(|(points, _)| {
            points
                .windows(2)
                .find(|p| (p[0].0 - p[1].0).abs() > 10.)
                .unwrap()[0]
                .1
        })
        .collect();
    assert_eq!(turns.len(), 3);
    assert!(turns[0] < turns[1] && turns[1] < turns[2], "{turns:?}");
}

#[test]
fn mermaid_middle_lane_clears_a_nearby_departure() {
    let Some(Diagram::Flow(flow)) = mermaid::parse("flowchart TB\nA --> B\nB --> A") else {
        panic!()
    };
    let mut plan = layout(&flow, &[(60., 24.); 2], &[], &[], 14., flow.dir, &[]);
    let [top, middle, bottom] = [0, 1, 2].map(|i| plan.rows[i].center);
    let routes: Vec<_> = plan.routes.iter().map(Option::as_ref).collect();
    // 两条线的中点相距很远，第一条线却会紧贴第二条线的上半段。
    let initial = vec![
        Some(vec![(10., top), (60., middle), (60., bottom)]),
        Some(vec![(90., bottom), (90., middle), (61., top)]),
    ];
    let mut lines = initial.clone();
    separate_passages(&mut lines, &routes, &flow, &plan, 14.);
    assert_eq!(lines[0].as_ref().unwrap()[1].0, 10.);
    assert_eq!(lines[1], initial[1]);

    plan.label_slots[1] = vec![(5., 15.)];
    let mut blocked = initial.clone();
    separate_passages(&mut blocked, &routes, &flow, &plan, 14.);
    assert_eq!(blocked, initial);
}

#[test]
fn mermaid_clearance_preserves_order_and_does_not_add_a_turn() {
    let lane = Passage {
        edge: 0,
        index: 1,
        upper: 40.,
        middle: 55.,
        lower: 90.,
    };
    let other = Passage {
        edge: 1,
        index: 1,
        upper: 20.,
        middle: 20.,
        lower: 54.,
    };
    let slots = [(36., 48.), (86., 94.)];
    let bend = lane.clear_bend(&[other], &slots, 14.).unwrap();
    assert!(bend > 58. && bend < 86.);
    // 右侧空间被另一条线占用，不能越过去。
    let right = Passage {
        edge: 2,
        upper: 80.,
        middle: 61.,
        lower: 80.,
        ..other
    };
    assert_eq!(lane.clear_bend(&[other, right], &slots, 14.), None);
    // 小于绘制阈值的偏移会画成直线，不能当作已有的转弯。
    let straight = Passage {
        upper: 55.5,
        ..lane
    };
    assert_eq!(straight.clear_bend(&[other], &slots, 14.), None);
}

#[test]
fn mermaid_return_bends_keep_straight_leads_and_clear_the_label() {
    for direction in ["TB", "BT", "LR", "RL"] {
        let source = format!("flowchart {direction}\n A --> B\n B --> A");
        let Some(Diagram::Flow(mut flow)) = mermaid::parse(&source) else {
            panic!()
        };
        let sizes = [(60., 24.); 2];
        let mut plan = layout(&flow, &sizes, &[], &[], 14., flow.dir, &[12., 12.]);
        plan.rows[1].top -= 8.;
        plan.rows[1].bottom += 8.;
        flow.edges[1].label = "again".into();
        // 把回边标签放到右侧，留出两段独立转弯的空间。
        let column = plan.centers[0].0 + 120.;
        let mid = (column, plan.rows[1].center);
        let route = plan.routes[1].as_mut().unwrap();
        route.points[1] = mid;
        route.label = Some(mid);
        plan.label_slots[1] = vec![(column - 16., column + 16.)];
        let (routes, _) = square_routes(&plan, &flow, &sizes, 14., Ports::Flow);
        let (path, label) = routes[1].as_ref().unwrap();
        assert_eq!(*label, Some(plan.place(mid, flow.dir)));
        let vertical = matches!(direction, "TB" | "BT");
        let along = |&(x, y): &Point| if vertical { y } else { x };
        let across = |&(x, y): &Point| if vertical { x } else { y };
        let n = path.len();
        for (tip, next) in [(0, 1), (n - 1, n - 2)] {
            assert_eq!(across(&path[tip]), across(&path[next]));
            assert!((along(&path[tip]) - along(&path[next])).abs() >= 8.3);
        }
        let center = along(&label.unwrap());
        assert!(
            path.iter()
                .all(|p| (along(p) - center).abs() >= 7.99 || (across(p) - column).abs() < 0.01)
        );
        assert!(
            path.windows(2)
                .all(|w| (along(&w[0]) - along(&w[1])).abs() > 0.001),
            "{direction}: {path:?}"
        );
    }
}

#[test]
fn mermaid_softening_a_bend_preserves_the_next_track() {
    let line = [
        (0., 0.),
        (0., 15.),
        (70., 15.),
        (70., 30.),
        (70., 45.),
        (20., 45.),
        (20., 60.),
    ];
    let bend = Bend {
        edge: 0,
        corner: 1,
        from: 9.,
        to: 26.,
    };
    let points = rounded_with_bends(&line, 4., &[bend]);
    assert_eq!(points[0], line[0]);
    assert_eq!(points[1], (0., 9.));
    assert!(points.contains(&(70., 26.)));
    // 下一个转弯仍需沿分配的轨道走，不能把两段连成一条长弧。
    assert!(points.windows(2).any(|w| w == [(66., 45.), (24., 45.)]));
    assert_eq!(points.last(), line.last());
}
