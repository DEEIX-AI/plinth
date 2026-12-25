//! 看板（`kanban`）的解析：按缩进识别列与列内卡片。

use super::{MAX_EVENTS, MAX_NODES, ParseError, label};

/// 看板的一列。
#[derive(Debug, Clone, PartialEq)]
pub struct KanbanColumn {
    /// 列标题。
    pub title: String,
    /// 列内的任务卡片。
    pub cards: Vec<String>,
}

/// 看板图。
#[derive(Debug, Clone, PartialEq)]
pub struct Kanban {
    /// YAML frontmatter 指定的标题。
    pub title: Option<String>,
    /// 所有列。
    pub columns: Vec<KanbanColumn>,
}

/// 解析看板正文（保留行首缩进）；没有任何列或超出上限时返回错误。
pub(super) fn parse(raw: &[&str]) -> Result<Kanban, ParseError> {
    let mut columns: Vec<KanbanColumn> = Vec::new();
    let mut col_indent: Option<usize> = None;
    let mut in_meta = false;
    let mut total_cards = 0usize;

    for line in raw {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if in_meta {
            if trimmed.contains('}') {
                in_meta = false;
            }
            continue;
        }
        if trimmed.starts_with(":::") || trimmed.starts_with("direction ") {
            continue;
        }
        let indent: usize = line
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum();

        let (clean, opens_meta) = strip_metadata(trimmed);
        if opens_meta {
            in_meta = true;
        }
        let title = extract_title(clean);
        if title.is_empty() {
            continue;
        }

        let base = *col_indent.get_or_insert(indent);
        if indent <= base || columns.is_empty() {
            if columns.len() >= MAX_NODES {
                return Err(ParseError::LimitExceeded);
            }
            col_indent = Some(base.min(indent));
            columns.push(KanbanColumn {
                title,
                cards: Vec::new(),
            });
        } else if let Some(col) = columns.last_mut() {
            total_cards += 1;
            if total_cards > MAX_EVENTS {
                return Err(ParseError::LimitExceeded);
            }
            col.cards.push(title);
        }
    }

    if columns.is_empty() {
        return Err(ParseError::InvalidSyntax);
    }
    Ok(Kanban {
        title: None,
        columns,
    })
}

/// 去掉行尾的 `@{ ... }` 元信息及 `:::class`；若开启了跨行的 `@{` 返回 `true`。
fn strip_metadata(s: &str) -> (&str, bool) {
    let mut out = s;
    let mut opens = false;
    if let Some(pos) = out.find("@{") {
        let tail = &out[pos + 2..];
        if !tail.contains('}') {
            opens = true;
        }
        out = out[..pos].trim();
    }
    out = out.split(":::").next().unwrap_or(out).trim();
    (out, opens)
}

/// 从 `id[文字]`、`id(文字)` 或纯文字里提取显示标题。
fn extract_title(raw: &str) -> String {
    let s = raw.trim();
    for (open, close) in [
        ("(((", ")))"),
        ("((", "))"),
        ("([", "])"),
        ("[", "]"),
        ("(", ")"),
        ("{", "}"),
    ] {
        if let Some(start) = s.find(open)
            && let Some(end) = s[start + open.len()..].rfind(close)
        {
            let inner = &s[start + open.len()..start + open.len() + end];
            return label(inner);
        }
    }
    label(s)
}
