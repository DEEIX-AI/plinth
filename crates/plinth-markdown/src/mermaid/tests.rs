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

#[test]
fn state_diagram_parses_transitions_composites_and_pseudostates() {
    let f = flow(
        "stateDiagram-v2\n  direction LR\n  [*] --> Idle\n  state \"运行中\" as Active {\n    direction TB\n    [*] --> Busy\n    Busy --> Check : 校验\n    state Check <<choice>>\n  }\n  Idle --> Active : 启动\n  Active --> [*]\n  state Split <<fork>>\n",
    );
    assert_eq!(f.dir, Dir::Right);
    assert_eq!(f.groups.len(), 1);
    assert_eq!(f.groups[0].title, "运行中");
    assert_eq!(f.groups[0].dir, Some(Dir::Down));
    let shape = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap().shape;
    assert_eq!(shape("[*]start"), Shape::Start);
    assert_eq!(shape("[*]end"), Shape::End);
    assert_eq!(shape("Check"), Shape::Diamond);
    assert_eq!(shape("Split"), Shape::Bar);
    assert_eq!(shape("Idle"), Shape::Round);
}

#[test]
fn sequence_diagram_parses_actors_messages_activations_and_blocks() {
    let Some(Diagram::Sequence(s)) = parse(
        "sequenceDiagram\n  autonumber\n  title 登录流程\n  actor U as 用户\n  participant S as 服务\n  U->>+S: 请求\n  loop 重试\n    S-->>-U: 响应\n  end\n  U<<->>S: 双向\n  U-xS: 失败\n  U-)S: 异步\n  U->S: 直线\n",
    ) else {
        panic!("expected sequence diagram");
    };
    assert!(s.numbered);
    assert_eq!(s.title.as_deref(), Some("登录流程"));
    assert_eq!(s.actors.len(), 2);
    assert!(s.actors[0].person);
    assert!(!s.actors[1].person);
    assert_eq!(s.actors[0].label, "用户");
    assert!(matches!(
        &s.events[0],
        Event::Message {
            dotted: false,
            arrow: Arrow::Filled,
            activate: Some(true),
            ..
        }
    ));
    assert!(matches!(&s.events[1], Event::Begin(k, lbl) if k == "loop" && lbl == "重试"));
    assert!(matches!(
        &s.events[2],
        Event::Message {
            dotted: true,
            arrow: Arrow::Filled,
            activate: Some(false),
            ..
        }
    ));
    assert!(matches!(&s.events[3], Event::End));
    assert!(matches!(&s.events[4], Event::Message { both: true, .. }));
    assert!(matches!(
        &s.events[5],
        Event::Message {
            arrow: Arrow::Cross,
            ..
        }
    ));
    assert!(matches!(
        &s.events[6],
        Event::Message {
            arrow: Arrow::Open,
            ..
        }
    ));
    assert!(matches!(
        &s.events[7],
        Event::Message {
            arrow: Arrow::Plain,
            ..
        }
    ));
}

#[test]
fn pie_diagram_parses_slices_show_data_and_rejects_non_finite() {
    let Some(Diagram::Pie(p)) = parse(
        "pie showData title 占比\n  \"甲\" : 30\n  \"乙\" : 70.5\n  \"负\" : -1\n  \"无穷\" : inf\n  \"非数\" : NaN\n",
    ) else {
        panic!("expected pie diagram");
    };
    assert!(p.show_data);
    assert_eq!(p.title.as_deref(), Some("占比"));
    assert_eq!(p.slices.len(), 2);
    assert_eq!(p.slices[0].0, "甲");
    assert!((p.slices[0].1 - 30.0).abs() < 1e-9);
    assert_eq!(p.slices[1].0, "乙");
    assert!((p.slices[1].1 - 70.5).abs() < 1e-9);
}

#[test]
fn class_diagram_parses_members_generics_namespaces_and_relations() {
    let Some(Diagram::Class(c)) = parse(
        "classDiagram\n  direction LR\n  namespace Core {\n    class Repo~T~ {\n      <<interface>>\n      +int count$\n      +save(item) *\n    }\n    class Store[\"存储器\"]\n  }\n  Repo <|.. Store : 实现\n  Store \"1\" *-- \"*\" Item : 包含\n  Store o-- Cache\n",
    ) else {
        panic!("expected class diagram");
    };
    assert_eq!(c.dir, Dir::Right);
    assert_eq!(c.groups.len(), 1);
    assert_eq!(c.groups[0].title, "Core");
    assert_eq!(c.classes[0].label, "Repo<T>");
    assert_eq!(c.classes[0].annotation.as_deref(), Some("interface"));
    assert_eq!(c.classes[0].attributes, ["+int count"]);
    assert_eq!(c.classes[0].methods, ["+save(item)"]);
    assert_eq!(c.classes[1].label, "存储器");
    assert!(c.relations[0].dotted);
    assert_eq!(c.relations[0].from_end, End::Triangle);
    assert_eq!(c.relations[1].from_end, End::Diamond);
    assert_eq!(c.relations[1].from_card, "1");
    assert_eq!(c.relations[1].to_card, "*");
    assert_eq!(c.relations[2].from_end, End::OpenDiamond);
}

