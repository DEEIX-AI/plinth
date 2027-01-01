//! 按逻辑宽度对界面文字折行或截断，始终保持完整字素与 `Unicode` 断行边界。

use std::borrow::Cow;

use unicode_segmentation::UnicodeSegmentation;

/// 居中说明文字的均衡折行（避免行尾出现 1–2 字孤字，优先在标点与空格处断开）。
pub fn wrap_balanced_text(
    text: &str,
    room: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    if !room.is_finite() || room <= 0.0 {
        return vec![text];
    }
    let total_w = measure(text);
    if !total_w.is_finite() || total_w <= room {
        return vec![text];
    }
    let mut wrap = |width| {
        wrap_text(text, width, &mut measure)
            .into_iter()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
    };
    let lines = wrap(room);
    // 只在末行过短时尝试均摊宽度。仍由同一个断行器选择字素边界，且不增加行数。
    if lines.len() >= 2 && lines.last().is_some_and(|s| s.graphemes(true).count() <= 2) {
        let target = (total_w / lines.len() as f32).ceil().min(room);
        let balanced = wrap(target);
        if balanced.len() == lines.len()
            && balanced
                .last()
                .is_some_and(|s| s.graphemes(true).count() > 2)
        {
            return balanced;
        }
    }
    lines
}

/// 把一段文字按宽度 `width`（逻辑像素）折成几行，返回各行的文字切片。
///
/// 复杂文字和双向文字使用 Unicode 断行机会。`measure` 返回切片的逻辑像素宽度。
pub fn wrap_text(text: &str, width: f32, mut measure: impl FnMut(&str) -> f32) -> Vec<&str> {
    let mut lines = Vec::new();
    let (mut start, mut end, mut w) = (0, 0, 0.0);
    let unicode = !text.is_ascii();
    let breaks = unicode.then(|| plinth_render::line_breaks(text).collect::<Vec<_>>());
    let ascii_word = |unit: &str| unit.as_bytes().iter().all(u8::is_ascii_graphic);
    let mut chars = 0;
    let mut pieces = text.grapheme_indices(true).peekable();
    while let Some((from, first)) = pieces.next() {
        let mut to = from + first.len();
        chars += first.chars().count();
        while let Some(&(i, next)) = pieces.peek() {
            let allowed = breaks.as_ref().map_or_else(
                || !ascii_word(first) || !ascii_word(next),
                |breaks| breaks[chars],
            );
            if allowed {
                break;
            }
            to = i + next.len();
            chars += next.chars().count();
            pieces.next();
        }
        let piece = &text[from..to];
        let piece_w = measure(piece);
        if w + piece_w <= width || start == end {
            end = to;
            w += piece_w;
        } else {
            lines.push(text[start..end].trim_end());
            let rest = piece.trim_start();
            (start, end) = (to - rest.len(), to);
            w = if rest.is_empty() { 0.0 } else { piece_w };
        }
        // 一个词本身比一行长时，只在完整字素之间紧急折行。
        while w > width && text[start..end].graphemes(true).nth(1).is_some() {
            let (mut head, mut head_w) = (start, 0.0);
            for (i, unit) in text[start..end].grapheme_indices(true) {
                let next = start + i + unit.len();
                let candidate = measure(&text[start..next]);
                if candidate > width {
                    break;
                }
                head = next;
                head_w = candidate;
            }
            if head == start {
                break;
            }
            lines.push(&text[start..head]);
            start = head;
            w = if unicode {
                measure(&text[start..end])
            } else {
                w - head_w
            };
        }
    }
    lines.push(&text[start..end]);
    lines
}

/// 按测量函数 `measure` 将 `text` 截短到不超过 `max_width`（逻辑像素），超出时插省略号 `…`。
///
/// `middle` 为 `true` 时从中间截断以保留头尾，为 `false` 时从末尾截断。
pub fn fit_text<'a>(
    text: &'a str,
    max_width: f32,
    middle: bool,
    mut measure: impl FnMut(&str) -> f32,
) -> Cow<'a, str> {
    if text.is_empty() || measure(text) <= max_width {
        return Cow::Borrowed(text);
    }
    let chars: Vec<(usize, f32)> = text
        .grapheme_indices(true)
        .map(|(i, g)| (i, measure(g)))
        .collect();
    let n = chars.len();
    let added = |keep: usize| match (middle, keep % 2) {
        (true, 1) => chars[n - 1 - keep / 2].1,
        (true, _) => chars[keep / 2].1,
        (false, _) => chars[keep].1,
    };
    let limit = if middle { n - 1 } else { n };
    let (mut keep, mut width) = (0, measure("…"));
    while keep < limit && width + added(keep) <= max_width {
        width += added(keep);
        keep += 1;
    }
    let byte = |i: usize| chars.get(i).map_or(text.len(), |c| c.0);
    let (head, tail) = if middle {
        (keep - keep / 2, keep / 2)
    } else {
        (keep, 0)
    };
    Cow::Owned(format!(
        "{}…{}",
        text[..byte(head)].trim_end(),
        &text[byte(n - tail)..]
    ))
}

/// 从末尾截断超出 `max_width`（逻辑像素）的文本并附加 `…`。
pub fn truncate_end<'a>(
    text: &'a str,
    max_width: f32,
    measure: impl FnMut(&str) -> f32,
) -> Cow<'a, str> {
    fit_text(text, max_width, false, measure)
}

/// 从中间截断超出 `max_width`（逻辑像素）的文本，尽量保留首尾字符或扩展名。
pub fn truncate_middle<'a>(
    text: &'a str,
    max_width: f32,
    measure: impl FnMut(&str) -> f32,
) -> Cow<'a, str> {
    fit_text(text, max_width, true, measure)
}

#[cfg(test)]
#[test]
fn narrow_preview_lines_keep_bengali_and_hangul_graphemes_intact() {
    let text = "বাংলা한é";
    let lines = wrap_text(text, 1.0, |line| line.graphemes(true).count() as f32);
    assert_eq!(lines, text.graphemes(true).collect::<Vec<_>>());
    let lines = wrap_text("中文。下一行", 2.0, |line| {
        line.chars().count() as f32
    });
    assert_eq!(lines, ["中", "文。", "下一", "行"]);
}

#[cfg(test)]
#[test]
fn truncate_end_and_middle_preserve_grapheme_clusters() {
    let text = "é中文abc";
    let end = truncate_end(text, 4.0, |s| s.graphemes(true).count() as f32);
    assert_eq!(end, "é中文…");
    let mid = truncate_middle("settings/theme.toml", 9.0, |s| {
        s.graphemes(true).count() as f32
    });
    assert!(mid.starts_with("sett") && mid.ends_with("toml") && mid.contains('…'));
}
