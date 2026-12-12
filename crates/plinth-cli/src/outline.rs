//! Markdown 标题大纲提取（跳过前置 YAML/TOML 属性头与围栏代码块，支持 ATX 与 Setext 标题）。

/// 提取出的单个标题项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingItem {
    /// 标题级别（`1..=6`）。
    pub level: u8,
    /// 1 起的起始行号。
    pub line: usize,
    /// 去掉前导 `#` 与尾部闭合 `#` 后的标题文字。
    pub text: String,
}

/// 从 Markdown 文本中提取全部标题，保留文档出现顺序与 1 起行号。
pub fn extract_headings(text: &str) -> Vec<HeadingItem> {
    let lines: Vec<&str> = text.lines().collect();
    let mut headings = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut i = frontmatter_end_line(&lines);

    while i < lines.len() {
        let line = lines[i];
        let trimmed_start = line.trim_start();
        let indent = line.len() - trimmed_start.len();

        if indent <= 3
            && let Some((ch, count)) = fence_marker(trimmed_start)
        {
            match fence {
                None => {
                    // CommonMark §4.5: backtick code fence info strings cannot contain backticks,
                    // so inline code spans like ```` ```foo``` ```` at line start do not open a fence.
                    if ch != '`' || !trimmed_start[count..].contains('`') {
                        fence = Some((ch, count));
                        i += 1;
                        continue;
                    }
                }
                Some((open_ch, open_count)) if open_ch == ch && count >= open_count => {
                    // 闭合围栏之后只能跟空白。
                    let rest = trimmed_start[count..].trim();
                    if rest.is_empty() {
                        fence = None;
                        i += 1;
                        continue;
                    }
                }
                _ => {}
            }
        }

        if fence.is_some() {
            i += 1;
            continue;
        }

        if indent <= 3
            && let Some((level, title)) = parse_atx_heading(trimmed_start)
        {
            headings.push(HeadingItem {
                level,
                line: i + 1,
                text: title,
            });
            i += 1;
            continue;
        }

        if i + 1 < lines.len() {
            let content = line.trim();
            if !content.is_empty()
                && !content.starts_with('>')
                && let Some(level) = parse_setext_underline(lines[i + 1])
            {
                headings.push(HeadingItem {
                    level,
                    line: i + 1,
                    text: content.to_owned(),
                });
                i += 2;
                continue;
            }
        }

        i += 1;
    }

    headings
}

fn fence_marker(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    (count >= 3).then_some((first, count))
}

fn parse_atx_heading(trimmed: &str) -> Option<(u8, String)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let body = rest.trim();
    // 去掉 CommonMark 规定的行尾闭合 `#` 序列（前面须有空白或整行全是 `#`）。
    let without_closing = body.trim_end_matches('#');
    let text = if without_closing.len() < body.len()
        && (without_closing.is_empty() || without_closing.ends_with([' ', '\t']))
    {
        without_closing.trim()
    } else {
        body
    };
    Some((hashes as u8, text.to_owned()))
}

fn parse_setext_underline(line: &str) -> Option<u8> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().all(|c| c == '=') {
        return Some(1);
    }
    if trimmed.chars().all(|c| c == '-') {
        return Some(2);
    }
    None
}

fn frontmatter_end_line(lines: &[&str]) -> usize {
    let Some(&first_raw) = lines.first() else {
        return 0;
    };
    let first = first_raw.trim_start_matches('\u{feff}').trim();
    match first {
        "---" => {
            for (idx, line) in lines.iter().enumerate().skip(1) {
                let t = line.trim();
                if t == "---" || t == "..." {
                    return idx + 1;
                }
            }
            0
        }
        "+++" => {
            for (idx, line) in lines.iter().enumerate().skip(1) {
                if line.trim() == "+++" {
                    return idx + 1;
                }
            }
            0
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{HeadingItem, extract_headings};

    #[test]
    fn skips_yaml_frontmatter_and_preserves_body_line_numbers() {
        let doc = "\
---
title: Test
# comment inside yaml
date: 2026-12-12
---

# Top Heading

Body Setext
---

## Sub Heading
";
        assert_eq!(
            extract_headings(doc),
            vec![
                HeadingItem {
                    level: 1,
                    line: 7,
                    text: "Top Heading".to_owned(),
                },
                HeadingItem {
                    level: 2,
                    line: 9,
                    text: "Body Setext".to_owned(),
                },
                HeadingItem {
                    level: 2,
                    line: 12,
                    text: "Sub Heading".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn skips_toml_and_dot_closed_frontmatter_with_bom() {
        let yaml_dots = "\u{feff}---\nkey: val\n...\n# First\n";
        assert_eq!(
            extract_headings(yaml_dots),
            vec![HeadingItem {
                level: 1,
                line: 4,
                text: "First".to_owned(),
            }]
        );

        let toml = "+++\ntitle = \"hi\"\n# ignored\n+++\n## Second\n";
        assert_eq!(
            extract_headings(toml),
            vec![HeadingItem {
                level: 2,
                line: 5,
                text: "Second".to_owned(),
            }]
        );
    }

    #[test]
    fn keeps_headings_when_leading_dashes_are_unclosed() {
        let doc = "---\n\n# Real Heading\n";
        assert_eq!(
            extract_headings(doc),
            vec![HeadingItem {
                level: 1,
                line: 3,
                text: "Real Heading".to_owned(),
            }]
        );
    }
}
