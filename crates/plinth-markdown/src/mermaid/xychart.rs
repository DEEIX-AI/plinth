//! XY 图表（`xychart-beta`）的解析：柱状图与折线图。

use super::label;

/// X 轴刻度类型。
#[derive(Debug, Clone, PartialEq)]
pub enum XyAxis {
    /// 离散分类标签。
    Categories(Vec<String>),
    /// 连续数值区间。
    Range(f64, f64),
}

/// 数据序列类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XySeriesKind {
    /// 柱状序列。
    Bar,
    /// 折线序列。
    Line,
}

/// XY 图表的一条数据序列。
#[derive(Debug, Clone, PartialEq)]
pub struct XySeries {
    /// 柱状或折线。
    pub kind: XySeriesKind,
    /// 可选序列名称。
    pub label: Option<String>,
    /// 数值列表。
    pub values: Vec<f64>,
}

/// XY 图表。
#[derive(Debug, Clone, PartialEq)]
pub struct XyChart {
    /// 标题。
    pub title: Option<String>,
    /// 是否横向排列（`xychart-beta horizontal`）。
    pub horizontal: bool,
    /// X 轴名称。
    pub x_label: Option<String>,
    /// X 轴刻度。
    pub x_axis: XyAxis,
    /// Y 轴名称。
    pub y_label: Option<String>,
    /// Y 轴显式范围。
    pub y_range: Option<(f64, f64)>,
    /// 数据序列（柱或线）。
    pub series: Vec<XySeries>,
}

/// 解析 `xychart-beta`；没有任何非空数据序列时返回 `None`。
pub(super) fn parse(args: &str, lines: &[&str]) -> Option<XyChart> {
    let horizontal = args
        .split_whitespace()
        .any(|w| w.eq_ignore_ascii_case("horizontal"));
    let mut title = None;
    let mut x_label = None;
    let mut x_axis = None;
    let mut y_label = None;
    let mut y_range = None;
    let mut series = Vec::new();

    for line in lines {
        if let Some(rest) = strip_kw(line, "title") {
            let t = label(rest);
            if !t.is_empty() {
                title = Some(t);
            }
        } else if let Some(rest) = strip_kw(line, "x-axis") {
            parse_x_axis(rest, &mut x_label, &mut x_axis);
        } else if let Some(rest) = strip_kw(line, "y-axis") {
            parse_y_axis(rest, &mut y_label, &mut y_range);
        } else if let Some(rest) = strip_kw(line, "bar") {
            if let Some(s) = parse_series(XySeriesKind::Bar, rest) {
                series.push(s);
            }
        } else if let Some(rest) = strip_kw(line, "line")
            && let Some(s) = parse_series(XySeriesKind::Line, rest)
        {
            series.push(s);
        }
    }

    if series.is_empty() {
        return None;
    }
    let max_len = series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    let x_axis = x_axis
        .unwrap_or_else(|| XyAxis::Categories((1..=max_len).map(|i| i.to_string()).collect()));

    Some(XyChart {
        title,
        horizontal,
        x_label,
        x_axis,
        y_label,
        y_range,
        series,
    })
}

fn strip_kw<'a>(line: &'a str, kw: &str) -> Option<&'a str> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix(kw)?;
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        Some(rest.trim())
    } else {
        None
    }
}

fn parse_x_axis(rest: &str, out_label: &mut Option<String>, out_axis: &mut Option<XyAxis>) {
    if let Some(open) = rest.find('[')
        && let Some(close) = rest[open..].rfind(']')
    {
        let head = rest[..open].trim();
        if !head.is_empty() {
            *out_label = Some(label(head));
        }
        let inner = &rest[open + 1..open + close];
        let cats = split_top_level(inner)
            .into_iter()
            .map(|s| label(&s))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if !cats.is_empty() {
            *out_axis = Some(XyAxis::Categories(cats));
        }
        return;
    }
    if let Some((head, min, max)) = split_range(rest) {
        if !head.is_empty() {
            *out_label = Some(label(head));
        }
        *out_axis = Some(XyAxis::Range(min, max));
        return;
    }
    if !rest.is_empty() {
        *out_label = Some(label(rest));
    }
}

fn parse_y_axis(rest: &str, out_label: &mut Option<String>, out_range: &mut Option<(f64, f64)>) {
    if let Some((head, min, max)) = split_range(rest) {
        if !head.is_empty() {
            *out_label = Some(label(head));
        }
        *out_range = Some((min, max));
    } else if !rest.is_empty() {
        *out_label = Some(label(rest));
    }
}

fn split_range(rest: &str) -> Option<(&str, f64, f64)> {
    let arrow = rest.find("-->")?;
    let left = rest[..arrow].trim();
    let right = rest[arrow + 3..].trim();
    let max: f64 = right.split_whitespace().next()?.parse().ok()?;
    let (head, min_str) = match left.rfind(char::is_whitespace) {
        Some(pos) => (left[..pos].trim(), left[pos + 1..].trim()),
        None => ("", left),
    };
    let min: f64 = min_str.parse().ok()?;
    if !min.is_finite() || !max.is_finite() {
        return None;
    }
    Some((head, min.min(max), min.max(max)))
}

fn parse_series(kind: XySeriesKind, rest: &str) -> Option<XySeries> {
    let open = rest.find('[')?;
    let close = rest[open..].rfind(']')?;
    let head = rest[..open].trim();
    let name = (!head.is_empty()).then(|| label(head));
    let inner = &rest[open + 1..open + close];
    let values: Vec<f64> = split_top_level(inner)
        .into_iter()
        .filter_map(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect();
    (!values.is_empty()).then_some(XySeries {
        kind,
        label: name,
        values,
    })
}

fn split_top_level(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in s.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            cur.push(c);
            continue;
        }
        if c == '"' || c == '\'' {
            quote = Some(c);
            cur.push(c);
        } else if c == ',' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}