#[test]
fn er_diagram_parses_entities_attributes_and_cardinalities() {
    let Some(Diagram::Er(er)) = parse(
        "erDiagram\n  direction RL\n  USER {\n    int id PK \"主键\"\n    string email UK, FK\n  }\n  USER ||--o{ ORDER : places\n  ORDER |o..|{ ITEM : contains\n",
    ) else {
        panic!("expected er diagram");
    };
    assert_eq!(er.dir, Dir::Left);
    assert_eq!(er.entities.len(), 3);
    assert_eq!(er.entities[0].attributes.len(), 2);
    assert_eq!(er.entities[0].attributes[0].keys, "PK");
    assert_eq!(er.entities[0].attributes[0].comment, "主键");
    assert_eq!(er.entities[0].attributes[1].keys, "UK, FK");
    assert_eq!(er.links[0].from_card, Card::ExactlyOne);
    assert_eq!(er.links[0].to_card, Card::ZeroOrMore);
    assert!(er.links[0].identifying);
    assert_eq!(er.links[1].from_card, Card::ZeroOrOne);
    assert_eq!(er.links[1].to_card, Card::OneOrMore);
    assert!(!er.links[1].identifying);
}

#[test]
fn mindmap_parses_indentation_hierarchy_and_shapes() {
    let Some(Diagram::Mindmap(m)) = parse(
        "mindmap\n  root((中心))\n    ::icon(fa fa-book)\n    A[矩形]:::cls\n      B(圆角)\n      C))爆炸((\n      D)云朵(\n      E{{六边}}\n      纯文本\n",
    ) else {
        panic!("expected mindmap");
    };
    assert_eq!(m.nodes.len(), 7);
    assert_eq!(m.nodes[0].parent, None);
    assert_eq!(m.nodes[0].shape, MindShape::Circle);
    assert_eq!(m.nodes[0].label, "中心");
    assert_eq!(m.nodes[1].parent, Some(0));
    assert_eq!(m.nodes[1].shape, MindShape::Rect);
    assert_eq!(m.nodes[2].shape, MindShape::Round);
    assert_eq!(m.nodes[3].shape, MindShape::Bang);
    assert_eq!(m.nodes[4].shape, MindShape::Cloud);
    assert_eq!(m.nodes[5].shape, MindShape::Hexagon);
    assert_eq!(m.nodes[6].shape, MindShape::Plain);
    assert_eq!(m.nodes[6].label, "纯文本");
    assert!(parse("mindmap\n  ::icon(x)\n").is_none());
}

#[test]
fn git_graph_parses_branches_merges_cherry_picks_and_ordering() {
    let Some(Diagram::Git(g)) = parse(
        "gitGraph TB:\n  commit id: \"c1\"\n  branch feat order: -1\n  commit id: \"f1\" type: HIGHLIGHT\n  branch bad order: NaN\n  commit type: REVERSE\n  checkout main\n  merge feat tag: \"v1.0\"\n  cherry-pick id: \"f1\" tag: \"cp\"\n",
    ) else {
        panic!("expected git graph");
    };
    assert_eq!(g.dir, Dir::Down);
    assert_eq!(g.branches, ["feat", "main", "bad"]);
    assert_eq!(g.commits.len(), 5);
    assert_eq!(g.commits[1].kind, CommitKind::Highlight);
    assert_eq!(g.commits[2].kind, CommitKind::Reverse);
    assert_eq!(g.commits[3].kind, CommitKind::Merge);
    assert_eq!(g.commits[3].parents.len(), 2);
    assert_eq!(g.commits[3].tag.as_deref(), Some("v1.0"));
    assert_eq!(g.commits[4].kind, CommitKind::CherryPick);
    assert_eq!(g.commits[4].picked, Some(1));
}

#[test]
fn gantt_parses_sections_after_until_durations_and_format_time() {
    let Some(Diagram::Gantt(g)) = parse(
        "gantt\n  title 计划\n  dateFormat YYYY-MM-DD\n  axisFormat %Y/%m\n  section 设计\n    评审 : done, d1, 2026-01-01, 2d\n    开发 : active, crit, d2, after d1, 3d\n    里程碑 : milestone, m1, after d2, 0d\n    收尾 : 2026-01-01, until m1\n",
    ) else {
        panic!("expected gantt diagram");
    };
    assert_eq!(g.title.as_deref(), Some("计划"));
    assert_eq!(g.sections, ["设计"]);
    assert_eq!(g.axis.as_deref(), Some("%Y/%m"));
    assert_eq!(g.tasks.len(), 4);
    assert!(g.tasks[0].done);
    assert!(g.tasks[1].active && g.tasks[1].crit);
    assert!(g.tasks[2].milestone);
    assert_eq!(g.tasks[1].start, g.tasks[0].end);
    assert_eq!(g.tasks[3].end, g.tasks[2].start);
    let next_month = month_start(g.tasks[0].start, 1);
    assert_eq!(format_time(next_month, "%Y-%m-%d"), "2026-02-01");
}

