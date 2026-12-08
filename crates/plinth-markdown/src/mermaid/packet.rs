//! 数据包结构图（`packet-beta`）的解析：按位段区间或 `+位宽` 排列 32 位报文行。

use super::label;

/// 数据包的一个字段。
#[derive(Debug, Clone, PartialEq)]
pub struct PacketField {
    /// 起始 bit（含）。
    pub start: u32,
    /// 结束 bit（含，不小于 `start`）。
    pub end: u32,
    /// 字段名称。
    pub label: String,
}

/// 数据包结构图。
#[derive(Debug, Clone, PartialEq)]
pub struct Packet {
    /// 图标题。
    pub title: Option<String>,
    /// 按源码顺序排列的字段。
    pub fields: Vec<PacketField>,
}

/// 解析 `packet-beta` 正文；没有任何字段时返回 `None`。
pub(super) fn parse(lines: &[&str]) -> Option<Packet> {
    let mut title = None;
    let mut fields = Vec::new();
    let mut cursor = 0u32;

    for line in lines {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("title")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let t = label(rest);
            if !t.is_empty() {
                title = Some(t);
            }
            continue;
        }
        let Some((range, text)) = trimmed.split_once(':') else {
            continue;
        };
        let range = range.trim();
        let name = label(text);
        if name.is_empty() {
            continue;
        }
        let Some((start, end)) = parse_bit_range(range, cursor) else {
            continue;
        };
        cursor = end.saturating_add(1);
        fields.push(PacketField {
            start,
            end,
            label: name,
        });
    }

    (!fields.is_empty()).then_some(Packet { title, fields })
}

/// 数据包图支持的最大位编号（128 行 × 32 位 = 4096 位），防止恶意超大位范围导致布局溢出或 OOM。
const MAX_PACKET_BIT: u32 = 4095;

fn parse_bit_range(range: &str, cursor: u32) -> Option<(u32, u32)> {
    if let Some(width_str) = range.strip_prefix('+') {
        let width: u32 = width_str.trim().parse().ok()?;
        let end = cursor.checked_add(width.checked_sub(1)?)?;
        return (end <= MAX_PACKET_BIT).then_some((cursor, end));
    }
    if let Some((a, b)) = range.split_once('-') {
        let start: u32 = a.trim().parse().ok()?;
        let end: u32 = b.trim().parse().ok()?;
        let (start, end) = (start.min(end), start.max(end));
        return (end <= MAX_PACKET_BIT).then_some((start, end));
    }
    let bit: u32 = range.parse().ok()?;
    (bit <= MAX_PACKET_BIT).then_some((bit, bit))
}
