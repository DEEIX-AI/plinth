//! 运行清单解析并把每个问题定位到清单文字中的键或值。

use std::ops::Range;

use crate::plugin::Plugin;
use crate::plugin::issue::{Report, Spot, Step};

use super::tree::{self, Node};
use super::{Lines, Problem};

/// 检查清单文字，返回按位置排序的问题。
pub fn check(text: &str) -> Vec<Problem> {
    analyze(text).1
}

/// 一次解析保留规范化清单与原始字段。即使返回了清单，调用方也必须检查问题列表中是否有错误。
pub fn analyze(text: &str) -> (Option<(Plugin, crate::Json)>, Vec<Problem>) {
    let lines = Lines::new(text);
    let (parsed, found) = match Plugin::parse_located(text) {
        Ok((plugin, report, root)) => (Some((plugin, root)), report.found),
        Err(found) => (None, vec![found]),
    };
    let tree = tree::parse(text);
    let mut problems: Vec<Problem> = found
        .into_iter()
        .map(|found| {
            let span = locate(tree.as_ref(), &found.spot);
            lines.problem(span, found.error, found.message)
        })
        .collect();
    problems.sort_by_key(|problem| (problem.start, problem.end));
    (parsed, problems)
}

/// 返回清单中指向扩展目录内文件、而 `missing` 认为不存在的字段。
///
/// 查看的字段为 `themes`、`styleOverlays` 和 `iconThemes` 的 `path`。
pub fn missing_files(text: &str, missing: &dyn Fn(&str) -> bool) -> Vec<(String, Problem)> {
    let (Ok((root, _)), Some(tree)) = (crate::Json::parse_jsonc_detailed(text), tree::parse(text))
    else {
        return Vec::new();
    };
    let Some(contributes) = tree.get("contributes") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (field, key) in [
        ("themes", None),
        ("styleOverlays", None),
        ("iconThemes", Some("path")),
    ] {
        let items = contributes.get(field).and_then(Node::items);
        for (index, item) in items.into_iter().flatten().enumerate() {
            let value = match key {
                Some(key) => item.get(key),
                None => Some(item),
            };
            let Some(path) = value.and_then(Node::as_str) else {
                continue;
            };
            let path = if field == "iconThemes" {
                path.strip_prefix("./").unwrap_or(path)
            } else {
                path
            };
            if !missing(path) {
                continue;
            }
            let mut steps = vec![
                Step::Key("contributes".to_owned()),
                Step::Key(field.to_owned()),
                Step::Index(index),
            ];
            steps.extend(key.map(|key| Step::Key(key.to_owned())));
            found.push((steps, path.to_owned()));
        }
    }
    let lines = Lines::new(text);
    let mut out = Vec::new();
    for (steps, path) in found {
        let mut report = Report::default();
        report.missing_file(&root, steps, path.clone());
        if let Some(found) = report.found.pop() {
            let span = locate(Some(&tree), &found.spot);
            out.push((path, lines.problem(span, true, found.message)));
        }
    }
    out
}

pub(crate) fn locate(tree: Option<&Node>, spot: &Spot) -> Range<usize> {
    if let Some(offset) = spot.offset {
        return tree
            .and_then(|tree| key_at(tree, offset))
            .unwrap_or(offset..offset);
    }
    let Some(mut node) = tree else {
        return 0..0;
    };
    for (index, step) in spot.steps.iter().enumerate() {
        let last = index + 1 == spot.steps.len();
        node = match step {
            Step::Key(key) => {
                let Some(member) = node.member(key) else {
                    break;
                };
                match &member.value {
                    Some(value) if !(last && spot.key) => value,
                    _ => return member.key_start..member.key_end,
                }
            }
            Step::Index(at) => match node.items().and_then(|items| items.get(*at)) {
                Some(item) => item,
                None => break,
            },
        };
    }
    node.start..node.end
}

fn key_at(node: &Node, offset: usize) -> Option<Range<usize>> {
    if let Some(members) = node.members() {
        return members.iter().find_map(|member| {
            if member.key_start == offset {
                return Some(member.key_start..member.key_end);
            }
            key_at(member.value.as_ref()?, offset)
        });
    }
    node.items()?.iter().find_map(|item| key_at(item, offset))
}