#[test]
fn sankey_parses_rfc4180_csv_and_ignores_invalid_rows() {
    let Some(Diagram::Sankey(sk)) = parse(
        "sankey-beta\n  \"A,1\", B, 10\n  \"A,1\", \"A,1\", 5\n  B, C, -3\n  B, C, NaN\n  B, \"C\"\"2\", 4.5\n",
    ) else {
        panic!("expected sankey diagram");
    };
    assert_eq!(sk.nodes, ["A,1", "B", "C\"2"]);
    assert_eq!(sk.links.len(), 2);
    assert!((sk.links[1].value - 4.5).abs() < 1e-9);
    assert!(parse("sankey-beta\n  A, A, 5\n").is_none());
}

#[test]
fn xychart_parses_categories_ranges_horizontal_and_series() {
    let Some(Diagram::XyChart(xy)) = parse(
        "xychart-beta horizontal\n  title 营收\n  x-axis 月份 [\"1月\", \"2月,新\", \"3月\"]\n  y-axis 金额 100 --> 0\n  bar 去年 [10, 20, NaN, 30]\n  line 今年 [15, 25, 35]\n",
    ) else {
        panic!("expected xychart diagram");
    };
    assert!(xy.horizontal);
    assert_eq!(xy.title.as_deref(), Some("营收"));
    assert_eq!(xy.x_label.as_deref(), Some("月份"));
    assert_eq!(
        xy.x_axis,
        XyAxis::Categories(vec!["1月".into(), "2月,新".into(), "3月".into()])
    );
    assert_eq!(xy.y_range, Some((0.0, 100.0)));
    assert_eq!(xy.series.len(), 2);
    assert_eq!(xy.series[0].kind, XySeriesKind::Bar);
    assert_eq!(xy.series[0].values, [10.0, 20.0, 30.0]);
    assert_eq!(xy.series[1].kind, XySeriesKind::Line);
    assert!(parse("xychart-beta\n  x-axis [a, b]\n").is_none());
}

#[test]
fn quadrant_parses_axes_labels_points_and_clamps_coords() {
    let Some(Diagram::Quadrant(q)) = parse(
        "quadrantChart\n  title 优先级\n  x-axis 低 --> 高\n  y-axis 小 --> 大\n  quadrant-1 优先做\n  A: [1.5, -0.2]\n  B: [NaN, 0.5]\n",
    ) else {
        panic!("expected quadrant diagram");
    };
    assert_eq!(q.title.as_deref(), Some("优先级"));
    assert_eq!(q.x_left, "低");
    assert_eq!(q.x_right, "高");
    assert_eq!(q.labels[0], "优先做");
    assert_eq!(q.points.len(), 1);
    assert!((q.points[0].x - 1.0).abs() < 1e-9);
    assert!(q.points[0].y.abs() < 1e-9);
}

#[test]
fn timeline_parses_sections_periods_and_continuation_events() {
    let Some(Diagram::Timeline(tl)) = parse(
        "timeline\n  title 里程碑\n  section 早期\n    2024 : 立项 : 原型\n         : 內测\n  section 成熟\n    2025 : 发布\n",
    ) else {
        panic!("expected timeline diagram");
    };
    assert_eq!(tl.title.as_deref(), Some("里程碑"));
    assert_eq!(tl.sections.len(), 2);
    assert_eq!(tl.sections[0].title.as_deref(), Some("早期"));
    assert_eq!(tl.sections[0].periods[0].label, "2024");
    assert_eq!(tl.sections[0].periods[0].events, ["立项", "原型", "內测"]);
    assert_eq!(tl.sections[1].periods[0].events, ["发布"]);
}

#[test]
fn kanban_parses_columns_cards_and_strips_metadata() {
    let Some(Diagram::Kanban(kb)) = parse(
        "kanban\n  todo[待办]:::col\n    c1[任务一]@{ assigned: \"a\" }\n    c2(任务二)@{\n      priority: high\n    }\n  done[完成]\n    c3[任务三]\n",
    ) else {
        panic!("expected kanban diagram");
    };
    assert_eq!(kb.columns.len(), 2);
    assert_eq!(kb.columns[0].title, "待办");
    assert_eq!(kb.columns[0].cards, ["任务一", "任务二"]);
    assert_eq!(kb.columns[1].title, "完成");
    assert_eq!(kb.columns[1].cards, ["任务三"]);
}

#[test]
fn radar_parses_axes_positional_and_keyed_curves_and_options() {
    let Some(Diagram::Radar(r)) = parse(
        "radar-beta\n  title 能力\n  axis a[\"速度\"], b[\"稳定\"], c[\"易用\"]\n  curve p[\"方案A\"]{1, 2, 3}\n  curve q[\"方案B\"]{c: 9, a: 4}\n  min 0\n  max 10\n  ticks 20\n  graticule circle\n  showLegend false\n",
    ) else {
        panic!("expected radar diagram");
    };
    assert_eq!(r.title.as_deref(), Some("能力"));
    assert_eq!(r.axes.len(), 3);
    assert_eq!(r.curves[0].values, [1.0, 2.0, 3.0]);
    assert_eq!(r.curves[1].values, [4.0, 0.0, 9.0]);
    assert_eq!(r.ticks, 12);
    assert!(r.circle);
    assert!(!r.show_legend);
    assert!(parse("radar-beta\n  axis a, b\n  curve p{1, 2}\n").is_none());
}

