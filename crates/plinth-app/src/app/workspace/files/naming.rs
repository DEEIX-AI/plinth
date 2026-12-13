//! 未命名 Markdown 笔记保存时的默认文件名提取与跨平台字符规范化。

/// 从 Markdown 文本提取适合作为未命名保存建议的文件主名（不含扩展名）。
///
/// 优先读取开头 YAML Front Matter 的 `title:`，其次取首个 ATX 标题，再次取首条非空正文行；
/// 自动过滤跨平台非法文件名字符、折叠空白并截断至 64 个字符。
pub(crate) fn suggested_markdown_stem(content: &str) -> Option<String> {
    let mut lines = content.lines().peekable();
    // 1. 跳过开头 BOM 或空行后检查 YAML Front Matter。
    let first = lines.peek().copied()?.trim_start_matches('\u{feff}').trim();
    if first == "---" {
        lines.next();
        for line in &mut lines {
            let trimmed = line.trim();
            if trimmed == "---" || trimmed == "..." {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("title:") {
                let raw = rest.trim();
                let unquoted = raw
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                    .unwrap_or(raw);
                if let Some(stem) = sanitize_filename_stem(unquoted) {
                    return Some(stem);
                }
            }
        }
    }

    let body = if first == "---" {
        lines.collect::<Vec<_>>()
    } else {
        content.lines().collect::<Vec<_>>()
    };

    let mut first_plain: Option<String> = None;
    for raw_line in body {
        let trimmed = raw_line.trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() {
            continue;
        }
        // 2. 首个 ATX 标题（`# `..`###### `）。
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) {
            let after_hashes = &trimmed[hashes..];
            if after_hashes.is_empty() || after_hashes.starts_with(char::is_whitespace) {
                let clean = after_hashes.trim().trim_end_matches('#').trim();
                if let Some(stem) = sanitize_filename_stem(clean) {
                    return Some(stem);
                }
            }
        }
        if first_plain.is_none() {
            let quoted = trimmed.trim_start_matches('>').trim_start();
            let stripped = quoted
                .strip_prefix("- ")
                .or_else(|| quoted.strip_prefix("* "))
                .or_else(|| quoted.strip_prefix("+ "))
                .unwrap_or(quoted);
            first_plain = sanitize_filename_stem(stripped);
        }
    }
    first_plain
}

fn sanitize_filename_stem(raw: &str) -> Option<String> {
    let replaced: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed: String = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim().trim_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let capped: String = trimmed.chars().take(64).collect();
    let final_stem = capped.trim().trim_matches('.');
    (!final_stem.is_empty()).then(|| final_stem.to_owned())
}
