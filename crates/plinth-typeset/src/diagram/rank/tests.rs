//! 流程图分层布局的测试：子图框不与其他节点重叠、嵌套子图互相包含。

use plinth_markdown::mermaid::{self, Diagram};

use super::*;

/// 节点宽高取 60 × 24 逻辑像素，子图标题取 12 逻辑像素高，便于计算重叠。
fn plan(source: &str) -> (Flow, Plan) {
    let Some(Diagram::Flow(f)) = mermaid::parse(source) else {
        panic!("不是流程图");
    };
    let sizes = vec![(60.0, 24.0); f.nodes.len()];
    let titles = vec![12.0; f.groups.len()];
    let plan = layout(&f, &sizes, &[], &titles, 14.0, f.dir, &[]);
    (f, plan)
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[test]
fn subgraph_boxes_keep_other_nodes_out() {
    let (f, plan) = plan(
        "flowchart TB\n U --> S\n U --> A\n N --> S\n A --> P --> I\n I --> M & T & F & D & R & L\n\
             subgraph FE[前端]\n N\n end\n subgraph GO[运行时]\n S\n A\n P\n I\n end\n\
             subgraph EXT[外部]\n M\n T\n F\n end\n subgraph DS[存储]\n D\n R\n L\n end\n",
    );
    assert_eq!(f.groups.len(), 4);
    for (g, b) in plan.boxes.iter().enumerate() {
        for (h, c) in plan.boxes.iter().enumerate().skip(g + 1) {
            assert!(!overlap(*b, *c), "{g} 和 {h} 的框重叠了");
        }
        for (v, &(x, y)) in plan.centers.iter().enumerate() {
            let node = [x - 30.0, y - 12.0, x + 30.0, y + 12.0];
            let member = f.groups[g].members.contains(&v);
            assert_eq!(overlap(*b, node), member, "节点 {v} 和框 {g}");
        }
    }
}

#[test]
fn nested_subgraphs_sit_inside_each_other() {
    let (_, plan) = plan(
        "flowchart LR\n subgraph 外\n subgraph 内\n a --> b\n end\n b --> c\n end\n x --> a\n c --> y\n",
    );
    let (outer, inner) = (plan.boxes[0], plan.boxes[1]);
    assert!(outer[0] < inner[0] && outer[1] < inner[1]);
    assert!(outer[2] > inner[2] && outer[3] > inner[3]);
}

#[test]
fn break_cycles_and_assign_ranks_handle_loops_and_spans() {
    let Some(Diagram::Flow(f)) =
        mermaid::parse("flowchart TD\n  A --> B\n  B ----> C\n  C --> A\n")
    else {
        panic!("expected flowchart");
    };
    let (reversed, dag) = break_cycles(&f);
    assert_eq!(reversed.iter().filter(|&&r| r).count(), 1);
    let ranks = assign_ranks(f.nodes.len(), &dag);
    assert!(ranks[1] > ranks[0]);
    // `B ----> C` has 4 dashes -> span 2, so gap between B and C exceeds gap between A and B.
    assert!(ranks[2] - ranks[1] > ranks[1] - ranks[0], "{ranks:?}");
}

#[test]
fn single_track_feedback_straightens_forward_chain() {
    let (_, plan) = plan("flowchart TD\n  A --> B --> C --> A\n");
    let xs: Vec<f32> = plan.centers.iter().map(|&(x, _)| x).collect();
    assert!(
        (xs[0] - xs[1]).abs() < 0.05 && (xs[1] - xs[2]).abs() < 0.05,
        "{xs:?}"
    );
    assert!(plan.centers[0].1 < plan.centers[1].1 && plan.centers[1].1 < plan.centers[2].1);
}

#[test]
fn order_layers_reduces_bipartite_crossings() {
    let Some(Diagram::Flow(f)) = mermaid::parse("flowchart TD\n  A --> D\n  B --> C\n") else {
        panic!("expected flowchart");
    };
    let tree = Tree::new(&f);
    let (_, dag) = break_cycles(&f);
    let rank = assign_ranks(f.nodes.len(), &dag);
    let sizes = vec![(60.0, 24.0); f.nodes.len()];
    let input = LayoutInput {
        f: &f,
        sizes: &sizes,
        labels: &[],
        s: 14.0,
        vertical: true,
    };
    let graph = build_graph(&input, &rank, &dag, &tree);
    let layers = order_layers(&graph.vs, &tree, 0);
    let mut pos = vec![0.0; graph.vs.len()];
    for layer in &layers {
        for (k, &v) in layer.iter().enumerate() {
            pos[v] = k as f32;
        }
    }
    assert_eq!(crossings(&layers, &graph.vs, &pos), 0);
}

#[test]
fn mermaid_tree_centers_parents_over_children() {
    let (f, p) = plan("flowchart TD\n A --> B & C\n B --> D & E\n C --> F & G");
    for parent in 0..3 {
        let children: Vec<_> = f
            .edges
            .iter()
            .filter(|e| e.from == parent)
            .map(|e| p.centers[e.to].0)
            .collect();
        assert_eq!(children.len(), 2);
        let delta = p.centers[parent].0 - (children[0] + children[1]) * 0.5;
        assert!(delta.abs() < 0.1, "{parent}: {delta}");
    }
}

fn inversions(src: &str) -> usize {
    let (flow, plan) = plan(src);
    let mut count = 0;
    for (i, e) in flow.edges.iter().enumerate() {
        let a = plan.centers[e.from];
        let b = plan.centers[e.to];
        for f in &flow.edges[..i] {
            let c = plan.centers[f.from];
            let d = plan.centers[f.to];
            if a.1 == c.1 && b.1 == d.1 && (a.0 - c.0) * (b.0 - d.0) < 0. {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn mermaid_orders_real_endpoints_across_label_rows() {
    assert_eq!(
        inversions(
            "flowchart TB\nA\nB\nC\nD\nE\nF\nG\nH\nA --> F\nA --> G\nB --> E\nB --> G\nC --> E\nD --> F\nD --> H"
        ),
        0
    );
}

#[test]
fn mermaid_orders_both_sides_of_shared_targets() {
    assert_eq!(
        inversions(
            "flowchart TB\nW --> B\nN --> T\nN --> D\nB --> O\nT --> O\nD --> O\nW --> H\nN --> H\nH --> S"
        ),
        1
    );
}