#[test]
fn packet_parses_explicit_ranges_relative_widths_and_title() {
    let Some(Diagram::Packet(pkt)) =
        parse("packet-beta\n  title 报文头\n  0-7: \"版本\"\n  +8: \"类型\"\n  16: \"标志\"\n")
    else {
        panic!("expected packet diagram");
    };
    assert_eq!(pkt.title.as_deref(), Some("报文头"));
    assert_eq!(pkt.fields.len(), 3);
    assert_eq!((pkt.fields[0].start, pkt.fields[0].end), (0, 7));
    assert_eq!((pkt.fields[1].start, pkt.fields[1].end), (8, 15));
    assert_eq!((pkt.fields[2].start, pkt.fields[2].end), (16, 16));
}

#[test]
fn front_matter_title_and_unsupported_kinds() {
    let Some(Diagram::Pie(p)) = parse("---\ntitle: \"全局标题\"\n---\npie\n  \"A\" : 1\n")
    else {
        panic!("expected pie diagram");
    };
    assert_eq!(p.title.as_deref(), Some("全局标题"));

    for kind in ["journey", "requirementDiagram", "block-beta"] {
        assert_eq!(
            parse(&format!("{kind}\n  title x\n")),
            Some(Diagram::Unsupported(kind.to_owned()))
        );
    }
    assert!(parse("unknownDiagram\n  A --> B\n").is_none());
}

