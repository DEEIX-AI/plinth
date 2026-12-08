//! Keep Markdown block and table syntax from splitting recognized mathematics.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

pub(super) struct Protected {
    pub(super) text: String,
    latex: String,
    has_latex_delims: bool,
    swapped: Vec<usize>,
    table_formulas: Vec<Range<usize>>,
}

impl Protected {
    /// Restore byte-for-byte source content and delimiter flavor after parsing `self.text`.
    pub(super) fn restore(
        &self,
        mut event: Event<'_>,
        local_range: &Range<usize>,
        orig_slice: &str,
    ) -> Event<'static> {
        if self
            .table_formulas
            .binary_search_by_key(&local_range.start, |range| range.start)
            .is_ok_and(|index| self.table_formulas[index] == *local_range)
        {
            match &mut event {
                Event::InlineMath(value) => {
                    let source = &self.latex[local_range.clone()];
                    if source.len() >= 2 {
                        *value = source[1..source.len() - 1].replace("\\|", "|").into();
                    }
                }
                Event::DisplayMath(value) => {
                    let source = &self.latex[local_range.clone()];
                    if source.len() >= 4 {
                        *value = source[2..source.len() - 2].replace("\\|", "|").into();
                    }
                }
                _ => {}
            }
        }

        let k = self.swapped.partition_point(|&at| at < local_range.start);
        let has_swapped = self.swapped.get(k).is_some_and(|&at| at < local_range.end);
        if has_swapped {
            match &mut event {
                Event::Text(value)
                | Event::Code(value)
                | Event::InlineMath(value)
                | Event::DisplayMath(value) => {
                    if let Some(restored) = super::delims::unprotect(value) {
                        *value = restored.into();
                    }
                }
                _ => {}
            }
        }

        if self.has_latex_delims
            && let Event::DisplayMath(value) = event
        {
            let (inline, restored) = super::delims::restore(orig_slice, &value);
            return if inline {
                Event::InlineMath(restored.into_owned().into())
            } else {
                Event::DisplayMath(restored.into_owned().into())
            };
        }

        event.into_static()
    }
}

fn line_table_formulas(line: &str, options: Options) -> Vec<Range<usize>> {
    Parser::new_ext(line, options - Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let event = super::filter_dollar_digit(event, &range, line);
            (matches!(event, Event::InlineMath(_) | Event::DisplayMath(_))
                && line[range.clone()].contains('|'))
            .then_some(range)
        })
        .collect()
}

pub(super) fn table_formulas(line: &str) -> Vec<Range<usize>> {
    if !line.contains('|')
        || (!line.contains('$') && !line.contains("\\(") && !line.contains("\\["))
    {
        return Vec::new();
    }
    let masked = super::delims::mask(line, super::options());
    line_table_formulas(&masked, super::options())
}

fn mask_table_pipes(latex: &str, options: Options) -> (Option<String>, Vec<Range<usize>>) {
    if !options.contains(Options::ENABLE_TABLES) || !latex.contains('$') || !latex.contains('|') {
        return (None, Vec::new());
    }
    let mut masked: Option<String> = None;
    let mut candidates = Vec::new();
    let mut start = 0;
    for line in latex.split_inclusive('\n') {
        for span in line_table_formulas(line, options) {
            let range = start + span.start..start + span.end;
            let out = masked.get_or_insert_with(|| latex.to_owned());
            let mut escaped = false;
            for (i, byte) in latex[range.clone()].bytes().enumerate() {
                if byte == b'|' && !escaped {
                    let at = range.start + i;
                    out.replace_range(at..at + 1, ":");
                }
                escaped = byte == b'\\' && !escaped;
            }
            candidates.push(range);
        }
        start += line.len();
    }
    let Some(mut masked) = masked else {
        return (None, Vec::new());
    };
    let found = |list: &[Range<usize>], range: &Range<usize>| {
        list.binary_search_by_key(&range.start, |r| r.start)
            .is_ok_and(|i| list[i] == *range)
    };
    let mut table = false;
    let mut confirmed = Vec::new();
    for (event, range) in Parser::new_ext(&masked, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Table(_)) => table = true,
            Event::End(TagEnd::Table) => table = false,
            Event::InlineMath(_) | Event::DisplayMath(_) if table && found(&candidates, &range) => {
                confirmed.push(range);
            }
            _ => {}
        }
    }
    if confirmed.is_empty() {
        return (None, confirmed);
    }
    for range in candidates {
        if !found(&confirmed, &range) {
            masked.replace_range(range.clone(), &latex[range]);
        }
    }
    (Some(masked), confirmed)
}

pub(super) fn protect(source: &str, options: Options) -> Option<Protected> {
    if !options.contains(Options::ENABLE_MATH) {
        return None;
    }
    let masked_delims = super::delims::mask(source, options);
    let has_latex_delims = matches!(masked_delims, Cow::Owned(_));
    let (latex, swapped) = match masked_delims {
        Cow::Borrowed(text) => super::delims::protect(text),
        Cow::Owned(masked) => {
            let (protected, swapped) = super::delims::protect(&masked);
            (Cow::Owned(protected.into_owned()), swapped)
        }
    };
    let (table_masked, table_formulas) = mask_table_pipes(&latex, options);
    if !has_latex_delims && swapped.is_empty() && table_masked.is_none() {
        return None;
    }
    let latex_owned = latex.into_owned();
    let text = table_masked.unwrap_or_else(|| latex_owned.clone());
    Some(Protected {
        text,
        latex: latex_owned,
        has_latex_delims,
        swapped,
        table_formulas,
    })
}
