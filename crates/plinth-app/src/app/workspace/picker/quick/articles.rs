//! Rank an article once, then extract text only for rows that survived selection.
use super::{SearchField, dialog::BodySnippet};
use crate::app::workspace::note_search::SearchNote;

pub(super) struct Preview {
    pub heading: Option<BodySnippet>,
    pub snippet: BodySnippet,
}

#[derive(Clone, Copy)]
pub(super) struct ContentMatch {
    pub score: u8,
    pub at: usize,
    heading: bool,
}

pub(super) fn find(
    note: &SearchNote,
    field: SearchField,
    phrase: &str,
    words: &[&str],
) -> Option<ContentMatch> {
    if field == SearchField::Name {
        return None;
    }
    // In body mode a word in the file name cannot satisfy part of a query.
    let name = if field == SearchField::Body {
        ""
    } else {
        &note.title_key
    };
    let (split, at) = body_match(&note.body, name, phrase, words)?;
    let title = note.heading.to_lowercase();
    let heading = title.contains(phrase);
    let score = if title == phrase {
        105
    } else if heading {
        92
    } else if split {
        38
    } else {
        54 + note.body[at + phrase.len()..]
            .match_indices(phrase)
            .take(4)
            .count() as u8
            * 2
    };
    Some(ContentMatch { score, at, heading })
}

pub(super) fn preview(
    note: &SearchNote,
    matched: Option<ContentMatch>,
    words: &[&str],
    name_hit: bool,
) -> Option<Preview> {
    let heading = note.heading.trim();
    let use_heading = !heading.is_empty() && (!name_hit || matched.is_some_and(|m| m.heading));
    let intro = note
        .excerpt
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty() && *s != heading && *s != note.title);
    let mut snippet = if let Some(m) = matched {
        extract_body_snippet(&note.body, &note.excerpt, m.at, words)
    } else {
        BodySnippet {
            text: String::new(),
            marks: Vec::new(),
        }
    };

    // An English file name paired with a translated H1 is often the best clue.
    // Avoid repeating either title in the excerpt below it.
    if snippet.text.is_empty()
        || snippet.text.trim() == heading
        || (name_hit && !use_heading && !heading.is_empty() && heading != note.title)
    {
        let hint = if !use_heading && heading != note.title {
            heading
        } else {
            ""
        };
        let mut text = hint.chars().take(90).collect::<String>();
        if let Some(lead) = intro {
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
    })
}

fn marked(text: String, words: &[&str]) -> BodySnippet {
    let lower = text.to_lowercase();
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
fn body_match(body: &str, title: &str, phrase: &str, words: &[&str]) -> Option<(bool, usize)> {
    if let Some(at) = body.find(phrase) {
        return Some((false, at));
    }
    if words.len() < 2 {
        return None;
    }
    let mut first = usize::MAX;
    for word in words {
        if let Some(at) = body.find(word) {
            first = first.min(at);
        } else if !title.contains(word) {
            return None;
        }
    }
    (first != usize::MAX).then_some((true, first))
}

/// 以真实命中位置截取摘要。预览只保留前 3000 个字，之后仍可从小写索引截取。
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
    let original = preview
        .get(start..end)
        .filter(|s| s.to_lowercase() == part && s.chars().count() == part.chars().count())
        .unwrap_or(part);
    let mut text = String::new();
    if start > 0 && !body[..start].ends_with(['\n', '\r']) {
        text.push('…');
    }
    let offset = text.chars().count();
    text.push_str(original);
    if end < body.len() && !body[end..].starts_with(['\n', '\r']) {
        text.push('…');
    }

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