#[test]
fn all_diagram_parsers_enforce_size_limits() {
    use std::fmt::Write;

    let mut fc_nodes = String::from("flowchart TD\n");
    for i in 0..=MAX_NODES {
        writeln!(fc_nodes, "  N{i}").unwrap();
    }
    assert!(parse(&fc_nodes).is_none(), "flowchart nodes");

    let mut fc_edges = String::from("flowchart TD\n");
    for i in 0..=MAX_EDGES {
        writeln!(fc_edges, "  A --> B{i}").unwrap();
    }
    assert!(parse(&fc_edges).is_none(), "flowchart edges");

    let mut st = String::from("stateDiagram-v2\n");
    for i in 0..=MAX_EDGES {
        writeln!(st, "  S{i} --> T").unwrap();
    }
    assert!(parse(&st).is_none(), "state edges");

    let mut cls = String::from("classDiagram\n");
    for i in 0..=MAX_NODES {
        writeln!(cls, "  class C{i}").unwrap();
    }
    assert!(parse(&cls).is_none(), "class count");

    let mut er = String::from("erDiagram\n");
    for i in 0..=MAX_NODES {
        writeln!(er, "  E{i}").unwrap();
    }
    assert!(parse(&er).is_none(), "er entities");

    let mut seq_actors = String::from("sequenceDiagram\n");
    for i in 0..=MAX_NODES {
        writeln!(seq_actors, "  participant P{i}").unwrap();
    }
    assert!(parse(&seq_actors).is_none(), "sequence actors");

    let mut seq_events = String::from("sequenceDiagram\n");
    for i in 0..=MAX_EVENTS {
        writeln!(seq_events, "  A->>B: m{i}").unwrap();
    }
    assert!(parse(&seq_events).is_none(), "sequence events");

    let mut pie_src = String::from("pie\n");
    for i in 0..=MAX_NODES {
        writeln!(pie_src, "  \"S{i}\" : 1").unwrap();
    }
    assert!(parse(&pie_src).is_none(), "pie slices");

    let mut gantt_src = String::from("gantt\n  dateFormat YYYY-MM-DD\n");
    for i in 0..=MAX_NODES {
        writeln!(gantt_src, "  t{i} : 2026-01-01, 1d").unwrap();
    }
    assert!(parse(&gantt_src).is_none(), "gantt tasks");

    let mut git_src = String::from("gitGraph\n");
    for i in 0..=MAX_EVENTS {
        writeln!(git_src, "  commit id: \"c{i}\"").unwrap();
    }
    assert!(parse(&git_src).is_none(), "git commits");

    let mut git_br = String::from("gitGraph\n");
    for i in 0..=MAX_NODES {
        writeln!(git_br, "  branch b{i}").unwrap();
    }
    assert!(parse(&git_br).is_none(), "git branches");

    let mut mm = String::from("mindmap\n");
    for i in 0..=MAX_NODES {
        writeln!(mm, "  node{i}").unwrap();
    }
    assert!(parse(&mm).is_none(), "mindmap nodes");

    let mut sk = String::from("sankey-beta\n");
    for i in 0..=MAX_EDGES {
        writeln!(sk, "  A, B{i}, 1").unwrap();
    }
    assert!(parse(&sk).is_none(), "sankey links");

    let mut xy_series = String::from("xychart-beta\n");
    for _ in 0..=32 {
        writeln!(xy_series, "  bar [1]").unwrap();
    }
    assert!(parse(&xy_series).is_none(), "xychart series");

    let mut xy_pts = String::from("xychart-beta\n  bar [");
    for i in 0..=MAX_EVENTS {
        if i > 0 {
            xy_pts.push(',');
        }
        write!(xy_pts, "{i}").unwrap();
    }
    xy_pts.push_str("]\n");
    assert!(parse(&xy_pts).is_none(), "xychart points");

    let mut qd = String::from("quadrantChart\n");
    for i in 0..=MAX_NODES {
        writeln!(qd, "  P{i}: [0.5, 0.5]").unwrap();
    }
    assert!(parse(&qd).is_none(), "quadrant points");

    let mut tl = String::from("timeline\n");
    for i in 0..=MAX_NODES {
        writeln!(tl, "  Y{i} : e").unwrap();
    }
    assert!(parse(&tl).is_none(), "timeline periods");

    let mut tl_ev = String::from("timeline\n  2026 : e0\n");
    for i in 1..=MAX_EVENTS {
        writeln!(tl_ev, "       : e{i}").unwrap();
    }
    assert!(parse(&tl_ev).is_none(), "timeline events");

    let mut kb_cols = String::from("kanban\n");
    for i in 0..=MAX_NODES {
        writeln!(kb_cols, "  c{i}[C{i}]").unwrap();
    }
    assert!(parse(&kb_cols).is_none(), "kanban columns");

    let mut kb_cards = String::from("kanban\n  todo[Todo]\n");
    for i in 0..=MAX_EVENTS {
        writeln!(kb_cards, "    t{i}[T{i}]").unwrap();
    }
    assert!(parse(&kb_cards).is_none(), "kanban cards");

    let mut rd_axes = String::from("radar-beta\n  axis ");
    for i in 0..=64 {
        if i > 0 {
            rd_axes.push(',');
        }
        write!(rd_axes, "a{i}").unwrap();
    }
    rd_axes.push_str("\n  curve c{1, 2, 3}\n");
    assert!(parse(&rd_axes).is_none(), "radar axes");

    let mut rd_curves = String::from("radar-beta\n  axis a, b, c\n");
    for i in 0..=32 {
        writeln!(rd_curves, "  curve c{i}{{1, 2, 3}}").unwrap();
    }
    assert!(parse(&rd_curves).is_none(), "radar curves");

    let mut pkt = String::from("packet-beta\n");
    for i in 0..=MAX_NODES {
        writeln!(pkt, "  {}: \"f{i}\"", i % 32).unwrap();
    }
    assert!(parse(&pkt).is_none(), "packet fields");

    let mut c4_nodes = String::from("C4Context\n");
    for i in 0..=MAX_NODES {
        writeln!(c4_nodes, "  System(s{i}, \"S{i}\")").unwrap();
    }
    assert!(parse(&c4_nodes).is_none(), "c4 nodes");

    let mut c4_rels = String::from("C4Context\n  System(a, \"A\")\n  System(b, \"B\")\n");
    for i in 0..=MAX_EDGES {
        writeln!(c4_rels, "  Rel(a, b, \"r{i}\")").unwrap();
    }
    assert!(parse(&c4_rels).is_none(), "c4 relations");

    let mut fc_groups = String::from("flowchart TD\n");
    for i in 0..=MAX_NODES {
        writeln!(fc_groups, "  subgraph G{i}").unwrap();
    }
    assert_eq!(
        parse_detailed(&fc_groups),
        Err(ParseError::LimitExceeded),
        "flowchart groups"
    );

    let mut cls_members = String::from("classDiagram\n  class Big {\n");
    for i in 0..=1000 {
        writeln!(cls_members, "    +int f{i}").unwrap();
    }
    cls_members.push_str("  }\n");
    assert_eq!(
        parse_detailed(&cls_members),
        Err(ParseError::LimitExceeded),
        "class members"
    );

    let mut er_attrs = String::from("erDiagram\n  BIG {\n");
    for i in 0..=1000 {
        writeln!(er_attrs, "    int c{i}").unwrap();
    }
    er_attrs.push_str("  }\n");
    assert_eq!(
        parse_detailed(&er_attrs),
        Err(ParseError::LimitExceeded),
        "er attributes"
    );
}

