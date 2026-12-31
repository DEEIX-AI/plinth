//! `C4Context` 只在对象和关系都能解析时返回图，避免用缺边的图替代源码。
use super::{
    Dir, Edge, Flow, Group, Head, Line, MAX_EDGES, MAX_NODES, Node, NodeStyle, ParseError, Shape,
    label,
};
use std::collections::HashMap;

/// C4 上下文图中的参与者类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// 人物。
    Person,
    /// 软件系统。
    System,
    /// 数据库。
    Database,
    /// 消息队列。
    Queue,
}

/// C4 上下文图。
#[derive(Clone, Debug, PartialEq)]
pub struct Context {
    /// 图的标题。
    pub title: Option<String>,
    /// 节点、边界和有向关系。
    pub flow: Flow,
    /// 与 `flow.nodes` 同序，布尔值标记外部对象。
    pub roles: Vec<(Role, bool)>,
}

// 参数中的英文逗号、括号可能属于说明文字。
fn arguments(s: &str) -> Option<Vec<String>> {
    let mut quoted = false;
    let mut escaped = false;
    let mut args = Vec::new();
    let mut start = 0;
    for (i, ch) in s.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else if !quoted && matches!(ch, '(' | ')') {
            return None;
        } else if !quoted && ch == ',' {
            args.push(label(&s[start..i]).replace("\\\"", "\""));
            start = i + 1;
        }
    }
    args.push(label(&s[start..]).replace("\\\"", "\""));
    (!quoted).then_some(args)
}

pub(super) fn parse(lines: &[&str], mut title: Option<String>) -> Result<Context, ParseError> {
    let mut flow = Flow {
        title: None,
        dir: Dir::Right,
        nodes: vec![],
        edges: vec![],
        groups: vec![],
    };
    let mut roles = Vec::new();
    let mut ids = HashMap::new();
    let mut open: Vec<usize> = Vec::new();
    let mut relations = Vec::new();
    for &line in lines {
        if let Some(text) = line.strip_prefix("title ") {
            title = Some(label(text));
            continue;
        }
        if line == "}" {
            open.pop().ok_or(ParseError::InvalidSyntax)?;
            continue;
        }
        let boundary = line.ends_with('{');
        let call = line
            .strip_suffix('{')
            .unwrap_or(line)
            .trim_end()
            .strip_suffix(')')
            .ok_or(ParseError::InvalidSyntax)?;
        let (kind, args) = call.split_once('(').ok_or(ParseError::InvalidSyntax)?;
        let kind = kind.trim();
        let args = arguments(args).ok_or(ParseError::InvalidSyntax)?;
        let [id, name, rest @ ..] = args.as_slice() else {
            return Err(ParseError::InvalidSyntax);
        };
        if id.is_empty()
            || name.is_empty()
            || args.iter().any(|s| s.starts_with('$') && s.contains('='))
        {
            return Err(ParseError::InvalidSyntax);
        }
        if boundary {
            if !matches!(kind, "Boundary" | "Enterprise_Boundary" | "System_Boundary") {
                return Err(ParseError::InvalidSyntax);
            }
            if open.len() >= 32 || flow.groups.len() >= MAX_NODES {
                return Err(ParseError::LimitExceeded);
            }
            open.push(flow.groups.len());
            flow.groups.push(Group {
                id: None,
                dir: None,
                title: name.clone(),
                members: Vec::new(),
            });
            continue;
        }
        if matches!(kind, "Rel" | "BiRel" | "Rel_Back") {
            if relations.len() >= MAX_EDGES {
                return Err(ParseError::LimitExceeded);
            }
            let mut text = rest.first().ok_or(ParseError::InvalidSyntax)?.clone();
            if let Some(tech) = rest.get(1).filter(|s| !s.is_empty() && !s.starts_with('$')) {
                text.push_str(&format!("\n[{tech}]"));
            }
            relations.push((kind, id.clone(), name.clone(), text));
            continue;
        }
        let base = kind.strip_suffix("_Ext").unwrap_or(kind);
        let role = match base {
            "Person" => Role::Person,
            "System" => Role::System,
            "SystemDb" => Role::Database,
            "SystemQueue" => Role::Queue,
            _ => return Err(ParseError::InvalidSyntax),
        };
        let i = flow.nodes.len();
        if i >= MAX_NODES {
            return Err(ParseError::LimitExceeded);
        }
        if ids.insert(id.clone(), i).is_some() {
            return Err(ParseError::InvalidSyntax);
        }
        let mut text = name.clone();
        if let Some(desc) = rest
            .first()
            .filter(|s| !s.is_empty() && !s.starts_with('$'))
        {
            text.push('\n');
            text.push_str(desc);
        }
        flow.nodes.push(Node {
            id: id.clone(),
            label: text,
            shape: Shape::Rect,
            style: NodeStyle::default(),
        });
        roles.push((role, kind != base));
        for &g in &open {
            flow.groups[g].members.push(i);
        }
    }
    if flow.nodes.is_empty() || !open.is_empty() || flow.groups.iter().any(|g| g.members.is_empty())
    {
        return Err(ParseError::InvalidSyntax);
    }
    for (kind, a, b, label) in relations {
        let mut from = *ids.get(&a).ok_or(ParseError::InvalidSyntax)?;
        let mut to = *ids.get(&b).ok_or(ParseError::InvalidSyntax)?;
        if kind == "Rel_Back" {
            std::mem::swap(&mut from, &mut to);
        }
        flow.edges.push(Edge {
            from,
            to,
            label,
            line: Line::Solid,
            head: Head::Arrow,
            tail: if kind == "BiRel" {
                Head::Arrow
            } else {
                Head::None
            },
            style: Default::default(),
            span: 1,
        });
    }
    Ok(Context { title, flow, roles })
}
