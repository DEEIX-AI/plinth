//! mermaid 解析的测试：流程图的形状与连线、状态图、时序图的事件、饼图、类图、实体关系图、
//! 思维导图、Git 提交图、甘特图，以及不受支持的图。

use super::*;

fn flow(source: &str) -> Flow {
    match parse(source) {
        Some(Diagram::Flow(flow)) => flow,
        other => panic!("{other:?}"),
    }
}

#[test]
fn flowchart_nodes_shapes_and_edges() {
    let f = flow(
        "flowchart LR\n  A[开始] --> B{判断?}\n  B -->|是| C([结束])\n  B -- 否 --> D[(库)] & E((圆))\n  C -.-> A\n  D ==> E --- F>旗]\n  %% 注释\n  subgraph 组 [一组]\n    G[/斜/] --x H[\\梯/]\n  end\n",
    );
    assert_eq!(f.dir, Dir::Right);
    let shape = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap().shape;
    let label = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap().label.clone();
    assert_eq!(label("A"), "开始");
    assert_eq!(shape("B"), Shape::Diamond);
    assert_eq!(shape("C"), Shape::Stadium);
    assert_eq!(shape("D"), Shape::Cylinder);
    assert_eq!(shape("E"), Shape::Circle);
    assert_eq!(shape("F"), Shape::Asym);
    assert_eq!(shape("G"), Shape::Lean);
    assert_eq!(shape("H"), Shape::TrapezoidDown);
    let edge = |a: &str, b: &str| {
        f.edges
            .iter()
            .find(|e| f.nodes[e.from].id == a && f.nodes[e.to].id == b)
            .unwrap_or_else(|| panic!("{a}->{b}: {:?}", f.edges))
            .clone()
    };
    assert_eq!(edge("B", "C").label, "是");
    assert_eq!(edge("B", "D").label, "否");
    assert_eq!(edge("B", "E").label, "否");
    assert_eq!(edge("C", "A").line, Line::Dotted);
    assert_eq!(edge("D", "E").line, Line::Thick);
    assert_eq!(edge("E", "F").head, Head::None);
    assert_eq!(edge("G", "H").head, Head::Cross);
    assert_eq!(f.groups.len(), 1);
    assert_eq!(f.groups[0].title, "一组");
    assert_eq!(f.groups[0].members.len(), 2);
}

#[test]
fn notes_keep_their_actors_names() {
    // 回归：`note` 后面多一个空格且参与者名是中文时，按小写副本的长度切分原文会切在字符中间，
    // 导致 panic。
    let Some(Diagram::Sequence(s)) = parse(
        "sequenceDiagram\n  note  over 中文: x\n  NOTE Left Of Bob: y\n  Note over 中文,Bob: z\n",
    ) else {
        panic!();
    };
    let names: Vec<&str> = s.actors.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(names, ["中文", "Bob"]);
    let notes: Vec<_> = s
        .events
        .iter()
        .map(|e| match e {
            Event::Note { side, actors, text } => (*side, *actors, text.as_str()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        notes,
        [
            (Side::Over, (0, 0), "x"),
            (Side::Left, (1, 1), "y"),
            (Side::Over, (0, 1), "z"),
        ]
    );
}

#[test]
fn extreme_packet_gantt_and_flowchart_inputs_are_bounded() {
    // packet-beta 超出上限的位范围不应触发溢出或 OOM。
    assert!(parse("packet-beta\n  4294967295: \"x\"\n").is_none());
    assert!(parse("packet-beta\n  0-100000000: \"x\"\n").is_none());

    // gantt 极大时长不应触发 i64 溢出。
    assert!(parse("gantt\n  a : 2024-01-01, 1e30y\n").is_none());

    // flowchart 极长连线被钳制到有界跨度。
    let dashes = "-".repeat(5_000);
    let Some(Diagram::Flow(flow)) = parse(&format!("graph TD\n  A {dashes}> B\n")) else {
        panic!("expected valid flowchart");
    };
    assert_eq!(flow.edges.len(), 1);
    assert!(flow.edges[0].span <= 16);
}

#[test]
fn flowchart_statement_separators_respect_headers_shapes_and_labels() {
    for separator in ["; ", ";\n", "\n"] {
        let f = flow(&format!("graph LR{separator}x0(($x_0$))-->A"));
        assert_eq!(f.dir, Dir::Right);
        assert_eq!(f.edges.len(), 1);
        assert_eq!(f.nodes[f.edges[0].from].id, "x0");
    }
    let f =
        flow(r#"flowchart LR; A["甲;乙"] -->|a;b| B[甲&nbsp;乙]; B --> C["甲#quot;乙"]; C --> D"#);
    assert_eq!(f.edges.len(), 3);
    assert_eq!(f.edges[0].label, "a;b");
    assert_eq!(f.nodes[0].label, "甲;乙");
    assert_eq!(f.nodes[1].label, "甲\u{a0}乙");
    assert_eq!(f.nodes[2].label, "甲\"乙");
}

#[test]
fn subgraph_id_and_direction_survive_forward_references() {
    let f = flow(
        "flowchart TD\nStart --> Cache\nsubgraph Cache[缓存]\ndirection RL\nA --> B\nend\nCache --> End",
    );
    let g = &f.groups[0];
    assert_eq!(g.dir, Some(Dir::Left));
    assert_eq!(g.id.as_deref(), Some("Cache"));
    assert_eq!(g.title, "缓存");
    assert_eq!(g.members.len(), 2);
    assert_eq!(f.dir, Dir::Down);
}

#[test]
fn context_keeps_roles_boundaries_and_relationships_and_rejects_incomplete_graphs() {
    let source = r#"C4Context
title 资料库
Person(p, "作者", "Smith, Joe (JR)")
Enterprise_Boundary(org, "团队") {
System(s, "库")
}
System_Ext(fs, "磁盘")
Rel(p, s, "写, 读")
Rel(s, fs, "存储", "HTTPS")"#;
    let Some(Diagram::Context(c)) = parse(source) else {
        panic!()
    };
    assert_eq!(c.title.as_deref(), Some("资料库"));
    assert_eq!(c.flow.nodes[0].label, "作者\nSmith, Joe (JR)");
    assert_eq!(
        c.roles,
        [
            (Role::Person, false),
            (Role::System, false),
            (Role::System, true)
        ]
    );
    assert_eq!(c.flow.groups[0].members, [1]);
    assert_eq!(c.flow.edges[0].label, "写, 读");
    assert_eq!(c.flow.edges[1].label, "存储\n[HTTPS]");
    assert_eq!(
        c.flow
            .edges
            .iter()
            .map(|e| (e.from, e.to, e.head))
            .collect::<Vec<_>>(),
        [(0, 1, Head::Arrow), (1, 2, Head::Arrow)]
    );
    for tail in [
        "Rel(p, missing, \"x\")",
        "Unknown(v, \"x\")",
        "Person(p, \"二\")",
        "System(s2, \"x)",
        "}",
        "Boundary(d,\"test\"){",
    ] {
        assert!(parse(&format!("{source}\n{tail}")).is_none(), "{tail}");
    }
}