#[test]
fn parse_detailed_reports_distinct_error_reasons() {
    assert_eq!(parse_detailed("  \n%% comment\n"), Err(ParseError::Empty));
    assert_eq!(
        parse_detailed("---\ntitle: only\n---\n"),
        Err(ParseError::Empty)
    );
    assert_eq!(
        parse_detailed("flowchar LR\n  A --> B\n"),
        Err(ParseError::UnknownKind("flowchar".to_owned()))
    );
    assert_eq!(
        parse_detailed("journey\n  title x\n"),
        Err(ParseError::Unsupported("journey".to_owned()))
    );
    assert_eq!(
        parse_detailed("flowchart TD\n"),
        Err(ParseError::InvalidSyntax)
    );
    assert_eq!(
        parse_detailed("classDiagram\n"),
        Err(ParseError::InvalidSyntax)
    );
    assert_eq!(
        parse_detailed("sequenceDiagram\n"),
        Err(ParseError::InvalidSyntax)
    );
    assert_eq!(parse_detailed("pie\n"), Err(ParseError::InvalidSyntax));
    assert_eq!(
        parse_detailed("packet-beta\n  0-7: \"ok\"\n  0-100000000: \"bad\"\n"),
        Err(ParseError::LimitExceeded)
    );
    assert_eq!(
        parse_detailed("radar-beta\n  axis a, b\n  curve p{1, 2}\n"),
        Err(ParseError::InvalidSyntax)
    );
    assert_eq!(
        parse_detailed("C4Context\n  System(a, \"A\")\n  Rel(a, missing, \"x\")\n"),
        Err(ParseError::InvalidSyntax)
    );
    assert_eq!(
        parse_detailed("packet-beta\n  4294967295: \"x\"\n"),
        Err(ParseError::LimitExceeded)
    );

    let mut too_many = String::from("pie\n");
    for i in 0..=MAX_NODES {
        too_many.push_str(&format!("  \"S{i}\" : 1\n"));
    }
    assert_eq!(parse_detailed(&too_many), Err(ParseError::LimitExceeded));

    let mut wide_chain = String::from("flowchart LR\n  ");
    for i in 0..=MAX_NODES {
        if i > 0 {
            wide_chain.push_str(" & ");
        }
        wide_chain.push_str(&format!("N{i}"));
    }
    assert_eq!(parse_detailed(&wide_chain), Err(ParseError::LimitExceeded));
}

#[test]
fn flowchart_and_state_parse_classdef_class_style_and_inline_classes() {
    let f = flow(
        "flowchart LR\n  A[起点]:::hot --> B[终点]\n  class B cool\n  style B fill:#123456,stroke:none,font-weight:bold\n  classDef default fill:#eee,color:#111\n  classDef hot fill:#f00,stroke:#333,color:white\n  classDef cool fill:rgb(10, 20, 30),stroke:orange\n",
    );
    let node = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node("A").style.fill, Some([0xff, 0x00, 0x00]));
    assert_eq!(node("A").style.stroke, Some([0x33, 0x33, 0x33]));
    assert_eq!(node("A").style.color, Some([0xff, 0xff, 0xff]));
    // Inline `style` overrides class `fill` while keeping class `stroke` (since `stroke:none` is ignored)
    // and inheriting default `color`.
    assert_eq!(node("B").style.fill, Some([0x12, 0x34, 0x56]));
    assert_eq!(node("B").style.stroke, Some([0xff, 0xa5, 0x00]));
    assert_eq!(node("B").style.color, Some([0x11, 0x11, 0x11]));

    let st = flow(
        "stateDiagram-v2\n  Idle:::ready --> Run\n  class Run done;\n  classDef ready fill:lightgreen,stroke:#080;\n  classDef done,extra fill:#010203;\n  class Idle extra;\n",
    );
    let idle = st.nodes.iter().find(|n| n.id == "Idle").unwrap();
    let run = st.nodes.iter().find(|n| n.id == "Run").unwrap();
    assert_eq!(idle.style.fill, Some([0x01, 0x02, 0x03]));
    assert_eq!(idle.style.stroke, Some([0x00, 0x88, 0x00]));
    assert_eq!(run.style.fill, Some([0x01, 0x02, 0x03]));

    let multi = flow(
        "flowchart LR\n  A --> B\n  classDef c1,c2 fill:#112233,stroke:#445566;\n  classDef c3 color:#abcdef;\n  class A,B c1,c3;\n",
    );
    let node_a = multi.nodes.iter().find(|n| n.id == "A").unwrap();
    let node_b = multi.nodes.iter().find(|n| n.id == "B").unwrap();
    assert_eq!(node_a.style.fill, Some([0x11, 0x22, 0x33]));
    assert_eq!(node_a.style.stroke, Some([0x44, 0x55, 0x66]));
    assert_eq!(node_a.style.color, Some([0xab, 0xcd, 0xef]));
    assert_eq!(node_b.style.color, Some([0xab, 0xcd, 0xef]));
}

#[test]
fn frontmatter_title_is_preserved_across_all_diagram_types_and_unquoted() {
    let cases = [
        "flowchart LR\n  A --> B\n",
        "stateDiagram-v2\n  A --> B\n",
        "classDiagram\n  class A\n",
        "erDiagram\n  USER\n",
        "mindmap\n  root\n    child\n",
        "gitGraph\n  commit\n",
        "sankey-beta\n  A, B, 5\n",
        "kanban\n  todo[待办]\n    c1[任务]\n",
        "pie\n  \"A\" : 1\n",
        "sequenceDiagram\n  A->>B: hi\n",
    ];
    for raw_title in ["发布流程", "\"发布流程\"", "'发布流程'"] {
        for body in cases {
            let src = format!("---\ntitle: {raw_title}\n---\n{body}");
            let parsed = parse(&src).unwrap_or_else(|| panic!("failed to parse: {src}"));
            let title = match parsed {
                Diagram::Flow(f) => f.title,
                Diagram::Class(c) => c.title,
                Diagram::Er(e) => e.title,
                Diagram::Mindmap(m) => m.title,
                Diagram::Git(g) => g.title,
                Diagram::Sankey(sk) => sk.title,
                Diagram::Kanban(kb) => kb.title,
                Diagram::Pie(p) => p.title,
                Diagram::Sequence(s) => s.title,
                other => panic!("unexpected diagram: {other:?}"),
            };
            assert_eq!(title.as_deref(), Some("发布流程"), "{src}");
        }
    }

    let Some(Diagram::Flow(f)) =
        parse("---\ntitle: '发布 &amp; 归档'\n---\nflowchart LR\n  A --> B\n")
    else {
        panic!("expected flowchart");
    };
    assert_eq!(f.title.as_deref(), Some("发布 & 归档"));
}

