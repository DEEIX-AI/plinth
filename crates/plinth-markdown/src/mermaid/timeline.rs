//! 时间轴（`timeline`）的解析：分组、时间节点与各时间点下的事件列表。

use super::{MAX_EVENTS, MAX_NODES, ParseError, label, strip_kw};

/// 时间轴上的一个时间节点。
#[derive(Debug, Clone, PartialEq)]
pub struct TimelinePeriod {
    /// 节点文字（如年份或阶段名）。
    pub label: String,
    /// 该时间节点下的事件列表。
    pub events: Vec<String>,
}

/// 时间轴的一个分组（`section`）。
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineSection {
    /// 分组标题；未声明 `section` 前为 `None`。
    pub title: Option<String>,
    /// 该分组下的时间节点。
    pub periods: Vec<TimelinePeriod>,
}

/// 时间轴图。
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// 图标题。
    pub title: Option<String>,
    /// 按源码顺序排列的分组。
    pub sections: Vec<TimelineSection>,
}

/// 解析时间轴正文；没有任何时间节点或超出上限时返回错误。
pub(super) fn parse(lines: &[&str]) -> Result<Timeline, ParseError> {
    let mut title = None;
    let mut sections: Vec<TimelineSection> = Vec::new();
    let mut total_periods = 0usize;
    let mut total_events = 0usize;

    for line in lines {
        let line = line.trim();
        if let Some(rest) = strip_kw(line, "title") {
            let t = label(rest);
            if !t.is_empty() {
                title = Some(t);
            }
            continue;
        }
        if let Some(rest) = strip_kw(line, "section") {
            if sections.len() >= MAX_NODES {
                return Err(ParseError::LimitExceeded);
            }
            let sec_title = label(rest);
            sections.push(TimelineSection {
                title: (!sec_title.is_empty()).then_some(sec_title),
                periods: Vec::new(),
            });
            continue;
        }
        if let Some(cont) = line.strip_prefix(':') {
            let events = split_events(cont);
            if !events.is_empty()
                && let Some(sec) = sections.last_mut()
                && let Some(period) = sec.periods.last_mut()
            {
                total_events += events.len();
                if total_events > MAX_EVENTS {
                    return Err(ParseError::LimitExceeded);
                }
                period.events.extend(events);
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        let (period_label, events) = match line.split_once(':') {
            Some((p, e)) => (label(p), split_events(e)),
            None => (label(line), Vec::new()),
        };
        if period_label.is_empty() {
            continue;
        }
        if sections.is_empty() {
            sections.push(TimelineSection {
                title: None,
                periods: Vec::new(),
            });
        }
        total_periods += 1;
        total_events += events.len();
        if total_periods > MAX_NODES || total_events > MAX_EVENTS {
            return Err(ParseError::LimitExceeded);
        }
        sections
            .last_mut()
            .ok_or(ParseError::InvalidSyntax)?
            .periods
            .push(TimelinePeriod {
                label: period_label,
                events,
            });
    }

    sections.retain(|s| !s.periods.is_empty());
    if sections.is_empty() {
        return Err(ParseError::InvalidSyntax);
    }
    Ok(Timeline { title, sections })
}

fn split_events(rest: &str) -> Vec<String> {
    rest.split(':')
        .map(label)
        .filter(|s| !s.is_empty())
        .collect()
}
