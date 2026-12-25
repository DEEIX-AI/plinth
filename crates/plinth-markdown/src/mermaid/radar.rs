//! 雷达图（`radar-beta`）的解析：坐标轴、多条曲线与极坐标网格选项。

use super::{ParseError, label, strip_kw};

/// 单个雷达图允许的最大维度轴数。
const MAX_AXES: usize = 64;
/// 单个雷达图允许的最大数据曲线数。
const MAX_CURVES: usize = 32;

/// 雷达图的一个维度轴。
#[derive(Debug, Clone, PartialEq)]
pub struct RadarAxis {
    /// 内部标识（用于键值式曲线赋值）。
    pub id: String,
    /// 显示标签。
    pub label: String,
}

/// 雷达图的一条数据曲线。
#[derive(Debug, Clone, PartialEq)]
pub struct RadarCurve {
    /// 曲线名称。
    pub label: String,
    /// 与 [`Radar::axes`] 一一对应的数值。
    pub values: Vec<f64>,
}

/// 雷达图。
#[derive(Debug, Clone, PartialEq)]
pub struct Radar {
    /// 图标题。
    pub title: Option<String>,
    /// 维度轴列表（不少于 3 条）。
    pub axes: Vec<RadarAxis>,
    /// 数据曲线列表。
    pub curves: Vec<RadarCurve>,
    /// 显式最小值。
    pub min: Option<f64>,
    /// 显式最大值。
    pub max: Option<f64>,
    /// 刻度圈数（默认 5）。
    pub ticks: usize,
    /// 是否使用圆形网格（`graticule circle`）。
    pub circle: bool,
    /// 是否显示图例（默认 `true`）。
    pub show_legend: bool,
}

type RawCurve = (String, Vec<(Option<String>, f64)>);

/// 解析 `radar-beta`；轴少于 3 条、无曲线或超出上限时返回错误。
pub(super) fn parse(lines: &[&str]) -> Result<Radar, ParseError> {
    let mut title = None;
    let mut axes: Vec<RadarAxis> = Vec::new();
    let mut raw_curves: Vec<RawCurve> = Vec::new();
    let mut min = None;
    let mut max = None;
    let mut ticks = 5usize;
    let mut circle = false;
    let mut show_legend = true;

    for line in lines {
        let line = line.trim();
        if let Some(rest) = strip_kw(line, "title") {
            let t = label(rest);
            if !t.is_empty() {
                title = Some(t);
            }
        } else if let Some(rest) = strip_kw(line, "axis") {
            for item in split_top_level(rest) {
                if let Some(ax) = parse_axis(&item) {
                    if axes.len() >= MAX_AXES {
                        return Err(ParseError::LimitExceeded);
                    }
                    axes.push(ax);
                }
            }
        } else if let Some(rest) = strip_kw(line, "curve") {
            if let Some(c) = parse_curve(rest) {
                if raw_curves.len() >= MAX_CURVES {
                    return Err(ParseError::LimitExceeded);
                }
                raw_curves.push(c);
            }
        } else if let Some(rest) = strip_kw(line, "min") {
            if let Ok(v) = rest.parse::<f64>()
                && v.is_finite()
            {
                min = Some(v);
            }
        } else if let Some(rest) = strip_kw(line, "max") {
            if let Ok(v) = rest.parse::<f64>()
                && v.is_finite()
            {
                max = Some(v);
            }
        } else if let Some(rest) = strip_kw(line, "ticks") {
            if let Ok(n) = rest.parse::<usize>() {
                ticks = n.clamp(1, 12);
            }
        } else if let Some(rest) = strip_kw(line, "graticule") {
            circle = rest.eq_ignore_ascii_case("circle");
        } else if let Some(rest) = strip_kw(line, "showLegend") {
            show_legend = !rest.eq_ignore_ascii_case("false");
        }
    }

    if axes.len() < 3 || raw_curves.is_empty() {
        return Err(ParseError::InvalidSyntax);
    }

    let curves: Vec<RadarCurve> = raw_curves
        .into_iter()
        .map(|(name, entries)| {
            let mut values = vec![0.0; axes.len()];
            for (idx, (key, val)) in entries.into_iter().enumerate() {
                if let Some(k) = key {
                    if let Some(pos) = axes.iter().position(|a| a.id == k || a.label == k) {
                        values[pos] = val;
                    }
                } else if idx < values.len() {
                    values[idx] = val;
                }
            }
            RadarCurve {
                label: name,
                values,
            }
        })
        .collect();

    Ok(Radar {
        title,
        axes,
        curves,
        min,
        max,
        ticks,
        circle,
        show_legend,
    })
}

fn parse_axis(raw: &str) -> Option<RadarAxis> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(open) = s.find('[')
        && let Some(close) = s[open..].rfind(']')
    {
        let id = label(s[..open].trim());
        let lbl = label(&s[open + 1..open + close]);
        let id = if id.is_empty() { lbl.clone() } else { id };
        let lbl = if lbl.is_empty() { id.clone() } else { lbl };
        return (!lbl.is_empty()).then_some(RadarAxis { id, label: lbl });
    }
    let name = label(s);
    (!name.is_empty()).then_some(RadarAxis {
        id: name.clone(),
        label: name,
    })
}

fn parse_curve(raw: &str) -> Option<RawCurve> {
    let open = raw.find('{')?;
    let close = raw[open..].rfind('}')?;
    let head = raw[..open].trim();
    let name = if let Some(b0) = head.find('[')
        && let Some(b1) = head[b0..].rfind(']')
    {
        label(&head[b0 + 1..b0 + b1])
    } else {
        label(head)
    };
    let name = if name.is_empty() {
        "Series".to_owned()
    } else {
        name
    };
    let body = &raw[open + 1..open + close];
    let mut vals = Vec::new();
    for item in split_top_level(body) {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        if let Some((k, v)) = item.split_once(':') {
            if let Ok(num) = v.trim().parse::<f64>()
                && num.is_finite()
            {
                vals.push((Some(label(k)), num));
            }
        } else if let Ok(num) = item.parse::<f64>()
            && num.is_finite()
        {
            vals.push((None, num));
        }
    }
    (!vals.is_empty()).then_some((name, vals))
}

fn split_top_level(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    for c in s.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            cur.push(c);
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ']' | '}' => {
                depth = depth.saturating_sub(1);
                cur.push(c);
            }
            ',' if depth == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}