#[test]
fn flow_style_rejects_non_ascii_hex_colors_without_panicking() {
    let src = "flowchart TD\n  A[Start] --> B[End]\n  style A fill:#中中,stroke:#中中ab\n";
    let Diagram::Flow(flow) = parse_detailed(src).expect("should parse without panicking") else {
        panic!("expected flowchart");
    };
    let node = flow.nodes.iter().find(|n| n.id == "A").unwrap();
    assert_eq!(node.style.fill, None);
    assert_eq!(node.style.stroke, None);
}

#[test]
fn pie_title_requires_keyword_boundary() {
    let Diagram::Pie(pie) = parse("pie\n  titles : 10\n  titled : 5\n").unwrap() else {
        panic!("expected pie");
    };
    assert_eq!(pie.title, None);
    assert_eq!(
        pie.slices,
        vec![("titles".to_owned(), 10.0), ("titled".to_owned(), 5.0)]
    );

    let Diagram::Pie(header) = parse("pie title 总览\n  \"A\" : 1\n").unwrap() else {
        panic!("expected pie");
    };
    assert_eq!(header.title.as_deref(), Some("总览"));

    let Diagram::Pie(body) = parse("pie\n  title 总览\n  \"A\" : 1\n").unwrap() else {
        panic!("expected pie");
    };
    assert_eq!(body.title.as_deref(), Some("总览"));
}

#[test]
fn c4_rejects_excessive_flat_boundaries() {
    let mut src = String::from("C4Context\n");
    for i in 0..=MAX_NODES {
        src.push_str(&format!("  Boundary(b{i}, \"B{i}\") {{\n  }}\n"));
    }
    assert_eq!(parse_detailed(&src), Err(ParseError::LimitExceeded));
}

#[test]
fn state_classes_are_distinct_from_transition_and_node_labels() {
    let f = flow(
        "stateDiagram-v2\nA:::hot --> B:::hot:::cool : finish: ok\nC:::hot : title\nD:::hot\nclassDef hot fill:#f00\nclassDef cool stroke:#00f\n",
    );
    for id in ["A", "B", "C", "D"] {
        let node = f.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.style.fill, Some([255, 0, 0]), "{id}");
        if id == "B" {
            assert_eq!(node.style.stroke, Some([0, 0, 255]));
        }
        if id == "C" {
            assert_eq!(node.label, "title");
        }
    }
    assert_eq!(f.edges[0].label, "finish: ok");
}

#[test]
fn flow_edge_ids_do_not_create_nodes() {
    let f = flow(
        "flowchart LR\nroute@{ animate: true }\nA route@==>|go| B return_2@--> C\nreturn_2@{ curve: linear }\nclass route active",
    );
    assert_eq!(
        f.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        ["A", "B", "C"]
    );
    assert_eq!(
        f.edges.iter().map(|e| (e.from, e.to)).collect::<Vec<_>>(),
        [(0, 1), (1, 2)]
    );
    assert_eq!(f.edges[0].line, Line::Thick);
    assert_eq!(f.edges[0].label, "go");
}

