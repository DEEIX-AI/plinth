//! 桑基图（`sankey-beta`）的解析：CSV 三列 `起点, 终点, 流量`。

use std::collections::HashMap;

use super::{MAX_EDGES, MAX_NODES, ParseError};

/// 桑基图的一条流向连线。
#[derive(Debug, Clone, PartialEq)]
pub struct SankeyLink {
    /// 起点节点在 [`Sankey::nodes`] 中的序号。
    pub source: usize,
    /// 终点节点在 [`Sankey::nodes`] 中的序号。
    pub target: usize,
    /// 流量数值（大于 0）。
    pub value: f64,
}

/// 桑基图。
#[derive(Debug, Clone, PartialEq)]
pub struct Sankey {
    /// YAML frontmatter 指定的标题。
    pub title: Option<String>,
    /// 按出现顺序去重后的节点名称。
    pub nodes: Vec<String>,
    /// 所有有效流量连线。
    pub links: Vec<SankeyLink>,
}

/// 解析桑基图正文；没有任何有效连线或超出上限时返回错误。
pub(super) fn parse(lines: &[&str]) -> Result<Sankey, ParseError> {
    let mut nodes: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut links: Vec<SankeyLink> = Vec::new();

    for line in lines {
        let fields = split_csv(line);
        if fields.len() < 3 {
            continue;
        }
        let src_name = fields[0].trim();
        let dst_name = fields[1].trim();
        if src_name.is_empty() || dst_name.is_empty() || src_name == dst_name {
            continue;
        }
        let Ok(value) = fields[2].trim().parse::<f64>() else {
            continue;
        };
        if !value.is_finite() || value <= 0.0 {
            continue;
        }
        let source = intern(&mut nodes, &mut index, src_name);
        let target = intern(&mut nodes, &mut index, dst_name);
        links.push(SankeyLink {
            source,
            target,
            value,
        });
        if links.len() > MAX_EDGES || nodes.len() > MAX_NODES {
            return Err(ParseError::LimitExceeded);
        }
    }

    if links.is_empty() {
        return Err(ParseError::InvalidSyntax);
    }
    Ok(Sankey {
        title: None,
        nodes,
        links,
    })
}

fn intern(nodes: &mut Vec<String>, index: &mut HashMap<String, usize>, name: &str) -> usize {
    if let Some(&id) = index.get(name) {
        return id;
    }
    let id = nodes.len();
    let owned = name.to_owned();
    index.insert(owned.clone(), id);
    nodes.push(owned);
    id
}

/// 按 RFC 4180 规则拆分一行 CSV（支持双引号包裹逗号及 `""` 转义）。
fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    let mut at_start = true;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
            continue;
        }
        if at_start && c.is_whitespace() {
            continue;
        }
        if at_start && c == '"' {
            in_quotes = true;
            at_start = false;
            continue;
        }
        if c == ',' {
            out.push(std::mem::take(&mut cur));
            at_start = true;
        } else {
            cur.push(c);
            at_start = false;
        }
    }
    out.push(cur);
    out
}
