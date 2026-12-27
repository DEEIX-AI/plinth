//! A forward pass over complete source lines. Enter/Tab look back over
//! these facts, while a range edit checks membership in the selected forest.
//! No offsets from this local scan are ever used as document edit ranges.
use super::{
    ParsedListLine, advance_columns, indent_columns, parse_list_line, parse_quote_prefix,
    strip_n_quotes,
};

/// Columns are measured from the end of the enclosing quote prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemMargin {
    /// Number of enclosing quote markers.
    pub quote_depth: usize,
    /// Content column excluding a task checkbox.
    pub content_col: usize,
}

impl From<&ParsedListLine<'_>> for ItemMargin {
    fn from(item: &ParsedListLine<'_>) -> Self {
        Self {
            quote_depth: item.quote_depth,
            content_col: item.content_col(),
        }
    }
}

/// Skip exactly `depth` quotes, preserving any inner quote in the remaining
/// text. Compute tabs from their original column, not from column zero.
pub fn after_quotes(line: &str, depth: usize) -> Option<(usize, &str)> {
    let tail = strip_n_quotes(line, depth)?;
    let column = indent_columns(&line[..line.len() - tail.len()]);
    let trimmed = tail.trim_start_matches([' ', '\t']);
    let indent = advance_columns(column, &tail[..tail.len() - trimmed.len()]) - column;
    Some((indent, trimmed))
}

/// The same opening and closing rules apply to a selected range, a sibling
/// lookup, and the continuation lines moved with a single list item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListFence {
    mark: u8,
    len: usize,
}

impl ListFence {
    /// Parse a fence after its owning margin has been removed.
    pub fn open(body: &str) -> Option<Self> {
        let mark = *body.as_bytes().first()?;
        if !matches!(mark, b'`' | b'~') {
            return None;
        }
        let len = body.bytes().take_while(|&b| b == mark).count();
        (len >= 3 && (mark != b'`' || !body[len..].contains('`'))).then_some(Self { mark, len })
    }

    /// Closing fences allow a longer run, no info string and at most three
    /// extra columns of indentation.
    pub fn closes(self, body: &str, indent: usize) -> bool {
        indent <= 3
            && body.trim_end_matches([' ', '\t', '\r', '\n']).len() >= self.len
            && body
                .trim_end_matches([' ', '\t', '\r', '\n'])
                .bytes()
                .all(|b| b == self.mark)
    }
}

#[derive(Clone, Copy)]
struct OpenFence {
    delimiter: ListFence,
    base: ItemMargin,
    indent: usize,
}

/// Classification of a complete source line in the scanning window.
pub struct ListRow<'a> {
    /// A real item, including a marker whose own body starts a fence.
    pub item: Option<ParsedListLine<'a>>,
    /// Innermost enclosing item (for a marker, the parent of that item).
    pub owner: Option<ItemMargin>,
    /// For a standalone delimiter or a row inside a fence, the opening
    /// quote depth and indentation. Marker-looking text here stays literal.
    pub fence: Option<(usize, usize)>,
    /// Empty after the quote prefix.
    pub blank: bool,
}

/// Forward-only context; start at the first complete row of a known window.
/// This is a container scanner, not a parser for arbitrary inline syntax.
#[derive(Default)]
pub struct ListScan {
    items: Vec<ItemMargin>,
    fence: Option<OpenFence>,
}

impl ListScan {
    /// Classify the row and advance the scope for the next row.
    pub fn push<'a>(&mut self, line: &'a str) -> ListRow<'a> {
        let (quote, depth) = parse_quote_prefix(line);
        let blank = line[quote.len()..].trim().is_empty();
        if let Some(open) = self.fence.take()
            && let Some((indent, body)) = after_quotes(line, open.base.quote_depth)
            && (body.is_empty() || indent >= open.base.content_col)
        {
            if depth != open.base.quote_depth
                || !open
                    .delimiter
                    .closes(body, indent.saturating_sub(open.base.content_col))
            {
                self.fence = Some(open);
            }
            return ListRow {
                item: None,
                owner: self.items.last().copied(),
                fence: Some((open.base.quote_depth, open.indent)),
                blank,
            };
        }
        if !blank {
            while let Some(top) = self.items.last()
                && !after_quotes(line, top.quote_depth).is_some_and(|(n, _)| n >= top.content_col)
            {
                self.items.pop();
            }
        }
        let owner = self.items.last().copied();
        let mut row = ListRow {
            item: None,
            owner,
            fence: None,
            blank,
        };
        if blank {
            return row;
        }
        let local = owner
            .filter(|m| m.quote_depth == depth)
            .unwrap_or(ItemMargin {
                quote_depth: depth,
                content_col: 0,
            });
        if let Some((indent, body)) = after_quotes(line, depth)
            && indent.saturating_sub(local.content_col) <= 3
            && let Some(delimiter) = ListFence::open(body)
        {
            self.fence = Some(OpenFence {
                delimiter,
                base: local,
                indent,
            });
            row.fence = Some((depth, indent));
        } else if let Some(item) = parse_list_line(line) {
            let base = ItemMargin::from(&item);
            self.items.push(base);
            let body = item.rest.trim_start_matches([' ', '\t']);
            if item.task.is_none()
                && indent_columns(&item.rest[..item.rest.len() - body.len()]) <= 3
                && let Some(delimiter) = ListFence::open(body)
            {
                self.fence = Some(OpenFence {
                    delimiter,
                    base,
                    indent: base.content_col,
                });
            }
            row.item = Some(item);
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_fence_keeps_marker_text_and_distinguishes_reopening() {
        let mut scan = ListScan::default();
        let outer = scan.push("> 9. 主项");
        let owner = ItemMargin::from(&outer.item.unwrap());
        assert_eq!(
            owner,
            ItemMargin {
                quote_depth: 1,
                content_col: 3
            }
        );
        let nested = scan.push(">    - ````text");
        assert_eq!(nested.owner, Some(owner));
        assert!(nested.item.is_some());
        for row in [
            ">      - 假项",
            ">      ```",
            ">      ```` info",
            ">      > 自己的引用",
            ">      `````",
        ] {
            let parsed = scan.push(row);
            assert!(parsed.fence.is_some(), "{row}");
            assert!(parsed.item.is_none());
        }
        let real = scan.push(">    - 真项");
        assert_eq!(real.owner, Some(owner));
        assert!(real.item.is_some());
        assert!(scan.push("> 10. 下一项").owner.is_none());
    }

    #[test]
    fn quoted_tabs_and_dedent_resolve_in_original_columns() {
        assert_eq!(after_quotes("> \t字", 1), Some((2, "字")));
        let mut scan = ListScan::default();
        scan.push("> - 父项");
        assert_eq!(scan.push("> \t字").owner.unwrap().content_col, 2);
        assert!(scan.push(">   ~~~").fence.is_some());
        assert!(scan.push(">   1. 假").item.is_none());
        assert!(scan.push("- 退出").item.is_some());
        assert!(scan.push("正文").owner.is_none());
    }
}
