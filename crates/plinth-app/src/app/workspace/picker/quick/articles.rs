//! Rank an article once, then extract text only for rows that survived selection.
use super::dialog::BodySnippet;
use crate::app::workspace::note_search::SearchNote;

pub(super) struct Preview {
    pub heading: Option<BodySnippet>,
    pub snippet: BodySnippet,
    pub at: Option<usize>,
    pub jump: bool,
}

pub(crate) struct Detail {
    pub(crate) title: BodySnippet,
    pub(crate) body: BodySnippet,
}

#[derive(Clone, Copy)]
pub(super) struct ContentMatch {
    pub score: u16,
    pub infix: bool,
    pub at: usize,
    pub heading: bool,
}

pub(super) fn preview(
    note: &SearchNote,
    matched: Option<ContentMatch>,
    words: &[&str],
    name_hit: bool,
    label: Option<BodySnippet>,
) -> Option<Preview> {
    let heading = note.heading.trim();
    // A title or alias is shown in its own coordinates, paired with the real
    // filename. A hit deeper in the article gets the matching sentence instead.
    if let Some(label) = label {
        let snippet = if let Some(m) = matched.filter(|m| !m.heading || label.text != heading) {
            extract_body_snippet(&note.body, note.original(), m.at, words)
        } else {
            BodySnippet {
                text: note.title.clone(),
                marks: Vec::new(),
            }
        };
        return Some(Preview {
            heading: Some(label),
            snippet,
            at: matched.map(|m| m.at),
            jump: !name_hit || matched.is_some_and(|m| !m.heading),
        });
    }
    let use_heading = !heading.is_empty() && (!name_hit || matched.is_some_and(|m| m.heading));
    let mut snippet = if let Some(m) = matched {
        extract_body_snippet(&note.body, note.original(), m.at, words)
    } else {
        BodySnippet {
            text: String::new(),
            marks: Vec::new(),
        }
    };

    // An English file name paired with a translated H1 is often the best clue.
    // Avoid repeating either title in the excerpt below it.
    if snippet.text.is_empty() || snippet.text.trim() == heading {
        let hint = if !use_heading && heading != note.title {
            heading
        } else {
            ""
        };
        let mut text = hint.chars().take(90).collect::<String>();
        if let Some(lead) = note
            .original()
            .lines()
            .map(str::trim)
            .find(|s| !s.is_empty() && *s != heading && *s != note.title)
        {
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.extend(lead.chars().take(90));
        }
        if !text.is_empty() {
            snippet = marked(text, words);
        } else if use_heading {
            snippet = marked(note.title.clone(), &[]);
        }
    }
    if snippet.text.is_empty() {
        return None;
    }
    Some(Preview {
        heading: use_heading.then(|| marked(heading.chars().take(200).collect(), words)),
        snippet,
        at: matched.map(|m| m.at),
        jump: !name_hit || matched.is_some_and(|m| !m.heading),
    })
}

/// Show the first readable paragraph for a title hit. For a body hit keep
/// the surrounding passage, even when the list row used the translated H1.
pub(super) fn detail(note: &SearchNote, at: Option<usize>, query: &str) -> Detail {
    let words = super::relevance::terms(query);
    let heading = note.heading.trim();
    let title = if heading.is_empty() {
        &note.title
    } else {
        heading
    };
    let body = &note.body;
    let first = body
        .split_once('\n')
        .map_or(body.as_str(), |(line, _)| line);
    let intro = if first.trim() == title || first.trim() == title.to_lowercase() {
        (first.len() + 1).min(body.len())
    } else {
        0
    };
    let at = at.unwrap_or(intro).max(intro);
    let before = &body[intro..at];
    let start = before
        .char_indices()
        .rev()
        .take(30)
        .take_while(|(_, c)| *c != '\n')
        .last()
        .map_or(at, |(i, _)| intro + i);
    let start = if before.chars().nth(96).is_none() && before.matches('\n').count() <= 1 {
        intro
    } else {
        start
    };
    let end = body[start..]
        .char_indices()
        .nth(420)
        .map_or(body.len(), |(i, _)| start + i);
    let mut text = String::new();
    let original = original_text(body, note.original(), start, end);
    for line in original.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if !text.is_empty() {
            text.push('\n');
        } else if start > intro && !body[..start].ends_with('\n') {
            text.push('…');
        }
        text.push_str(line);
    }
    if end < body.len() {
        text.push('…');
    }
    Detail {
        title: marked(title.chars().take(200).collect(), &words),
        body: marked(text, &words),
    }
}

fn original_text<'a>(body: &'a str, original: &'a str, start: usize, end: usize) -> &'a str {
    let part = &body[start..end];
    original
        .get(start..end)
        .filter(|s| s.to_lowercase() == part && s.chars().count() == part.chars().count())
        .unwrap_or(part)
}

fn marked(text: String, words: &[&str]) -> BodySnippet {
    let lower = super::relevance::normalize(&text);
    let mut marks = Vec::new();
    if lower.chars().count() == text.chars().count() {
        for word in words {
            for (at, hit) in lower.match_indices(word) {
                let i = lower[..at].chars().count();
                marks.extend(i..i + hit.chars().count());
            }
        }
    }
    marks.sort_unstable();
    marks.dedup();
    BodySnippet { text, marks }
}

/// 匹配位置是小写索引中的字节偏移，显示时尽量还原大小写。
fn extract_body_snippet(body: &str, preview: &str, at: usize, words: &[&str]) -> BodySnippet {
    let start = body[..at]
        .char_indices()
        .rev()
        .take(16)
        .take_while(|(_, c)| !matches!(c, '\n' | '\r'))
        .last()
        .map_or(at, |(i, _)| i);
    let end = body[start..]
        .char_indices()
        .enumerate()
        .find(|&(n, (i, c))| n == 68 || (i + start >= at && matches!(c, '\n' | '\r')))
        .map_or(body.len(), |(_, (i, _))| start + i);
    let part = &body[start..end];
    let original = original_text(body, preview, start, end);
    let mut text = String::new();
    if start > 0 && !body[..start].ends_with(['\n', '\r']) {
        text.push('…');
    }
    let offset = text.chars().count();
    text.push_str(original);
    if end < body.len() && !body[end..].starts_with(['\n', '\r']) {
        text.push('…');
    }

    let part = plinth_editor::QuickQuery::fold_variants(part);
    let mut marks = Vec::new();
    for word in words {
        for (pos, hit) in part.match_indices(word) {
            let i = offset + part[..pos].chars().count();
            marks.extend(i..i + hit.chars().count());
        }
    }
    marks.sort_unstable();
    marks.dedup();
    BodySnippet { text, marks }
}
