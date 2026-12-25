//! 饼图（`pie`）的解析：`showData`、`title` 与扇区标签和数值。

use super::{MAX_NODES, ParseError, Pie, label};

/// 解析饼图：`pie showData`、`title …`、`"名字" : 数`。扇区超过 `MAX_NODES` 时返回超限错误。
pub(super) fn parse(args: &str, lines: &[&str]) -> Result<Pie, ParseError> {
    let mut pie = Pie {
        title: None,
        slices: Vec::new(),
        show_data: args.contains("showData"),
    };
    if let Some(t) = args
        .trim()
        .strip_prefix("showData")
        .unwrap_or(args)
        .trim()
        .strip_prefix("title")
    {
        pie.title = Some(label(t));
    }
    for line in lines {
        if let Some(t) = line.strip_prefix("title") {
            pie.title = Some(label(t));
            continue;
        }
        if *line == "showData" {
            pie.show_data = true;
            continue;
        }
        if let Some((name, value)) = line.rsplit_once(':')
            && let Ok(value) = value.trim().parse::<f64>()
            && value.is_finite()
            && value >= 0.0
        {
            if pie.slices.len() >= MAX_NODES {
                return Err(ParseError::LimitExceeded);
            }
            pie.slices.push((label(name), value));
        }
    }
    if pie.slices.is_empty() {
        return Err(ParseError::InvalidSyntax);
    }
    Ok(pie)
}
