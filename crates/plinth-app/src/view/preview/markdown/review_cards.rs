//! Non-interactive copies of removed content. Use a separate layout and
//! only retain paint runs. Old links, tasks, images, etc. have no actions.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::super::*;
    use crate::app::preview::markdown::laid::LayoutInput;
    use crate::app::review::inline::{Card, Data};
    use plinth_richtext::Decoration;
    use plinth_richtext::layout::{Key, Laid};
    use plinth_richtext::review::ReviewHunk;
    use std::ops::Range;

    pub(in crate::view) fn build(
        app: &App,
        frame: &mut Frame<'_>,
        key: Key,
        parsed: &plinth_preview::markdown::Markdown,
        data: &Data,
    ) -> (Vec<Card>, Vec<Decoration>) {
        let mut cards = Vec::with_capacity(data.hunks.len());
        let mut decorations = Vec::new();
        for (index, hunk) in data.hunks.iter().enumerate() {
            let mut card = Card::default();
            if hunk.has_yaml() {
                literal(
                    &mut card,
                    frame,
                    key,
                    &hunk.removed[..hunk.old_yaml],
                    &hunk.red,
                    0,
                    Literal::Source(false),
                );
                literal(
                    &mut card,
                    frame,
                    key,
                    &data.text[hunk.source.start..hunk.source.start + hunk.new_yaml],
                    &hunk.green,
                    hunk.source.start,
                    Literal::Source(true),
                );
            }
            typeset(app, frame, key, hunk, &mut card);
            for r in &hunk.old_targets {
                literal(
                    &mut card,
                    frame,
                    key,
                    &hunk.removed[r.clone()],
                    &hunk.red,
                    r.start,
                    Literal::Destination(false),
                );
            }
            for r in &hunk.new_targets {
                literal(
                    &mut card,
                    frame,
                    key,
                    &data.text[r.clone()],
                    &hunk.green,
                    r.start,
                    Literal::Destination(true),
                );
            }
            let after = hunk.source.start == data.text.len() && !hunk.has_yaml();
            // In a whitespace gap anchor before the following block, not above
            // the last unrelated paragraph. EOF deletions follow the final block.
            let anchor = if after {
                hunk.source.start
            } else {
                let i = parsed
                    .ranges
                    .partition_point(|r| r.end <= hunk.source.start);
                parsed
                    .ranges
                    .get(i)
                    .map_or(hunk.source.start, |r| r.start.max(hunk.source.start))
            };
            // Leave the capsule a landing area before the property controls or
            // the next unrelated paragraph. The padding itself is not selectable.
            let slot = if hunk.has_yaml() || hunk.source.is_empty() {
                card.height + 27.0
            } else {
                card.height
            };
            // Full-line replacements already have a tinted band. Reserve
            // stronger emphasis for small edits inside otherwise stable prose.
            let dense = |marks: &[Range<usize>], len: usize| {
                marks.iter().map(Range::len).sum::<usize>() > len / 2
            };
            card.dense_red = dense(&hunk.red, hunk.removed.len());
            card.dense_green = dense(&hunk.green, hunk.source.len());
            let green = app
                .palette
                .git_added
                .alpha(emphasis(&app.palette, card.dense_green));
            hunk.decorate(index, anchor, after, slot, green, &mut decorations);
            cards.push(card);
        }
        (cards, decorations)
    }

    fn typeset(app: &App, frame: &mut Frame<'_>, key: Key, hunk: &ReviewHunk, card: &mut Card) {
        let y = card.height;
        let previous = card.runs.len();
        let raw = &hunk.removed[hunk.old_yaml..];
        let Some(parsed) = hunk.removed_body.as_deref() else {
            return;
        };
        let colors = plinth_typeset::Colors::from_theme(app.theme_variant());
        let style = app.theme_variant().style;
        let p = &app.palette;
        let md = &app.preview.markdown;
        let checked = app.editor.active().is_some_and(|d| md.is_checked(d));
        let token = |kind| p.token(kind);
        let token_style = |kind| p.token_style(kind);
        let mut memo = crate::app::preview::markdown::laid::Memo::default();
        let input = LayoutInput {
            paragraph_starts: &[],
            rope: None,
            preedit: "",
            surface: p.editor_bg,
            accent: p.accent,
            colors,
            style: &style,
            dark: p.dark,
            token: &token,
            token_style: Some(&token_style),
            images: &md.images,
            image_path: &|_| None,
            memo: &mut memo,
            toggled: &md.toggled,
            editable: false,
            checked,
            properties: None,
            decorations: None,
            table_widths: None,
            table_widths_rev: 0,
            base_embeds: None,
            base_embeds_rev: 0,
            source_drawer: None,
            hidden_blocks: &[],
            hidden_blocks_rev: 0,
        };
        let card_key = Key {
            hide_front_matter: false,
            mermaid_enabled: false,
            horizontal_scroll: false,
            code_toolbar: false,
            ..key
        };
        let laid = Laid::build(input, frame, parsed, card_key, 0, None, vec![], None, None).0;
        for (_, top, block) in laid.iter_blocks() {
            for item in block.items() {
                let mut run = item.clone();
                match &mut run {
                    Item::Text {
                        x,
                        baseline,
                        color,
                        span,
                        ..
                    } => {
                        // Ordered markers are right-aligned outside the text indent.
                        if span.is_none() {
                            card.marker_overhang = card.marker_overhang.max(-*x);
                        }
                        *baseline += top + y;
                        *color = color.alpha(color.a * 0.68);
                    }
                    Item::Fill { rect, color, .. } | Item::Corners { rect, color, .. } => {
                        rect.y += top + y;
                        *color = color.alpha(color.a * 0.55);
                    }
                    Item::Check { rect, checked, .. } => {
                        rect.y += top + y;
                        card.checks.push((*rect, *checked));
                        continue;
                    }
                    _ => continue,
                }
                card.runs.push(run);
            }
        }
        if card.checks.is_empty()
            && !card.runs[previous..]
                .iter()
                .any(|run| matches!(run, Item::Text { .. }))
        {
            card.runs.truncate(previous);
            literal(
                card,
                frame,
                key,
                raw,
                &hunk.red,
                hunk.old_yaml,
                Literal::Source(false),
            );
        } else {
            let height = laid.height.max(key.base * 1.4);
            card.height += height;
            card.background
                .push((Rect::new(0.0, y, key.width, height), false));
            for r in &hunk.red {
                let span =
                    r.start.saturating_sub(hunk.old_yaml)..r.end.saturating_sub(hunk.old_yaml);
                card.words
                    .extend(laid.mark_rects(span).into_iter().map(|rect| {
                        (
                            Rect {
                                y: rect.y + y,
                                ..rect
                            },
                            false,
                        )
                    }));
            }
        }
    }

    fn emphasis(p: &Palette, dense: bool) -> f32 {
        match (dense, p.dark) {
            (true, _) => 0.055,
            (false, true) => 0.30,
            (false, false) => 0.19,
        }
    }

    enum Literal {
        Source(bool),
        Destination(bool),
    }

    // Properties may be rendered as controls with no source span. Show the old
    // and new YAML slices together, even for a hidden or collapsed property pane.
    fn literal(
        card: &mut Card,
        frame: &mut Frame<'_>,
        key: Key,
        text: &str,
        words: &[Range<usize>],
        offset: usize,
        kind: Literal,
    ) {
        if text.is_empty() {
            return;
        }
        let (added, caption) = match kind {
            Literal::Source(added) => (added, None),
            Literal::Destination(added) => (
                added,
                Some(if added {
                    t!("workspace-review-new-link")
                } else {
                    t!("workspace-review-old-link")
                }),
            ),
        };
        let size = key.base * if caption.is_some() { 0.76 } else { 0.88 };
        let step = size * 1.62;
        let y = card.height;
        let faux = plinth_render::Faux::default();
        let mut x = 8.0;
        if let Some(caption) = caption {
            card.runs.push(Item::Text {
                x,
                baseline: y + step * 0.72,
                text: caption.into(),
                font: FontKind::Ui,
                faux,
                size,
                color: key.text.alpha(0.64),
                span: None,
            });
            x += frame.measure(FontKind::Ui, size, caption) + 10.0;
            if x > key.width * 0.55 {
                x = 8.0;
                card.height += step;
            }
        }
        let mut line_start = offset;
        for line in plinth_core::diff::lines(text) {
            let mut s = line.trim_end_matches(['\r', '\n']);
            loop {
                let mut width = 0.0;
                let mut end = s.len();
                for (i, c) in s.char_indices() {
                    width += frame.advance_faux(FontKind::Mono, faux, size, c);
                    if i > 0 && width > key.width - x - 12.0 {
                        end = i;
                        break;
                    }
                }
                let row = &s[..end];
                for word in words
                    .iter()
                    .skip_while(|w| w.end <= line_start)
                    .take_while(|w| w.start < line_start + end)
                {
                    let a = word.start.saturating_sub(line_start);
                    let b = (word.end - line_start).min(end);
                    let left = frame.measure(FontKind::Mono, size, &row[..a]);
                    let w = frame.measure(FontKind::Mono, size, &row[a..b]);
                    card.words
                        .push((Rect::new(x + left, card.height + 2.0, w, step - 4.0), added));
                }
                card.runs.push(Item::Text {
                    x,
                    baseline: card.height + step * 0.72,
                    text: row.into(),
                    font: FontKind::Mono,
                    faux,
                    size,
                    color: key.text.alpha(if added { 1.0 } else { 0.68 }),
                    span: None,
                });
                card.height += step;
                if end == s.len() {
                    break;
                }
                s = &s[end..];
                line_start += end;
            }
            line_start += s.len() + line.len() - line.trim_end_matches(['\r', '\n']).len();
        }
        card.background
            .push((Rect::new(0.0, y, key.width, card.height - y), added));
    }

    pub(in crate::view) fn paint(
        frame: &mut Frame<'_>,
        card: &Card,
        r: Rect,
        p: &Palette,
        clip: Rect,
    ) {
        let clip = Rect::new(
            r.x - card.marker_overhang,
            r.y,
            r.w + card.marker_overhang,
            r.h,
        )
        .intersect(clip);
        let moved = |q: Rect| Rect::new(q.x + r.x, q.y + r.y, q.w, q.h);
        for &(q, added) in &card.background {
            let color = if added { p.git_added } else { p.git_deleted };
            frame.rect_clipped(moved(q), color.alpha(0.095), 3.0, clip);
        }
        for &(q, added) in &card.words {
            let color = if added { p.git_added } else { p.git_deleted };
            let dense = if added {
                card.dense_green
            } else {
                card.dense_red
            };
            frame.rect_clipped(moved(q), color.alpha(emphasis(p, dense)), 2.0, clip);
        }
        super::super::decorations::draw_items(frame, &card.runs, (r.x, r.y), clip, true);
        // Paint the old checkbox without registering an editable hit target.
        for &(rect, checked) in &card.checks {
            super::super::items::draw_check(frame, p, moved(rect), checked, clip);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use crate::app::App;
    use crate::app::review::inline::{Card, Data};
    use plinth_render::Frame;
    use plinth_richtext::Decoration;
    use plinth_richtext::layout::Key;

    pub(in crate::view) fn build(
        _app: &App,
        _frame: &mut Frame<'_>,
        _key: Key,
        _parsed: &plinth_preview::markdown::Markdown,
        _data: &Data,
    ) -> (Vec<Card>, Vec<Decoration>) {
        (Vec::new(), Vec::new())
    }
}

pub(super) use imp::*;
