//! 数据包结构图（`packet-beta`）的解析：按位段区间或 `+位宽` 排列 32 位报文行。

use super::{MAX_NODES, ParseError, label};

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

/// 解析 `packet-beta` 正文；没有任何字段或位范围超出上限时返回错误。
pub(super) fn parse(lines: &[&str]) -> Result<Packet, ParseError> {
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
        let (start, end) = match parse_bit_range(range, cursor) {
            Some(Ok(pair)) => pair,
            Some(Err(err)) => return Err(err),
            None => continue,
        };
        if fields.len() >= MAX_NODES {
            return Err(ParseError::LimitExceeded);
        }
        cursor = end.saturating_add(1);
        fields.push(PacketField {
            start,
            end,
            label: name,
        });
    }

    if fields.is_empty() {
        return Err(ParseError::InvalidSyntax);
    }
    Ok(Packet { title, fields })
}

/// 数据包图支持的最大位编号（128 行 × 32 位 = 4096 位），防止恶意超大位范围导致布局溢出或 OOM。
const MAX_PACKET_BIT: u32 = 4095;

fn parse_bit_range(range: &str, cursor: u32) -> Option<Result<(u32, u32), ParseError>> {
    if let Some(width_str) = range.strip_prefix('+') {
        let width: u32 = width_str.trim().parse().ok()?;
        let Some(end) = cursor.checked_add(width.checked_sub(1)?) else {
            return Some(Err(ParseError::LimitExceeded));
        };
        return Some(if end <= MAX_PACKET_BIT {
            Ok((cursor, end))
        } else {
            Err(ParseError::LimitExceeded)
        });
    }
    if let Some((a, b)) = range.split_once('-') {
        let start: u32 = a.trim().parse().ok()?;
        let end: u32 = b.trim().parse().ok()?;
        let (start, end) = (start.min(end), start.max(end));
        return Some(if end <= MAX_PACKET_BIT {
            Ok((start, end))
        } else {
            Err(ParseError::LimitExceeded)
        });
    }
    let bit: u32 = range.parse().ok()?;
    Some(if bit <= MAX_PACKET_BIT {
        Ok((bit, bit))
    } else {
        Err(ParseError::LimitExceeded)
    })
}
