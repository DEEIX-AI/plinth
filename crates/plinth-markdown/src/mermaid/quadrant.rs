//! 四象限图（`quadrantChart`）的解析：坐标轴标签、四个象限名称与点坐标。

use super::label;

/// 四象限图上的一个数据点（`x`、`y` 夹取在 `0..=1`）。
#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantPoint {
    /// 点标签。
    pub name: String,
    /// 横坐标（0–1，从左到右）。
    pub x: f64,
    /// 纵坐标（0–1，从下到上）。
    pub y: f64,
}

/// 四象限图。
#[derive(Debug, Clone, PartialEq)]
pub struct Quadrant {
    /// 图标题。
    pub title: Option<String>,
    /// 横轴左端标签。
    pub x_left: String,
    /// 横轴右端标签。
    pub x_right: String,
    /// 纵轴底端标签。
    pub y_bottom: String,
    /// 纵轴顶端标签。
    pub y_top: String,
    /// 依次对应 `quadrant-1`（右上）到 `quadrant-4`（右下）。
    pub labels: [String; 4],
    /// 所有数据点。
    pub points: Vec<QuadrantPoint>,
}

/// 解析四象限图正文；没有有效点或标签时返回 `None`。
pub(super) fn parse(lines: &[&str]) -> Option<Quadrant> {
    let mut q = Quadrant {
        title: None,
        x_left: String::new(),
        x_right: String::new(),
        y_bottom: String::new(),
        y_top: String::new(),
        labels: Default::default(),
        points: Vec::new(),
    };
    let mut has_meta = false;

    for line in lines {
        let line = line.trim();
        if let Some(rest) = strip_kw(line, "title") {
            let t = label(rest);
            if !t.is_empty() {
                q.title = Some(t);
            }
        } else if let Some(rest) = strip_kw(line, "x-axis") {
            (q.x_left, q.x_right) = parse_axis_pair(rest);
            has_meta = true;
        } else if let Some(rest) = strip_kw(line, "y-axis") {
            (q.y_bottom, q.y_top) = parse_axis_pair(rest);
            has_meta = true;
        } else if let Some((idx, rest)) = parse_quadrant_label(line) {
            q.labels[idx] = label(rest);
            has_meta = true;
        } else if let Some(pt) = parse_point(line) {
            q.points.push(pt);
        }
    }

    (!q.points.is_empty() || has_meta).then_some(q)
}

fn strip_kw<'a>(line: &'a str, kw: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(kw)?;
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        Some(rest.trim())
    } else {
        None
    }
}

fn parse_axis_pair(rest: &str) -> (String, String) {
    if let Some((a, b)) = rest.split_once("-->") {
        (label(a), label(b))
    } else {
        (label(rest), String::new())
    }
}

fn parse_quadrant_label(line: &str) -> Option<(usize, &str)> {
    for (idx, kw) in ["quadrant-1", "quadrant-2", "quadrant-3", "quadrant-4"]
        .into_iter()
        .enumerate()
    {
        if let Some(rest) = strip_kw(line, kw) {
            return Some((idx, rest));
        }
    }
    None
}

fn parse_point(line: &str) -> Option<QuadrantPoint> {
    let colon = line.find(':')?;
    let raw_name = line[..colon].trim();
    let name = raw_name.split(":::").next().unwrap_or(raw_name).trim();
    if name.is_empty() {
        return None;
    }
    let after = line[colon + 1..].trim();
    let open = after.find('[')?;
    let close = after[open..].find(']')?;
    let coords = &after[open + 1..open + close];
    let (x_str, y_str) = coords.split_once(',')?;
    let x: f64 = x_str.trim().parse().ok()?;
    let y: f64 = y_str.trim().parse().ok()?;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some(QuadrantPoint {
        name: label(name),
        x: x.clamp(0.0, 1.0),
        y: y.clamp(0.0, 1.0),
    })
}