#[test]
fn flow_multiline_markdown_keeps_labels_and_recovers_on_unclosed_input() {
    let f = flow(
        r#"flowchart LR
A["`第一行
第二行`"] --> B("`one
two`"); B --> C
D["`unfinished
E --> F
G["`valid`"] --> H"#,
    );
    assert_eq!(f.nodes[0].label, "第一行\n第二行");
    assert_eq!(f.nodes[1].label, "one\ntwo");
    assert_eq!(
        f.edges
            .iter()
            .map(|e| (f.nodes[e.from].id.as_str(), f.nodes[e.to].id.as_str()))
            .collect::<Vec<_>>(),
        [("A", "B"), ("B", "C"), ("E", "F"), ("G", "H")]
    );
}

#[test]
fn flow_extended_shapes_keep_labels_and_edges() {
    let f = flow(
        r#"flowchart LR
A@{ shape: cyl, label: "Cache, v2 } ; ok" } --> B@{ label: "Next", shape: unknown } --> C
C@{ shape: diam }"#,
    );
    assert_eq!(f.nodes.len(), 3);
    assert_eq!(f.edges.len(), 2);
    assert_eq!(f.nodes[0].shape, Shape::Cylinder);
    assert_eq!(f.nodes[0].label, "Cache, v2 } ; ok");
    assert_eq!(f.nodes[1].label, "Next");
    assert_eq!(f.nodes[1].shape, Shape::Rect);
    assert_eq!(f.nodes[2].shape, Shape::Diamond);
    assert_eq!(f.nodes[2].label, "C");
}

#[test]
fn mermaid_flow_continues_plain_arrows_across_lines() {
    for input in [
        "A -->\n B --> C",
        "A\n --> B --> C",
        "A -->\n %% note\n B -->\n C",
    ] {
        let f = flow(&format!("flowchart TD\n{input}"));
        let edges: Vec<_> = f
            .edges
            .iter()
            .map(|e| (f.nodes[e.from].id.as_str(), f.nodes[e.to].id.as_str()))
            .collect();
        assert_eq!(edges, [("A", "B"), ("B", "C")]);
    }
    for stop in [";", "\n;", "\n style A fill:#fff\n", "|label|\n"] {
        let f = flow(&format!("flowchart TD\n A -->{stop} B --> C"));
        assert_eq!(f.edges.len(), 1);
        assert_eq!(f.nodes[f.edges[0].from].id, "B");
    }
}

#[test]
fn architecture_resolves_services_ports_alignment_and_nested_groups() {
    let body = r#"
group team(cloud)[团队]
group store(database)[存储] in team
service db("SQL")[库] in store; service cache(disk)["缓存]; 备用"] in store
junction out
align column db cache
db{group}:R <-[TCP: 443]-> L:out
cache:B -- T:db
"#;
    for name in ["architecture-beta", "architecture"] {
        let Some(Diagram::Architecture(g)) = parse(&format!("{name}{body}")) else {
            panic!("{name}")
        };
        assert_eq!(g.nodes[2].parent, Some(1));
        assert_eq!(g.nodes[3].label, "缓存]; 备用");
        assert_eq!(g.align[0].nodes, [2, 3]);
        assert!(!g.align[0].row);
        let e = &g.edges[0];
        assert_eq!(e.label, "TCP: 443");
        assert_eq!((e.from.side, e.to.side), (Dir::Right, Dir::Left));
        assert!(e.from.group && e.from.arrow && e.to.arrow);
    }
}

#[test]
fn architecture_rejects_invalid_references_and_bounds_work() {
    for body in [
        "service a in unknown",
        "service a\nservice a",
        "junction a\na:L -- L:a",
        "service a\na:T -- B:b",
        "group g\nservice a in g\nservice b in g\na{group}:L -- R:b",
        "service a\nalign row a a",
        "service a[\"unclosed]",
    ] {
        assert_eq!(
            parse_detailed(&format!("architecture-beta\n{body}")),
            Err(ParseError::InvalidSyntax),
            "{body}"
        );
    }
    let mut src = String::from("architecture\ngroup g0\n");
    for i in 1..=32 {
        src.push_str(&format!("group g{i} in g{}\n", i - 1));
    }
    assert_eq!(parse_detailed(&src), Err(ParseError::LimitExceeded));
    let edges = "a:R -- L:b\n".repeat(MAX_EDGES + 1);
    assert_eq!(
        parse_detailed(&format!("architecture\nservice a\nservice b\n{edges}")),
        Err(ParseError::LimitExceeded)
    );
}

#[test]
fn link_styles_merge_by_edge_index_and_reject_unsafe_properties() {
    let f = flow(
        "graph LR\nlinkStyle 0,2 stroke:#f00\nA --> B & C --> D\nlinkStyle default stroke:#abc,stroke-width:2px\nlinkStyle 2 stroke-width:4\nlinkStyle 0 stroke:url(bad),stroke-width:NaN\nlinkStyle 1 stroke-width:21px\nstyle A stroke-width:3px",
    );
    assert_eq!(f.nodes[0].style.stroke_width, Some(3.0));
    assert_eq!(
        f.edges[0].style,
        EdgeStyle {
            stroke: Some([255, 0, 0]),
            stroke_width: Some(2.0)
        }
    );
    assert_eq!(
        f.edges[1].style,
        EdgeStyle {
            stroke: Some([170, 187, 204]),
            stroke_width: Some(2.0)
        }
    );
    assert_eq!(
        f.edges[2].style,
        EdgeStyle {
            stroke: Some([255, 0, 0]),
            stroke_width: Some(4.0)
        }
    );
}

#[test]
fn math_in_labels_keeps_tex_and_does_not_swallow_the_next_node() {
    let f = flow(
        r"graph LR
A[根 $$\sqrt[3]{x}$$] -->|$$|x| \neq 0$$| B[结果]
B --> C[未完 $$x] --> D[$$y$$]",
    );
    assert_eq!(f.nodes.len(), 4);
    assert_eq!(f.edges[0].label, r"$$|x| \neq 0$$");
    assert_eq!(label_inline(&f.nodes[0].label).text, r"根 \sqrt[3]{x}");
    assert_eq!(label_inline(&f.nodes[2].label).text, "未完 $$x");
    let inline = label_inline(&f.nodes[3].label);
    assert_eq!(inline.text, "y");
    assert!(inline.runs[0].style.has(crate::Style::MATH));
}
