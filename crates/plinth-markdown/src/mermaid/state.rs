//! 状态图（`stateDiagram`、`stateDiagram-v2`）的解析，复用流程图的结构与构图器。

use super::flow::{FlowBuilder, id_end};
use super::{
    Dir, Edge, Flow, Group, Head, Line, MAX_EDGES, MAX_NODES, ParseError, Shape, direction, label,
};

/// Only a single colon separates a description. A triple colon belongs to the node.
fn split_description(input: &str) -> Option<(&str, &str)> {
    let mut rest = input;
    while let Some((_, suffix)) = rest.split_once(':') {
        if let Some(next) = suffix.strip_prefix("::") {
            rest = next;
        } else {
            return Some((&input[..input.len() - suffix.len() - 1], suffix));
        }
    }
    None
}

/// 解析状态图的正文，排成流程图：状态是圆角框，`[*]` 是开始、结束的圆点，`state X { … }`
/// 是外面的框；节点超过 `MAX_NODES` 或连线超过 `MAX_EDGES` 条时返回超限错误。
pub(super) fn parse(lines: &[&str]) -> Result<Flow, ParseError> {
    let mut b = FlowBuilder::new(Dir::Down);
    // `[*]` 在每层框里各是一对开始、结束。
    let mut scope = String::new();
    let state_node = |b: &mut FlowBuilder, name: &str, scope: &str, start: bool| -> usize {
        if name == "[*]" {
            let id = format!("[*]{}{scope}", if start { "start" } else { "end" });
            let i = b.node(&id);
            let node = &mut b.flow.nodes[i];
            node.shape = if start { Shape::Start } else { Shape::End };
            node.label = String::new();
            i
        } else {
            let mut rest = name;
            let base = match name.split_once(":::") {
                Some((id, cls_tail)) => {
                    rest = cls_tail;
                    id.trim()
                }
                None => name,
            };
            let i = b.node(base);
            if name.contains(":::") {
                for cls in rest.split(":::") {
                    let cls_end = id_end(cls);
                    if cls_end > 0 {
                        b.push_class(base, &cls[..cls_end]);
                    }
                }
            }
            let node = &mut b.flow.nodes[i];
            if node.shape == Shape::Rect {
                node.shape = Shape::Round;
            }
            i
        }
    };
    let mut scopes: Vec<String> = Vec::new();
    for line in lines {
        if b.flow.edges.len() > MAX_EDGES
            || b.flow.nodes.len() > MAX_NODES
            || b.flow.groups.len() > MAX_NODES
        {
            return Err(ParseError::LimitExceeded);
        }
        let line = line.trim();
        if let Some(dir) = line.strip_prefix("direction ") {
            if let Some(&i) = b.open.last() {
                b.flow.groups[i].dir = Some(direction(dir));
            } else {
                b.flow.dir = direction(dir);
            }
            continue;
        }
        if line == "}" {
            b.open.pop();
            scope = scopes.pop().unwrap_or_default();
            continue;
        }
        if line == "--" || line.starts_with("note ") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("classDef ") {
            b.apply_class_def(rest.trim());
            continue;
        }
        if let Some(rest) = line.strip_prefix("class ") {
            b.apply_class(rest.trim());
            continue;
        }
        if let Some(rest) = line.strip_prefix("style ") {
            b.apply_style(rest.trim());
            continue;
        }
        if let Some(rest) = line.strip_prefix("state ") {
            let rest = rest.trim();
            // `state "说明" as S`、`state S <<choice>>`、`state S {`。
            if let Some(name) = rest.strip_suffix('{') {
                let name = name.trim();
                let (title, id) = match name.split_once(" as ") {
                    Some((t, id)) => (label(t), id.trim().to_owned()),
                    None => (label(name), name.to_owned()),
                };
                state_node(&mut b, &id, &scope, false);
                if b.flow.groups.len() >= MAX_NODES {
                    return Err(ParseError::LimitExceeded);
                }
                b.flow.groups.push(Group {
                    id: Some(id.clone()),
                    dir: b.open.last().and_then(|&i| b.flow.groups[i].dir),
                    title,
                    members: Vec::new(),
                });
                b.open.push(b.flow.groups.len() - 1);
                scopes.push(std::mem::replace(&mut scope, format!("@{id}")));
                continue;
            }
            if let Some((t, id)) = rest.split_once(" as ") {
                let i = state_node(&mut b, id.trim(), &scope, false);
                b.flow.nodes[i].label = label(t);
                continue;
            }
            let (id, kind) = rest.split_once("<<").unwrap_or((rest, ""));
            let i = state_node(&mut b, id.trim(), &scope, false);
            let node = &mut b.flow.nodes[i];
            if kind.starts_with("choice") {
                node.shape = Shape::Diamond;
                node.label = String::new();
            } else if kind.starts_with("fork") || kind.starts_with("join") {
                node.shape = Shape::Bar;
                node.label = String::new();
            }
            continue;
        }
        // `A --> B : 文字`。
        if let Some((from, rest)) = line.split_once("-->") {
            let (to, text) = split_description(rest).unwrap_or((rest, ""));
            let from = state_node(&mut b, from.trim(), &scope, true);
            let to = state_node(&mut b, to.trim(), &scope, false);
            b.flow.edges.push(Edge {
                from,
                to,
                label: label(text),
                line: Line::Solid,
                head: Head::Arrow,
                tail: Head::None,
                style: Default::default(),
                span: 1,
            });
            continue;
        }
        // `S : 说明`：说明另起一行接在名字后面。
        if let Some((id, text)) = split_description(line) {
            let i = state_node(&mut b, id.trim(), &scope, false);
            let node = &mut b.flow.nodes[i];
            let text = label(text);
            if node.label == node.id {
                node.label = text;
            } else {
                node.label = format!("{}\n{text}", node.label);
            }
            continue;
        }
        if line
            .split(":::")
            .all(|part| !part.is_empty() && id_end(part) == part.len())
        {
            state_node(&mut b, line, &scope, false);
        }
    }
    b.finish()
}
