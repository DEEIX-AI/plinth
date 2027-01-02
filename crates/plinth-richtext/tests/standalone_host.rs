//! Integration tests verifying `plinth-richtext` works end-to-end as a standalone host
//! without depending on `plinth-app`, `plinth-preview`, or `winit`.

use std::collections::HashSet;
use std::ops::Range;

use plinth_core::{Change, EditKind, History, Selection, Transaction};
use plinth_render::{Color, Renderer};
use plinth_richtext::{
    BASE_RATIO, ByteOffset, Decoration, DecorationId, DecorationLayer, DocumentSession, Key, Laid,
    LayoutInput, MarkStyle, Memo, NEAR_BLOCKS, Near, PAD, SessionInput, SourceBridge,
    follow_caret_scroll, row_affinity, vertical_move_target, visible_position,
};
use plinth_theme::TypesetStyle;
use plinth_typeset::Colors;
use ropey::Rope;

struct Harness {
    width: f32,
    base: f32,
    paragraph_starts: Vec<usize>,
    rope: Rope,
    history: History,
    selection: Selection,
    session: DocumentSession<u64>,
    memo: Memo,
    toggled: HashSet<u64>,
    renderer: Renderer,
    serial: usize,
}

impl Harness {
    fn new(doc: &str) -> Self {
        let rope = Rope::from_str(doc);
        let mut session = DocumentSession::default();
        session.reset(Some(42));
        session.dispatch(SessionInput::Settle {
            rope: &rope,
            edit: None,
        });
        let renderer =
            Renderer::offscreen(760.0, 520.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
        Self {
            width: 696.0,
            base: 13.0,
            rope,
            paragraph_starts: Vec::new(),
            history: History::default(),
            selection: Selection::point(0),
            session,
            memo: Memo::default(),
            toggled: HashSet::new(),
            renderer,
            serial: 1,
        }
    }

    fn key(&self) -> Key {
        Key {
            width: self.width,
            base: self.base * BASE_RATIO,
            line_height: 1.55,
            paragraph_gap: 0.7,
            first_line_indent: 0,
            text_direction: plinth_richtext::layout::TextDirection::Auto,
            letter_spacing: 0.0,
            body_weight: None,
            fonts: 1,
            theme_rev: 1,
            text: Color::hex(0x222222),
            background: Color::hex(0xffffff),
            images: 0,
            numbers: false,
            draft_heading: None,
            code_tab_width: 4,
            tall: 400.0,
            horizontal_scroll: true,
            code_toolbar: false,
            code_word_wrap: true,
            table_horizontal_scroll: true,
            task_strikethrough: true,
            mermaid_enabled: true,
            math_left_align: false,
            hide_front_matter: false,
            hide_syntax: false,
            base_embeds_rev: 0,
        }
    }

    fn live_leaf(&self) -> Option<plinth_richtext::LiveLeaf> {
        let parsed = self.session.parsed.as_ref()?;
        let caret = self
            .rope
            .char_to_byte(self.selection.head.min(self.rope.len_chars()));
        let rev = self.history.version();
        SourceBridge::new(&self.rope, parsed, rev, Some(rev)).leaf_at(caret)
    }

    fn layout(&mut self, preedit: &str) {
        let laid = self.render(preedit, None);
        self.session.mount_view(laid);
    }

    // Feed identical content, cursor, IME and style into both layout paths.
    // A requested incremental render must actually patch, never silently rebuild.
    fn render(&mut self, preedit: &str, previous: Option<Laid>) -> Laid {
        self.serial += 1;
        self.render_frame(preedit, previous, None, None).unwrap()
    }

    fn render_frame(
        &mut self,
        preedit: &str,
        mut previous: Option<Laid>,
        mut near: Option<Near>,
        mut budget: Option<plinth_richtext::layout::LayoutBudget<'_>>,
    ) -> Option<Laid> {
        let key = self.key();
        let parsed = self.session.parsed.as_ref().unwrap().clone();
        let live = self.live_leaf();
        let accent = Color::hex(0x3574f0);
        let colors = Colors::new(key.text, Color::hex(0x707070), accent, false);
        let mut out = None;
        let serial = self.serial;
        self.renderer.draw(|frame| {
            let token = |_| Color::hex(0x005cc5);
            let image_path = |_: &str| None;
            let input = LayoutInput {
                paragraph_starts: &self.paragraph_starts,
                style: &TypesetStyle::BUILTIN,
                rope: Some(&self.rope),
                preedit,
                surface: key.background,
                accent,
                colors,
                dark: false,
                token: &token,
                token_style: None,
                images: &(),
                image_path: &image_path,
                memo: &mut self.memo,
                toggled: &self.toggled,
                editable: true,
                checked: true,
                properties: None,
                decorations: Some(&self.session.decorations),
                table_widths: None,
                table_widths_rev: 0,
                base_embeds: None,
                base_embeds_rev: 0,
                source_drawer: None,
                hidden_blocks: &[],
                hidden_blocks_rev: 0,
            };
            if let Some(mut laid) = previous.take() {
                let near = Near {
                    rows: (0.0, 520.0),
                    blocks: std::iter::once(0..parsed.blocks.len().min(NEAR_BLOCKS)).collect(),
                };
                let wanted = laid
                    .patch_edited(
                        input,
                        &mut frame.measurer(),
                        &parsed,
                        serial,
                        live.as_ref(),
                        near,
                    )
                    .expect("expected incremental layout");
                assert!(wanted.is_empty());
                out = Some(laid);
                return;
            }
            let (laid, wanted) = Laid::build_frame(
                input,
                &mut frame.measurer(),
                &parsed,
                key,
                serial,
                live.as_ref(),
                Vec::new(),
                None,
                near.take(),
                budget.take(),
            );
            assert!(wanted.is_empty());
            if let Some(mut laid) = laid {
                laid.place(PAD, PAD, None);
                out = Some(laid);
            }
        });
        out
    }

    fn apply(&mut self, tx: Transaction) {
        let byte_start = self
            .rope
            .char_to_byte(tx.changes.first().map_or(0, |c| c.start));
        let old_bytes: usize = tx.changes.iter().map(|c| c.removed.len()).sum();
        let new_bytes: usize = tx.changes.iter().map(|c| c.inserted.len()).sum();
        tx.apply(&mut self.rope);
        self.selection = tx.after;
        self.history.push(tx);
        self.session.dispatch(SessionInput::Settle {
            rope: &self.rope,
            edit: Some((
                ByteOffset::range(byte_start..byte_start + old_bytes),
                ByteOffset::range(byte_start..byte_start + new_bytes),
            )),
        });
    }
}

#[test]
fn bounded_layout_resumes_without_publishing_partial_text_or_caret_positions() {
    let doc = "# 第一节\r\n\r\nalpha\r\n\r\n\r\nsecond\r\n\r\n- third\r\n\r\n末段";
    let mut host = Harness::new(doc);
    host.selection = Selection::point(host.rope.len_chars());
    host.paragraph_starts.push(doc.find("second").unwrap() - 2);
    let blocks = host.session.parsed.as_ref().unwrap().blocks.len();
    assert!(blocks >= 4);
    let mut building = None;
    for i in 1..=blocks {
        let laid = host.render_frame(
            "",
            None,
            None,
            Some(plinth_richtext::layout::LayoutBudget {
                duration: std::time::Duration::ZERO,
                revision: host.history.version(),
                building: &mut building,
            }),
        );
        if i < blocks {
            assert!(laid.is_none() && building.is_some());
        } else {
            assert!(building.is_none());
            let result = laid.unwrap();
            let fresh = host.render("", None);
            assert_laid_equivalent(&result, &fresh, doc.len());
        }
    }
}

#[test]
fn bounded_layout_yields_between_cached_offscreen_headings() {
    let mut host = Harness::new(&"# Same\n\n".repeat(5));
    let mut building = None;
    for i in 1..=5 {
        let laid = host.render_frame(
            "",
            None,
            Some(Near {
                rows: (0.0, 1.0),
                blocks: Vec::new(),
            }),
            Some(plinth_richtext::layout::LayoutBudget {
                duration: std::time::Duration::ZERO,
                revision: host.history.version(),
                building: &mut building,
            }),
        );
        if i < 5 {
            assert!(laid.is_none());
            assert_eq!(building.as_ref().unwrap().completed_blocks(), i);
        } else {
            let laid = laid.unwrap();
            assert_eq!(laid.block_count(), 5);
            assert!(laid.block_at(4).unwrap().is_shed());
        }
    }
}

#[test]
fn bounded_layout_rechecks_prepared_blocks_after_edit() {
    let mut host = Harness::new("before\n\nsecond\n\nthird\n\nlast");
    let mut building = None;
    let mut step = |host: &mut Harness| {
        host.render_frame(
            "",
            None,
            None,
            Some(plinth_richtext::layout::LayoutBudget {
                duration: std::time::Duration::ZERO,
                revision: host.history.version(),
                building: &mut building,
            }),
        )
    };
    assert!(step(&mut host).is_none());
    assert!(step(&mut host).is_none());
    host.apply(Transaction::new(
        vec![Change {
            start: 0,
            removed: String::new(),
            inserted: "新".to_owned(),
        }],
        Selection::point(0),
        Selection::point(1),
        EditKind::Typing,
    ));
    host.serial += 1;
    let result = (0..3)
        .find_map(|_| step(&mut host))
        .expect("the unchanged second paragraph was already laid out");
    let fresh = host.render("", None);
    assert_laid_equivalent(&result, &fresh, host.rope.len_bytes());
}

fn end_caret(doc: &str) -> (f32, f32, f32) {
    layout_at(doc, doc.len()).caret_point(doc.len()).unwrap()
}

fn layout_at(doc: &str, at: usize) -> Laid {
    layout_with_starts(doc, at, &[])
}

fn layout_with_starts(doc: &str, at: usize, starts: &[usize]) -> Laid {
    let mut host = Harness::new(doc);
    host.paragraph_starts.extend_from_slice(starts);
    host.selection = Selection::point(host.rope.byte_to_char(at));
    host.layout("");
    host.session.layout.take().unwrap()
}

#[test]
fn moving_across_paragraph_breaks_never_reflows_the_document() {
    for keep in [true, false] {
        for eol in ["\n", "\r\n"] {
            let mut baseline = None;
            for n in 2..=12 {
                let doc = format!("正文{}下一段", eol.repeat(n));
                let mut host = Harness::new(&doc);
                host.session.set_preserve_line_breaks(keep);
                host.session.dispatch(SessionInput::Settle {
                    rope: &host.rope,
                    edit: None,
                });
                for k in (0..=n).chain((0..n).rev()) {
                    let pos = 2 + k * eol.len();
                    host.selection = Selection::point(pos);
                    host.layout("");
                    let laid = host.session.layout.as_ref().unwrap();
                    let bounds = (*laid.tops().last().unwrap(), laid.body_bottom());
                    assert_eq!(
                        bounds,
                        *baseline.get_or_insert(bounds),
                        "n={n}, k={k}, keep={keep}, eol={eol:?}"
                    );
                    assert!(laid.caret_point(host.rope.char_to_byte(pos)).is_some());
                }
            }
        }
    }
}

#[test]
fn reloading_collapses_only_top_level_separators_across_block_types() {
    for prefix in ["正文", "# 标题", "- 一\n- 二", "> 引用", "~~~sh\napt\n~~~"] {
        let ordinary = layout_at(&format!("{prefix}\n\n下段"), 0);
        for n in [3, 4, 7, 12] {
            let doc = format!("{prefix}{}下段", "\n".repeat(n));
            let folded = layout_at(&doc, 0);
            assert_eq!(folded.tops(), ordinary.tops(), "{doc:?}");
            let rope = Rope::from_str(&doc);
            let md = plinth_markdown::parse(&doc);
            let bridge = SourceBridge::current(&rope, &md);
            let start = prefix.chars().count();
            assert_eq!(
                visible_position(&bridge, Some(&folded), start + 1, true, 0),
                start + n,
                "{doc:?}"
            );
            assert_eq!(
                visible_position(&bridge, Some(&folded), start + n - 1, false, 0),
                start,
                "{doc:?}"
            );
        }
    }
}

#[test]
fn visible_stops_after_headings_and_fences_keep_the_following_paragraph_in_place() {
    for prefix in ["# 标题", "```shell\napt\n```"] {
        for n in 3..=6 {
            let doc = format!("{prefix}{}下段", "\n".repeat(n));
            let mut host = Harness::new(&doc);
            host.paragraph_starts = (1..=n - 2).step_by(2).map(|k| prefix.len() + k).collect();
            host.selection = Selection::point(prefix.chars().count());
            host.layout("");
            let laid = host.session.layout.as_ref().unwrap();
            let bridge = SourceBridge::current(&host.rope, host.session.parsed.as_deref().unwrap())
                .with_paragraph_starts(&host.paragraph_starts);
            let mut pos = prefix.chars().count();
            for &expected in &host.paragraph_starts {
                pos = visible_position(&bridge, Some(laid), pos + 1, true, 0);
                let at = host.rope.char_to_byte(pos);
                assert_eq!(at, expected);
                let shifted: Vec<_> = host
                    .paragraph_starts
                    .iter()
                    .map(|&p| if p > at { p + "字".len() } else { p })
                    .collect();
                let filled =
                    layout_with_starts(&format!("{}字{}", &doc[..at], &doc[at..]), at, &shifted);
                assert!(
                    (laid.body_bottom() - filled.body_bottom()).abs() < 0.5,
                    "{prefix:?} n={n} at={at}"
                );
            }
        }
    }
}

#[test]
fn blank_navigation_does_not_depend_on_paint_or_parse_timing() {
    for eol in ["\n", "\r\n"] {
        let before = plinth_markdown::parse("结尾");
        let doc = format!("结{}", eol.repeat(4));
        let rope = Rope::from_str(&doc);
        let parsed = plinth_markdown::parse(&doc);
        let starts = ["结".len() + 2 * eol.len(), doc.len()];
        let current = SourceBridge::current(&rope, &parsed).with_paragraph_starts(&starts);
        let pending = SourceBridge::new(&rope, &before, 1, Some(0))
            .with_paragraph_starts(&starts)
            .with_byte_changes(vec![("结".len(), "尾".len(), 4 * eol.len())]);
        let laid = layout_with_starts(&doc, doc.len(), &starts);
        let pos = |row: usize| 1 + row * eol.len();
        for (bridge, frame) in [(&current, Some(&laid)), (&current, None), (&pending, None)] {
            for row in [1, 3] {
                assert_eq!(
                    visible_position(bridge, frame, pos(row), false, 0),
                    pos(row - 1)
                );
                assert_eq!(
                    visible_position(bridge, frame, pos(row), true, 0),
                    pos(row + 1)
                );
            }
        }
    }
}

#[test]
fn reusing_an_empty_row_must_preserve_the_next_hit_and_source_boundaries() {
    let near = Near {
        rows: (0.0, 520.0),
        blocks: Vec::new(),
    };
    for eol in ["\n", "\r\n"] {
        for block in [
            "# 标题",
            "- 子项",
            "> 引用",
            "~~~rs\n代码\n~~~",
            "---",
            "![](a.png)",
        ] {
            let block = block.replace('\n', eol);
            let doc = format!("{block}{}尾段", eol.repeat(6));
            let offsets = [2, 4].map(|k| block.len() + k * eol.len());
            let mut host = Harness::new(&doc);
            host.paragraph_starts.extend(offsets);
            host.selection = Selection::point(host.rope.byte_to_char(offsets[0]));
            host.layout("");
            let laid = host.session.layout.as_ref().unwrap();
            let at = offsets[1];
            host.selection = Selection::point(host.rope.byte_to_char(at));
            let next = host.live_leaf().map(|leaf| leaf.key(""));
            let fresh = layout_with_starts(&doc, at, &offsets);
            let reuse = laid.matches_frame(
                host.key(),
                laid.source,
                next.as_ref(),
                0,
                0,
                0,
                &near,
                520.0,
            );
            if block.starts_with("![]") {
                assert!(reuse, "{doc:?}");
            }
            if reuse {
                for i in 0..fresh.block_count() {
                    assert_eq!(
                        laid.block_range(i),
                        fresh.block_range(i),
                        "{doc:?} block {i}"
                    );
                }
            }
            assert_eq!(laid.caret_point(at), fresh.caret_point(at), "{doc:?}");
            let (x, y, h) = laid.caret_point(at).unwrap();
            assert_eq!(
                laid.source_at(0.0, 0.0, PAD + x, y + h / 2.),
                Some(at),
                "{doc:?}"
            );
        }
    }
}

#[test]
fn navigating_a_blank_run_reuses_layout_and_keeps_raw_offsets_for_edits() {
    let doc = "甲\n\n\n\n\n\n乙";
    let mut host = Harness::new(doc);
    host.paragraph_starts = vec!["甲".len() + 2, "甲".len() + 4];
    host.selection = Selection::point(3);
    host.layout("");
    let laid = host.session.layout.as_ref().unwrap();
    let near = Near {
        rows: (0.0, 520.0),
        blocks: Vec::new(),
    };
    let frame_matches = |host: &Harness, mark: &str| {
        let live = host.live_leaf().unwrap().key(mark);
        laid.matches_frame(host.key(), laid.source, Some(&live), 0, 0, 0, &near, 520.0)
    };
    for k in [2, 4] {
        host.selection = Selection::point(1 + k);
        assert!(frame_matches(&host, ""));
        assert!(!frame_matches(&host, "ni"));
        let at = "甲".len() + k;
        let fresh = layout_with_starts(doc, at, &host.paragraph_starts);
        assert_eq!(laid.block_range(0), fresh.block_range(0));
        assert_eq!(laid.block_range(1), fresh.block_range(1));
        let (x, y, h) = laid.caret_point(at).unwrap();
        assert_eq!(laid.source_at(0.0, 0.0, PAD + x, y + h / 2.0), Some(at));
    }
    host.selection = Selection::point(7);
    assert!(!frame_matches(&host, ""));
    let at = Selection::point(4);
    host.apply(Transaction::new(
        vec![Change {
            start: at.head,
            removed: String::new(),
            inserted: "字".into(),
        }],
        at,
        Selection::point(5),
        EditKind::Typing,
    ));
    host.paragraph_starts[1] += "字".len();
    host.layout("");
    assert_eq!(host.rope.to_string(), "甲\n\n\n字\n\n\n乙");
    let rebuilt = layout_with_starts(
        &host.rope.to_string(),
        "甲\n\n\n字".len(),
        &host.paragraph_starts,
    );
    assert_eq!(host.session.layout.as_ref().unwrap().tops(), rebuilt.tops());
}

#[test]
fn successive_empty_paragraphs_reserve_one_body_row_and_one_margin_each() {
    let key = Harness::new("").key();
    let line = key.base * key.line_height;
    let advance = line + key.base * key.paragraph_gap;
    for n in 2..=12 {
        let doc = format!("正文{}下一段", "\n".repeat(n));
        let starts: Vec<_> = (2..=n - 2).step_by(2).map(|k| "正文".len() + k).collect();
        let laid = layout_with_starts(&doc, 0, &starts);
        let next = *laid.tops().last().unwrap();
        let expected = (1 + starts.len()) as f32 * advance;
        assert!((next - expected).abs() < 0.5, "n={n}: {next} vs {expected}");
        for k in (2..=n - 2).step_by(2) {
            let at = "正文".len() + k;
            let shifted: Vec<_> = starts
                .iter()
                .map(|&p| if p > at { p + "你".len() } else { p })
                .collect();
            let typed =
                layout_with_starts(&format!("{}你{}", &doc[..at], &doc[at..]), at, &shifted);
            assert!(
                (typed.tops().last().unwrap() - next).abs() < 0.5,
                "n={n}, k={k}"
            );
            let (x, y, h) = laid.caret_point(at).unwrap();
            let (tx, ty, th) = typed.caret_point(at).unwrap();
            assert!(
                (x - tx).abs() < 0.5 && (y - ty).abs() < 0.5 && (h - th).abs() < 0.5,
                "n={n}, k={k}, {y} vs {ty}"
            );
        }
    }
}

#[test]
fn pending_breaks_keep_the_caret_on_the_typed_row_and_reflow_only_on_edit() {
    let key = Harness::new("").key();
    let line = key.base * key.line_height;
    let margin = key.base * key.paragraph_gap;
    for (prefix, separate) in [
        ("正文\n", false),
        ("English\r\n", false),
        ("正文  \n", true),
        ("正文\\\n", true),
        ("正文\\\\\n", false),
    ] {
        for suffix in ["", "\n", "\n\n下段"] {
            let at = prefix.len();
            let before = layout_at(&format!("{prefix}{suffix}"), at);
            let after = layout_at(&format!("{prefix}字{suffix}"), at);
            let (_, y, h) = before.caret_point(at).unwrap();
            let (_, typed, typed_h) = after.caret_point(at).unwrap();
            let (_, first, _) = before.caret_point(0).unwrap();
            assert_eq!(y > first + 1.0, separate, "{prefix:?} | {suffix:?}");
            assert!((y - typed).abs() < 0.5 && (h - typed_h).abs() < 0.5);
            // 已折叠的段间空行不额外占高。填字形成硬换行时才会多排一行。
            let removed = match suffix {
                "" => 0.0,
                "\n" if !separate => line + margin,
                "\n" => margin,
                _ if separate => -line,
                _ => 0.0,
            };
            let delta = before.body_bottom() - after.body_bottom();
            assert!(
                (delta - removed).abs() < 0.5,
                "{prefix:?} | {suffix:?}: {delta} vs {removed}"
            );
            if !suffix.is_empty() {
                let other = layout_at(&format!("{prefix}{suffix}"), 0);
                assert_eq!(before.body_bottom(), other.body_bottom());
            }
        }
    }
}

#[test]
fn an_empty_paragraph_and_its_neighbors_keep_their_positions() {
    for nl in ["\n", "\r\n"] {
        for (left, count) in [
            ("正文", 2),
            ("正文", 3),
            ("正文", 4),
            ("# 标题", 1),
            ("# 标题", 2),
            ("```sh\napt\n```", 2),
        ] {
            let prefix = format!("{left}{}", nl.repeat(count));
            let at = prefix.len();
            for right in ["下段", "## 标题", "\n\n下段"] {
                let suffix = format!("{nl}{nl}{right}");
                let before = layout_with_starts(&format!("{prefix}{suffix}"), at, &[at]);
                let after = layout_at(&format!("{prefix}字{suffix}"), at);
                let empty = before.caret_point(at).unwrap();
                let typed = after.caret_point(at).unwrap();
                let next = |layout: &Laid| *layout.tops().last().unwrap();
                assert!(
                    (next(&before) - next(&after)).abs() < 0.5
                        && (empty.0 - typed.0).abs() < 0.5
                        && (empty.1 - typed.1).abs() < 0.5,
                    "{prefix:?}|{suffix:?}: {empty:?} -> {typed:?}, next {} -> {}",
                    next(&before),
                    next(&after)
                );
            }
        }
    }
}

#[test]
fn trailing_paragraph_caret_stays_on_the_same_row_when_typing() {
    for nl in ["\n", "\r\n"] {
        for count in [2, 3, 4] {
            let doc = format!("正文{}", nl.repeat(count));
            let (x, blank, _) = end_caret(&doc);
            let (_, typed, _) = end_caret(&format!("{doc}1"));
            assert!((blank - typed).abs() < 0.5, "{doc:?}: {blank} -> {typed}");
            let (space, y, _) = end_caret(&format!("{doc} "));
            assert!(
                space > x && (y - blank).abs() < 0.5,
                "{doc:?}: {x} -> {space}"
            );
        }
    }
}

#[test]
fn reopening_an_unclosed_fence_keeps_all_trailing_rows_in_code() {
    for nl in ["\n", "\r\n"] {
        for (open, body) in [("```shell", "apt"), ("~~~~", "~~~"), ("````", "```js")] {
            for count in [1, 2, 3] {
                let doc = format!("{open}{nl}{body}{}", nl.repeat(count));
                let blank = end_caret(&doc);
                let typed = end_caret(&format!("{doc}1"));
                assert!(
                    blank.0 > 0.0 && blank.0 < typed.0,
                    "{doc:?}: {blank:?} -> {typed:?}"
                );
                assert!(
                    (blank.1 - typed.1).abs() < 0.5 && (blank.2 - typed.2).abs() < 0.5,
                    "{doc:?}: {blank:?} -> {typed:?}"
                );
            }
        }
    }
}

#[test]
fn typing_before_existing_breaks_preserves_the_row_in_and_after_code() {
    for nl in ["\n", "\r\n"] {
        let code = format!("```shell{nl}apt{nl}");
        for prefix in [
            code.clone(),
            format!("{code}```{nl}"),
            format!("{code}```{nl}{nl}"),
        ] {
            for suffix in [
                String::new(),
                nl.to_owned(),
                nl.repeat(2),
                format!("{nl}{nl}下段"),
            ] {
                let at = prefix.len();
                let before = layout_at(&format!("{prefix}{suffix}"), at);
                let after = layout_at(&format!("{prefix}字{suffix}"), at);
                let blank = before.caret_point(at).unwrap();
                let typed = after.caret_point(at).unwrap();
                assert!(
                    (blank.0 - typed.0).abs() < 0.5
                        && (blank.1 - typed.1).abs() < 0.5
                        && (blank.2 - typed.2).abs() < 0.5,
                    "{prefix:?} | {suffix:?}: {blank:?} -> {typed:?}"
                );
                // 段落填入文字后会改变文末空白，单独比较代码框本身的高度。
                assert_eq!(
                    before.block_at(0).unwrap().height,
                    after.block_at(0).unwrap().height,
                    "{prefix:?} | {suffix:?}"
                );
            }
        }
    }
}

#[test]
fn unclosed_fence_advances_caret_for_a_trailing_space() {
    let doc = "```shell\napt";
    let before = end_caret(doc);
    let after = end_caret(&format!("{doc} "));
    assert!(
        after.0 > before.0 && (after.1 - before.1).abs() < 0.5,
        "{before:?} -> {after:?}"
    );
}

#[test]
fn standalone_host_opens_decorates_and_navigates_without_app_layer() {
    let doc = "# Heading\n\nFirst **bold** line\n\n\\begin{equation}\na = b\n\\end{equation}\n\n| A | B |\n| --- | --- |\n| $|x|$ | end |\n";
    let mut host = Harness::new(doc);
    let target_byte = doc.find("line").unwrap();
    host.session.decorations.upsert(Decoration::mark(
        DecorationId(10),
        DecorationLayer::Annotation,
        ByteOffset::range(target_byte..target_byte + 4),
        MarkStyle::SolidUnderline(Color::hex(0x2ea043)),
    ));
    host.session.decorations.upsert(
        Decoration::block_widget(
            DecorationId(11),
            DecorationLayer::AiPreview,
            ByteOffset(target_byte),
            "suggestion-1",
            44.0,
            true,
        )
        .with_label("Suggested phrasing")
        .with_action("accept", "Accept", true),
    );
    host.layout("");
    let laid = host.session.layout.as_ref().unwrap();
    assert!(laid.has_widgets());
    let widget = laid
        .widget_by_id(DecorationId(11))
        .expect("block widget laid out");
    assert!((widget.rect.h - 44.0).abs() < 1.0);
    assert!(!laid.mark_rects(target_byte..target_byte + 4).is_empty());

    // Caret point & hit-test round-trip inside the paragraph.
    let (cx, cy, ch) = laid.caret_point(target_byte).expect("caret point");
    let hit = laid
        .source_at(0.0, 0.0, PAD + cx + 1.0, PAD + cy + ch * 0.5)
        .expect("source_at resolves hit");
    assert!(hit.abs_diff(target_byte) <= 4);
    assert!(!row_affinity(laid, target_byte, cy + ch * 0.5));
    let _moved = vertical_move_target(laid, 0.0, 0.0, cy, ch, cx, true, None);
    // Collapsed separator line between `# Heading` and `First **bold** line` snaps forward.
    let bridge = SourceBridge::current(&host.rope, host.session.parsed.as_deref().unwrap());
    let collapsed_blank = host.rope.line_to_char(1);
    let after_blank = visible_position(&bridge, None, collapsed_blank, true, 0);
    assert_eq!(after_blank, host.rope.line_to_char(2));
    let visible_at = visible_position(&bridge, None, host.rope.byte_to_char(target_byte), true, 0);
    assert_eq!(visible_at, host.rope.byte_to_char(target_byte));
    assert!(follow_caret_scroll(600.0, 20.0, 0.0, 400.0, false, true).is_some());
}

#[test]
fn standalone_host_incremental_settle_patch_and_ime_preedit() {
    let doc = "# Note\n\nAlpha beta gamma\n\nTail paragraph.\n";
    let mut host = Harness::new(doc);
    let mark_at = doc.find("gamma").unwrap();
    host.session.decorations.upsert(Decoration::mark(
        DecorationId(1),
        DecorationLayer::Search,
        ByteOffset::range(mark_at..mark_at + 5),
        MarkStyle::Background(Color::hex(0xffe58f)),
    ));
    host.layout("");

    let edit_at = doc.find("beta").unwrap();
    let edit_char = host.rope.byte_to_char(edit_at);
    host.apply(Transaction::new(
        vec![Change {
            start: edit_char,
            removed: String::new(),
            inserted: "delta ".to_owned(),
        }],
        Selection::point(edit_char),
        Selection::point(edit_char + 6),
        EditKind::Typing,
    ));

    let expected_range: Range<ByteOffset> =
        ByteOffset::range(mark_at + 6..mark_at + 6 + "gamma".len());
    assert_eq!(
        host.session.decorations.get(DecorationId(1)).unwrap().range,
        expected_range
    );

    // Patch edited block in-place while also attaching IME composition preedit text.
    let old = host.session.unmount_view().unwrap();
    let laid = host.render("zhongwen", Some(old));
    host.memo = Memo::default();
    let fresh = host.render("zhongwen", None);
    assert_eq!(laid.full_text(), fresh.full_text());
    assert_eq!(laid.tops(), fresh.tops());
    assert_eq!(laid.height(), fresh.height());
    for at in 0..=host.rope.len_bytes() {
        assert_eq!(
            laid.caret_point(at),
            fresh.caret_point(at),
            "source byte {at}"
        );
    }
    assert_source_lookup(&laid, host.rope.len_bytes());
    assert!(laid.has_preedit());
    assert!(
        laid.caret_point(host.rope.char_to_byte(host.selection.head))
            .is_some()
    );
    // Input rule does not mutate Rope; composing state does not pollute Rope.
    assert!(!host.rope.to_string().contains("zhongwen"));

    // View unmount/remount cycle keeps session snapshot and decorations.
    host.session.mount_view(laid);
    let _ = host.session.unmount_view();
    assert_eq!(host.session.decorations.len(), 1);
    assert!(host.session.parsed.is_some());
}

fn assert_source_lookup(laid: &Laid, bytes: usize) {
    let ranges: Vec<_> = (0..laid.block_count())
        .map(|i| laid.block_range(i).unwrap())
        .collect();
    for at in 0..=bytes + 1 {
        let expected = ranges
            .iter()
            .rposition(|r| r.contains(&at))
            .or_else(|| ranges.iter().rposition(|r| !r.is_empty() && r.end == at))
            .or_else(|| ranges.iter().rposition(|r| r.end == at));
        assert_eq!(laid.block_at_source(at), expected, "source byte {at}");
    }
}

#[test]
fn scroll_pacing_preserves_blank_rows_footnotes_and_live_boundaries() {
    let doc = "# 标题\n\nFirst[^x] and [^y].\n\n[^y]: 乙\n\n\nTail 🚀\n\n[^x]: 甲\n\nEnd\n";
    for at in [
        0,
        doc.find("乙").unwrap(),
        doc.find("Tail").unwrap(),
        doc.len(),
    ] {
        let laid = layout_at(doc, at);
        assert!(
            (1..laid.block_count()).any(
                |i| laid.block_range(i).unwrap().start < laid.block_range(i - 1).unwrap().start
            )
        );
        assert_source_lookup(&laid, doc.len());
    }
    assert_source_lookup(&layout_at("", 0), 0);
}

#[test]
fn scroll_pacing_visible_controls_match_full_scan_even_at_view_edges() {
    let doc = "# 中文\n\nbody\n\n<div>test</div>\n\n".repeat(384);
    let laid = layout_at(&doc, 0);
    assert!(laid.block_count() > 1_000);
    for i in [0, 1, 432, laid.block_count() - 1] {
        for offset in [0.0, 0.25, laid.block_at(i).unwrap().height] {
            let origin = 42.0 - laid.top(i) - offset;
            let expected: Vec<_> = laid
                .iter_blocks()
                .filter(|&(_, y, b)| origin + y <= 480.0 && origin + y + b.height >= 42.0)
                .map(|(i, ..)| i)
                .collect();
            let visible: Vec<_> = laid
                .visible_blocks(origin, 42.0, 480.0)
                .map(|(i, ..)| i)
                .collect();
            assert_eq!(visible, expected, "block {i}, offset {offset}");
        }
    }
}

#[test]
fn scroll_pacing_split_sync_matches_reference_after_repositioning() {
    use plinth_richtext::layout::interpolate;
    let doc = "\n\n# Top\n\nFirst[^x] and [^y]\n\n[^x]: X\n\n正文\n\n[^y]: Y\n\n# End\n";
    let mut host = Harness::new(doc);
    host.layout("");
    let mut laid = host.session.layout.take().unwrap();
    let lines = &host.session.parsed.as_ref().unwrap().lines;
    for pad in [0.0, 17.25] {
        laid.place(0.0, pad, None);
        for total in [1, host.rope.len_lines(), host.rope.len_lines() + 5] {
            let mut points = vec![(0.0, 0.0)];
            for (&line, &top) in lines.iter().zip(laid.tops()) {
                if line as f32 > points.last().unwrap().0 {
                    points.push((line as f32, pad + top));
                }
            }
            if total as f32 > points.last().unwrap().0 {
                points.push((total as f32, laid.height()));
            }
            for (line, y) in points.clone() {
                for delta in [-1.0, 0.0, 0.125, 1.0, 50.0] {
                    assert_eq!(
                        laid.y_of_line(line + delta, total),
                        interpolate(&points, line + delta, false)
                    );
                    assert_eq!(
                        laid.line_of_y(y + delta, total),
                        interpolate(&points, y + delta, true)
                    );
                }
            }
        }
    }
}

#[test]
fn scroll_pacing_projects_only_matching_blocks_and_retains_footnote_marks() {
    let doc = "Intro[^n]\n\n[^n]: footnote\n\nFirst text\n\nLast text\n";
    let laid = layout_at(doc, 0);
    let first = doc.find("First").unwrap();
    let last = doc.find("Last").unwrap();
    let note = doc.find("footnote").unwrap();
    let a = laid.mark_rects(first..first + 5);
    let b = laid.mark_rects(last..last + 4);
    let c = laid.mark_rects(note..note + 8);
    assert_eq!((a.len(), b.len(), c.len()), (1, 1, 1));
    assert!(a[0].y < b[0].y && b[0].y < c[0].y);
    let both = laid.mark_rects(first..last + 4);
    assert_eq!(both.len(), 2);
    assert_eq!((both[0].y, both[1].y), (a[0].y, b[0].y));
}

#[test]
fn scroll_pacing_selection_keeps_only_intersecting_blank_rows() {
    let doc = "Start\n\n\n\nMiddle\n\n\n\nEnd";
    let mid = doc.find("Middle").unwrap();
    let end = doc.find("End").unwrap();
    // An empty paragraph has an explicit stop. Extra newlines alone collapse into spacing.
    let laid = layout_with_starts(doc, 0, &[mid - 2, end - 2]);
    let before = laid.blank_selection_rects(0, mid);
    let after = laid.blank_selection_rects(mid, end);
    assert!(!before.is_empty() && !after.is_empty());
    assert!(before.last().unwrap().y < after[0].y);
    assert_eq!(
        laid.blank_selection_rects(0, end).len(),
        before.len() + after.len()
    );
    assert!(laid.blank_selection_rects(mid, mid + 6).is_empty());
}

type DrawerSpec = plinth_typeset::ActiveSourceDrawer;

fn render_custom(
    host: &mut Harness,
    hide_front_matter: bool,
    properties: Option<plinth_markdown::Block>,
    source_drawer: Option<DrawerSpec>,
    previous: Option<Laid>,
) -> Option<Laid> {
    render_cached(
        host,
        hide_front_matter,
        properties,
        source_drawer,
        previous,
        None,
    )
}

fn render_cached(
    host: &mut Harness,
    hide_front_matter: bool,
    properties: Option<plinth_markdown::Block>,
    source_drawer: Option<DrawerSpec>,
    mut previous: Option<Laid>,
    reuse: Option<&Laid>,
) -> Option<Laid> {
    host.serial += 1;
    let mut key = host.key();
    key.hide_front_matter = hide_front_matter;
    let parsed = host.session.parsed.as_ref().unwrap().clone();
    let live = host.live_leaf();
    let accent = Color::hex(0x3574f0);
    let colors = Colors::new(key.text, Color::hex(0x707070), accent, false);
    let serial = host.serial;
    let mut out = None;
    host.renderer.draw(|frame| {
        let token = |_| Color::hex(0x005cc5);
        let image_path = |_: &str| None;
        let input = LayoutInput {
            paragraph_starts: &host.paragraph_starts,
            style: &TypesetStyle::BUILTIN,
            rope: Some(&host.rope),
            preedit: "",
            surface: key.background,
            accent,
            colors,
            dark: false,
            token: &token,
            token_style: None,
            images: &(),
            image_path: &image_path,
            memo: &mut host.memo,
            toggled: &host.toggled,
            editable: true,
            checked: true,
            properties: properties.clone(),
            decorations: Some(&host.session.decorations),
            table_widths: None,
            table_widths_rev: 0,
            base_embeds: None,
            base_embeds_rev: 0,
            source_drawer: source_drawer.clone(),
            hidden_blocks: &[],
            hidden_blocks_rev: 0,
        };
        let near = Near {
            rows: (0.0, 520.0),
            blocks: std::iter::once(0..parsed.blocks.len().min(NEAR_BLOCKS)).collect(),
        };
        if let Some(mut laid) = previous.take() {
            if laid
                .patch_edited(
                    input,
                    &mut frame.measurer(),
                    &parsed,
                    serial,
                    live.as_ref(),
                    near,
                )
                .is_some()
            {
                out = Some(laid);
            }
            return;
        }
        let (mut laid, wanted) = Laid::build(
            input,
            &mut frame.measurer(),
            &parsed,
            key,
            serial,
            live.as_ref(),
            reuse.map_or_else(Vec::new, Laid::fresh),
            None,
            Some(near),
        );
        assert!(wanted.is_empty());
        laid.place(PAD, PAD, None);
        out = Some(laid);
    });
    out
}

fn assert_approx(a: f32, b: f32, label: &str) {
    assert!((a - b).abs() <= 1e-3, "{label}: left={a}, right={b}");
}

fn assert_widget_equivalent(
    patched: &plinth_richtext::LaidWidget,
    fresh: &plinth_richtext::LaidWidget,
) {
    assert_eq!(patched.id, fresh.id);
    assert_eq!(patched.layer, fresh.layer);
    assert_eq!(patched.key, fresh.key);
    assert_eq!(patched.label, fresh.label);
    assert_eq!(patched.actions, fresh.actions);
    assert_eq!(patched.source, fresh.source);
    assert_eq!(patched.block, fresh.block);
    assert_eq!(patched.after, fresh.after);
    assert_approx(patched.rect.x, fresh.rect.x, "widget.rect.x");
    assert_approx(patched.rect.y, fresh.rect.y, "widget.rect.y");
    assert_approx(patched.rect.w, fresh.rect.w, "widget.rect.w");
    assert_approx(patched.rect.h, fresh.rect.h, "widget.rect.h");
}

fn assert_laid_equivalent(patched: &Laid, fresh: &Laid, byte_len: usize) {
    assert_eq!(patched.full_text(), fresh.full_text());
    assert_eq!(patched.tops().len(), fresh.tops().len());
    for (i, (&a, &b)) in patched.tops().iter().zip(fresh.tops()).enumerate() {
        assert_approx(a, b, &format!("tops[{i}]"));
    }
    assert_approx(patched.height(), fresh.height(), "height");
    for at in 0..=byte_len {
        match (patched.caret_point(at), fresh.caret_point(at)) {
            (Some(a), Some(b)) => {
                assert_approx(a.0, b.0, &format!("caret[{at}].x"));
                assert_approx(a.1, b.1, &format!("caret[{at}].y"));
                assert_approx(a.2, b.2, &format!("caret[{at}].h"));
            }
            (None, None) => {}
            (a, b) => panic!("source byte {at}: left={a:?}, right={b:?}"),
        }
    }
    assert_source_lookup(patched, byte_len);
}

#[test]
fn typing_in_a_list_paragraph_without_active_rows_stays_incremental() {
    let doc = "- Parent\n  - Child\n\n    ## Heading\n\n    Body\n\nTail";
    let at = doc.find("Body").unwrap();
    let mut host = Harness::new(doc);
    host.selection = Selection::point(at);
    let old = host.render("", None);
    host.apply(Transaction::new(
        vec![Change {
            start: at,
            removed: String::new(),
            inserted: "x".to_owned(),
        }],
        Selection::point(at),
        Selection::point(at + 1),
        EditKind::Typing,
    ));
    let patched = host.render("", Some(old));
    host.memo = Memo::default();
    let fresh = host.render("", None);
    assert_laid_equivalent(&patched, &fresh, host.rope.len_bytes());
}

#[test]
fn patch_edited_supports_front_matter_panel_and_hidden_mode() {
    let doc = "---\ntitle: Demo\n---\n\n# Heading\n\nAlpha beta gamma.\n\nTail.\n";
    for hide in [false, true] {
        let mut host = Harness::new(doc);
        let edit_at = doc.find("beta").unwrap();
        let edit_char = host.rope.byte_to_char(edit_at);
        host.selection = Selection::point(edit_char);
        let props = (!hide).then(|| {
            let (_, fields) = host
                .session
                .parsed
                .as_ref()
                .unwrap()
                .properties
                .as_ref()
                .unwrap();
            plinth_markdown::properties::panel(fields, None, true)
        });
        let initial = render_custom(&mut host, hide, props, None, None).unwrap();

        host.apply(Transaction::new(
            vec![Change {
                start: edit_char,
                removed: String::new(),
                inserted: "inserted ".to_owned(),
            }],
            Selection::point(edit_char),
            Selection::point(edit_char + 9),
            EditKind::Typing,
        ));
        let props_after = (!hide).then(|| {
            let (_, fields) = host
                .session
                .parsed
                .as_ref()
                .unwrap()
                .properties
                .as_ref()
                .unwrap();
            plinth_markdown::properties::panel(fields, None, true)
        });
        let patched = render_custom(&mut host, hide, props_after.clone(), None, Some(initial))
            .expect("front-matter note should hit patch_edited");
        host.memo = Memo::default();
        let fresh = render_custom(&mut host, hide, props_after, None, None).unwrap();
        assert_laid_equivalent(&patched, &fresh, host.rope.len_bytes());
    }
}

#[test]
fn patch_edited_supports_footnotes_including_last_body_block() {
    let doc = "---\ntitle: Note\n---\n\n# Title\n\nFirst[^1].\n\nLast paragraph.\n\n[^1]: Footnote body.\n";
    let mut host = Harness::new(doc);
    let edit_at = doc.find("Last paragraph").unwrap() + "Last paragraph".len();
    let edit_char = host.rope.byte_to_char(edit_at);
    host.selection = Selection::point(edit_char);
    let props = {
        let (_, fields) = host
            .session
            .parsed
            .as_ref()
            .unwrap()
            .properties
            .as_ref()
            .unwrap();
        Some(plinth_markdown::properties::panel(fields, None, true))
    };
    let initial = render_custom(&mut host, false, props, None, None).unwrap();

    host.apply(Transaction::new(
        vec![Change {
            start: edit_char,
            removed: String::new(),
            inserted: " more text".to_owned(),
        }],
        Selection::point(edit_char),
        Selection::point(edit_char + 10),
        EditKind::Typing,
    ));
    let props_after = {
        let (_, fields) = host
            .session
            .parsed
            .as_ref()
            .unwrap()
            .properties
            .as_ref()
            .unwrap();
        Some(plinth_markdown::properties::panel(fields, None, true))
    };
    let patched = render_custom(&mut host, false, props_after.clone(), None, Some(initial))
        .expect("last body block before footnotes should hit patch_edited");
    host.memo = Memo::default();
    let fresh = render_custom(&mut host, false, props_after, None, None).unwrap();
    assert_laid_equivalent(&patched, &fresh, host.rope.len_bytes());
}

#[test]
fn patch_edited_supports_open_source_drawer_and_close_transition() {
    let cases = [
        (
            "Intro\n\n$$\nx = 1\n$$\n\nAfter paragraph.\n",
            "$$\nx = 1\n$$",
            "x = 1",
            " + y",
            plinth_typeset::SourceBlockKind::Math,
        ),
        (
            "Intro\n\n```mermaid\ngraph TD\n  A-->B\n```\n\nAfter paragraph.\n",
            "```mermaid\ngraph TD\n  A-->B\n```",
            "A-->B",
            "\n  B-->C",
            plinth_typeset::SourceBlockKind::Mermaid,
        ),
    ];
    for (doc, block_src, marker, insert, kind) in cases {
        let mut host = Harness::new(doc);
        let after_at = doc.find("After").unwrap();
        host.session.decorations.upsert(Decoration::block_widget(
            DecorationId(50),
            DecorationLayer::Annotation,
            ByteOffset(after_at),
            "note-card",
            32.0,
            true,
        ));
        let start = doc.find(block_src).unwrap();
        let end = start + block_src.len();
        let edit_at = doc.find(marker).unwrap() + marker.len();
        let edit_char = host.rope.byte_to_char(edit_at);
        host.selection = Selection::point(edit_char);
        let drawer = Some(plinth_typeset::ActiveSourceDrawer {
            range: start..end,
            kind,
            layout: plinth_typeset::SourceDrawerLayout::Stacked,
            mermaid_toggle_id: None,
            fallback_mermaid: None,
        });
        let initial = render_custom(&mut host, false, None, drawer, None).unwrap();

        host.apply(Transaction::new(
            vec![Change {
                start: edit_char,
                removed: String::new(),
                inserted: insert.to_owned(),
            }],
            Selection::point(edit_char),
            Selection::point(edit_char + insert.chars().count()),
            EditKind::Typing,
        ));
        let drawer_after = Some(plinth_typeset::ActiveSourceDrawer {
            range: start..end + insert.len(),
            kind,
            layout: plinth_typeset::SourceDrawerLayout::Stacked,
            mermaid_toggle_id: None,
            fallback_mermaid: None,
        });
        let patched = render_custom(&mut host, false, None, drawer_after.clone(), Some(initial))
            .expect("typing inside open source drawer should hit patch_edited");
        host.memo = Memo::default();
        let fresh = render_custom(&mut host, false, None, drawer_after, None).unwrap();
        assert_laid_equivalent(&patched, &fresh, host.rope.len_bytes());
        assert_widget_equivalent(
            patched.widget_by_id(DecorationId(50)).unwrap(),
            fresh.widget_by_id(DecorationId(50)).unwrap(),
        );
        assert!(
            patched
                .block_at(1)
                .unwrap()
                .source_targets()
                .iter()
                .any(|t| t.drawer_open)
        );

        let closed = render_custom(&mut host, false, None, None, Some(patched))
            .expect("closing source drawer should hit patch_edited");
        host.memo = Memo::default();
        let fresh_closed = render_custom(&mut host, false, None, None, None).unwrap();
        assert_laid_equivalent(&closed, &fresh_closed, host.rope.len_bytes());
        assert_widget_equivalent(
            closed.widget_by_id(DecorationId(50)).unwrap(),
            fresh_closed.widget_by_id(DecorationId(50)).unwrap(),
        );
        assert!(
            closed
                .block_at(1)
                .unwrap()
                .source_targets()
                .iter()
                .all(|t| !t.drawer_open)
        );
    }
}

#[test]
fn patch_edited_shifts_block_widgets_without_full_rebuild() {
    let doc = "First paragraph.\n\nSecond paragraph.\n\nThird paragraph.\n";
    let mut host = Harness::new(doc);
    let second_at = doc.find("Second").unwrap();
    let third_at = doc.find("Third").unwrap();
    host.session.decorations.upsert(Decoration::block_widget(
        DecorationId(1),
        DecorationLayer::AiPreview,
        ByteOffset(second_at),
        "before-second",
        28.0,
        false,
    ));
    host.session.decorations.upsert(Decoration::block_widget(
        DecorationId(2),
        DecorationLayer::Annotation,
        ByteOffset(third_at),
        "after-third",
        36.0,
        true,
    ));
    let edit_at = doc.find("First").unwrap() + "First paragraph.".len();
    let edit_char = host.rope.byte_to_char(edit_at);
    host.selection = Selection::point(edit_char);
    let initial = render_custom(&mut host, false, None, None, None).unwrap();

    let extra = " Extra words that wrap the first paragraph onto additional lines to shift downstream widgets down.";
    host.apply(Transaction::new(
        vec![Change {
            start: edit_char,
            removed: String::new(),
            inserted: extra.to_owned(),
        }],
        Selection::point(edit_char),
        Selection::point(edit_char + extra.chars().count()),
        EditKind::Typing,
    ));
    let patched = render_custom(&mut host, false, None, None, Some(initial))
        .expect("block widgets should not disqualify patch_edited");
    host.memo = Memo::default();
    let fresh = render_custom(&mut host, false, None, None, None).unwrap();
    assert_laid_equivalent(&patched, &fresh, host.rope.len_bytes());
    for id in [DecorationId(1), DecorationId(2)] {
        assert_widget_equivalent(
            patched.widget_by_id(id).unwrap(),
            fresh.widget_by_id(id).unwrap(),
        );
    }
}

#[test]
fn patch_edited_tells_a_leading_row_from_an_inter_block_separator() {
    for eol in ["\n", "\r\n"] {
        let old = format!("alpha{eol}{eol}");
        for leading in [false, true] {
            let new = if leading {
                format!("{eol}bravo{eol}")
            } else {
                format!("bravo{eol}{eol}")
            };
            let tail = "# next";
            let mut host = Harness::new(&format!("{old}{tail}"));
            host.selection = Selection::point(1);
            let initial = render_custom(&mut host, false, None, None, None).unwrap();
            assert_eq!(initial.top(0), 0.0);
            let slots = |h: &Harness| {
                h.session
                    .parsed
                    .as_ref()
                    .unwrap()
                    .blank_rows
                    .offsets()
                    .len()
            };
            let count = slots(&host);
            let at = new.find('b').unwrap() + 1;
            host.apply(Transaction::new(
                vec![Change {
                    start: 0,
                    removed: old.clone(),
                    inserted: new.clone(),
                }],
                host.selection,
                Selection::point(at),
                EditKind::Typing,
            ));
            assert_eq!(slots(&host), count);
            let patched = render_custom(&mut host, false, None, None, Some(initial));
            let fresh = render_custom(&mut host, false, None, None, None).unwrap();
            if leading {
                assert!(
                    patched.is_none(),
                    "the new blank row at byte zero needs its own slot"
                );
                assert!(fresh.top(0) > 0.0 && fresh.blank_point(0).is_some());
            } else {
                let patched = patched.expect("an ordinary text edit should stay local");
                assert_laid_equivalent(&patched, &fresh, host.rope.len_bytes());
            }
        }
    }
}

#[test]
fn patch_edited_falls_back_when_block_margin_changes() {
    let doc = "First paragraph.\n\n#foo\n\nSecond paragraph.\n";
    let mut host = Harness::new(doc);
    let edit_at = doc.find("#foo").unwrap() + 1;
    let edit_char = host.rope.byte_to_char(edit_at);
    host.selection = Selection::point(edit_char);
    let initial = render_custom(&mut host, false, None, None, None).unwrap();

    host.apply(Transaction::new(
        vec![Change {
            start: edit_char,
            removed: String::new(),
            inserted: " ".to_owned(),
        }],
        Selection::point(edit_char),
        Selection::point(edit_char + 1),
        EditKind::Typing,
    ));
    let patched = render_custom(&mut host, false, None, None, Some(initial));
    assert!(
        patched.is_none(),
        "Paragraph -> Heading margin change must fall back to Laid::build"
    );
}

#[test]
fn a_heading_split_keeps_the_visible_copy_of_repeated_paragraphs() {
    let tail = "\n\nrepeat".repeat(plinth_richtext::SHED_BLOCKS + 5);
    let mut old = None;
    for (head, shift, marker) in [
        ("abc## title", 0, "中段"),
        ("abc\n## title", 1, "乙段"),
        ("abc## title", 0, "中段"),
    ] {
        let source = format!("{head}\n\nrepeat\n\n{marker}{tail}");
        let mut host = Harness::new(&source);
        host.selection = Selection::point(3 + shift);
        let laid = render_cached(&mut host, false, None, None, None, old.as_ref()).unwrap();
        let visible = laid.block_at(1 + shift).unwrap();
        assert!(!visible.is_shed());
        assert!(laid.block_at(laid.block_count() - 1).unwrap().is_shed());
        if let Some(previous) = old.as_ref() {
            // A far block has the same text but its drawing items have been shed.
            assert!(std::ptr::eq(visible, previous.block_at(2 - shift).unwrap()));
            host.memo = Memo::default();
            let cold = render_custom(&mut host, false, None, None, None).unwrap();
            for i in 0..laid.block_count() {
                assert_eq!(laid.block_range(i), cold.block_range(i));
                assert_eq!(laid.block_start(i), cold.block_start(i));
            }
            assert_laid_equivalent(&laid, &cold, source.len());
        }
        old = Some(laid);
    }
}

#[test]
fn wrapping_a_paragraph_keeps_the_visible_copy_and_repositions_the_tail() {
    let tail = "\n\nrepeat".repeat(plinth_richtext::SHED_BLOCKS + 5);
    let mut host = Harness::new(&format!("body{tail}"));
    let old = render_custom(&mut host, false, None, None, None).unwrap();
    let inserted = "more words ".repeat(40);
    host.apply(Transaction::new(
        vec![Change {
            start: 0,
            removed: String::new(),
            inserted: inserted.clone(),
        }],
        host.selection,
        Selection::point(inserted.len()),
        EditKind::Typing,
    ));
    let laid = render_cached(&mut host, false, None, None, None, Some(&old)).unwrap();
    assert!(laid.top(1) > old.top(1));
    assert!(std::ptr::eq(
        laid.block_at(1).unwrap(),
        old.block_at(1).unwrap()
    ));
    assert!(laid.block_at(laid.block_count() - 1).unwrap().is_shed());
    host.memo = Memo::default();
    let cold = render_custom(&mut host, false, None, None, None).unwrap();
    assert_laid_equivalent(&laid, &cold, host.rope.len_bytes());
}

#[test]
fn patch_edited_rechecks_far_content_when_the_caret_does_not_move() {
    let prefix = "body\n\n".repeat(plinth_richtext::SHED_BLOCKS + 2);
    let mut host = Harness::new(&format!("{prefix}tail"));
    host.selection = Selection::point(1);
    let old = render_custom(&mut host, false, None, None, None).unwrap();
    let last = old.block_count() - 1;
    assert!(old.block_at(last).unwrap().is_shed());

    // 只改远端文字。字符数、字节数、光标、块数与行号都不变。
    host.apply(Transaction::new(
        vec![Change {
            start: prefix.len(),
            removed: "tail".into(),
            inserted: "done".into(),
        }],
        host.selection,
        host.selection,
        EditKind::Other,
    ));
    let patched = render_custom(&mut host, false, None, None, Some(old)).unwrap();
    assert!(patched.block_at(last).unwrap().text().contains("done"));
    assert!(patched.block_at(last).unwrap().is_shed());
    host.memo = Memo::default();
    let fresh = render_custom(&mut host, false, None, None, None).unwrap();
    assert_eq!(patched.full_text(), fresh.full_text());
    assert_eq!(patched.tops(), fresh.tops());
    assert_eq!(patched.caret_point(1), fresh.caret_point(1));
}

#[test]
fn patch_edited_keeps_distant_paragraphs_incremental() {
    // Beyond 2^16 px the nearest representable gap to 11.2 px differs by more than 0.001.
    let prefix = "lead\n\n".repeat(2048);
    let mut host = Harness::new(&format!("{prefix}body\n\ntail"));
    let at = prefix.len() + 2;
    host.selection = Selection::point(at);
    let initial = render_custom(&mut host, false, None, None, None).unwrap();
    let index = host.live_leaf().unwrap().block;
    assert!(initial.near().is_some());
    assert!(initial.top(index) > 65_536.0);

    host.apply(Transaction::new(
        vec![Change {
            start: at,
            removed: String::new(),
            inserted: "中".to_owned(),
        }],
        host.selection,
        Selection::point(at + 1),
        EditKind::Typing,
    ));
    let patched = render_custom(&mut host, false, None, None, Some(initial))
        .expect("rounding a distant paragraph's position must not force a rebuild");
    host.memo = Memo::default();
    let fresh = render_custom(&mut host, false, None, None, None).unwrap();
    assert_eq!(patched.tops(), fresh.tops());
    assert_eq!(patched.height(), fresh.height());
    assert_eq!(patched.block_start(index + 1), fresh.block_start(index + 1));
    let caret = host.rope.char_to_byte(host.selection.head);
    assert_eq!(
        patched.caret_point(caret).unwrap(),
        fresh.caret_point(caret).unwrap()
    );

    // The same separator can now hold an editable paragraph without any byte changes.
    host.paragraph_starts.push(prefix.len() - 1);
    let expanded = render_custom(&mut host, false, None, None, None).unwrap();
    assert!(expanded.top(index) > patched.top(index));
    assert!(render_custom(&mut host, false, None, None, Some(patched)).is_none());
}

#[test]
fn patch_edited_rebuilds_when_a_long_document_paragraph_wraps() {
    // Edit near the top where the margin check alone permits a patch.
    let mut host = Harness::new(&"body\n\n".repeat(plinth_richtext::SHED_BLOCKS + 1));
    let initial = render_custom(&mut host, false, None, None, None).unwrap();
    assert!(initial.near().is_some());
    let height = initial.block_at(0).unwrap().height;
    let inserted = "more words ".repeat(40);
    let after = Selection::point(inserted.len());
    host.apply(Transaction::new(
        vec![Change {
            start: 0,
            removed: String::new(),
            inserted,
        }],
        host.selection,
        after,
        EditKind::Typing,
    ));
    assert!(render_custom(&mut host, false, None, None, Some(initial)).is_none());
    let fresh = render_custom(&mut host, false, None, None, None).unwrap();
    assert!(fresh.block_at(0).unwrap().height > height);
}

#[test]
fn superscript_subscript_and_inline_code_share_row_hit_caret_mark_and_gutter_geometry() {
    let doc = "^2^ lead x^2^ mid H~2~O and `code` tail\n\nSecond paragraph";
    let mut host = Harness::new(doc);
    // Keep cursor on the second paragraph so line 0 renders with hidden script/code delimiters.
    let second = doc.find("Second").unwrap();
    host.selection = Selection::point(host.rope.byte_to_char(second));
    host.layout("");
    let laid = host.session.layout.as_ref().unwrap();

    let lead_at = doc.find("lead").unwrap();
    let sup_at = doc.find("x^2^").unwrap() + 2;
    let sub_at = doc.find("H~2~O").unwrap() + 2;
    let code_at = doc.find("`code`").unwrap() + 1;

    let (lead_x, base_y, base_h) = laid.caret_point(lead_at).expect("lead caret");
    assert!(lead_x > 0.0 && base_h > 0.0);
    for (label, byte_at) in [("sup", sup_at), ("sub", sub_at), ("code", code_at)] {
        let (_, y, h) = laid.caret_point(byte_at).expect(label);
        assert!(
            (y - base_y).abs() < 1e-3 && (h - base_h).abs() < 1e-3,
            "{label} caret ({y}, {h}) drifted from canonical row ({base_y}, {base_h})"
        );
    }

    let first_line_end = doc.find("\n\n").unwrap();
    let marks = laid.mark_rects(0..first_line_end);
    assert!(marks.len() >= 4);
    for rect in &marks {
        let rect_y_in_view = PAD + rect.y;
        assert!(
            (rect_y_in_view - base_y).abs() < 1e-3 && (rect.h - base_h).abs() < 1e-3,
            "mark rect {rect:?} drifted from canonical row ({base_y}, {base_h})"
        );
    }

    // Clicking near the bottom of the row under superscript `2` and near the top of the row
    // above subscript `2` must still hit the script glyphs on that line.
    let col_left = laid.column_bounds().0;
    let sup_left_x = laid.caret_point(sup_at).unwrap().0;
    let sup_right_x = laid.caret_point(sup_at + 1).unwrap().0;
    let sup_mid_screen_x = col_left + (sup_left_x + sup_right_x) * 0.5;
    let low_in_row_y = base_y + base_h - 1.5;
    let hit_sup = laid
        .source_at(0.0, 0.0, sup_mid_screen_x, low_in_row_y)
        .expect("hit sup lower band");
    assert!(
        hit_sup == sup_at || hit_sup == sup_at + 1,
        "expected lower-band click under x^2^ to hit script char ({sup_at}..={}), got {hit_sup}",
        sup_at + 1
    );

    let sub_left_x = laid.caret_point(sub_at).unwrap().0;
    let sub_right_x = laid.caret_point(sub_at + 1).unwrap().0;
    let sub_mid_screen_x = col_left + (sub_left_x + sub_right_x) * 0.5;
    let high_in_row_y = base_y + 1.5;
    let hit_sub = laid
        .source_at(0.0, 0.0, sub_mid_screen_x, high_in_row_y)
        .expect("hit sub upper band");
    assert!(
        hit_sub == sub_at || hit_sub == sub_at + 1,
        "expected upper-band click above H~2~O to hit script char ({sub_at}..={}), got {hit_sub}",
        sub_at + 1
    );

    // Line starting with superscript `^2^` must emit exactly one gutter line entry for line 0.
    let gutter = laid.source_lines(&host.rope, 0.0..200.0);
    let line0_count = gutter.iter().filter(|&&(line, _)| line == 0).count();
    assert_eq!(
        line0_count, 1,
        "expected single gutter baseline for line 0, got {gutter:?}"
    );
}

#[test]
fn grapheme_cluster_hit_testing_snaps_combining_marks_and_zwj_emoji() {
    let doc = "A e\u{301} 👩‍💻 👨‍👩‍👧‍👦 Z";
    let laid = layout_at(doc, 0);
    let mut valid_bytes: Vec<usize> = plinth_core::movement::grapheme_indices(doc)
        .map(|(b, _)| b)
        .collect();
    valid_bytes.push(doc.len());

    let (_, row_y, row_h) = laid.caret_point(0).unwrap();
    let probe_y = row_y + row_h * 0.5;
    let (col_left, col_right) = laid.column_bounds();

    let mut seen = Vec::new();
    let mut sx = col_left - 4.0;
    while sx <= col_right + 4.0 {
        let byte = laid
            .source_at(0.0, 0.0, sx, probe_y)
            .expect("hit on grapheme row");
        assert!(
            valid_bytes.contains(&byte),
            "source_at returned mid-cluster byte {byte} at x={sx} (valid={valid_bytes:?})"
        );
        if seen.last() != Some(&byte) {
            seen.push(byte);
        }
        sx += 0.5;
    }
    assert_eq!(
        seen, valid_bytes,
        "horizontal sweep must visit every grapheme boundary monotonically"
    );
}

#[test]
fn live_reveal_and_ime_preedit_freeze_upstream_caret_coordinates() {
    let para = "Early morning light falls gently over our quiet garden where [autumn leaves](https://example.com/very/long/path/to/autumn/leaves/article) rest.";
    let doc = format!("# Heading\n\n{para}");
    let mut host = Harness::new(&doc);
    let narrow_render = |host: &mut Harness, caret_byte: usize, preedit: &str| -> Laid {
        host.selection = Selection::point(host.rope.byte_to_char(caret_byte));
        host.serial += 1;
        let mut key = host.key();
        key.width = 240.0;
        let parsed = host.session.parsed.as_ref().unwrap().clone();
        let live = host.live_leaf();
        let accent = Color::hex(0x3574f0);
        let colors = Colors::new(key.text, Color::hex(0x707070), accent, false);
        let serial = host.serial;
        let mut out = None;
        host.renderer.draw(|frame| {
            let token = |_| Color::hex(0x005cc5);
            let image_path = |_: &str| None;
            let input = LayoutInput {
                paragraph_starts: &host.paragraph_starts,
                style: &TypesetStyle::BUILTIN,
                rope: Some(&host.rope),
                preedit,
                surface: key.background,
                accent,
                colors,
                dark: false,
                token: &token,
                token_style: None,
                images: &(),
                image_path: &image_path,
                memo: &mut host.memo,
                toggled: &host.toggled,
                editable: true,
                checked: true,
                properties: None,
                decorations: Some(&host.session.decorations),
                table_widths: None,
                table_widths_rev: 0,
                base_embeds: None,
                base_embeds_rev: 0,
                source_drawer: None,
                hidden_blocks: &[],
                hidden_blocks_rev: 0,
            };
            let (mut laid, wanted) = Laid::build(
                input,
                &mut frame.measurer(),
                &parsed,
                key,
                serial,
                live.as_ref(),
                Vec::new(),
                None,
                None,
            );
            assert!(wanted.is_empty());
            laid.place(PAD, PAD, None);
            out = Some(laid);
        });
        out.unwrap()
    };

    let baseline = narrow_render(&mut host, 2, "");
    let para_block = &baseline.block_at(1).unwrap();
    assert!(
        para_block.lines().len() >= 3,
        "expected >=3 lines at width=240, got {}",
        para_block.lines().len()
    );
    let para_start = doc.find("Early").unwrap();
    let line0_probe = para_start + 6; // "morning" on line 0
    let line1_probe =
        para_start + para_block.lines()[1].source.as_ref().unwrap().start as usize + 2;
    let p0 = baseline.caret_point(line0_probe).unwrap();
    let p1 = baseline.caret_point(line1_probe).unwrap();
    assert!(p1.1 > p0.1 + 5.0);

    let link_caret = doc.find("autumn").unwrap() + 3;
    let revealed = narrow_render(&mut host, link_caret, "");
    let r0 = revealed.caret_point(line0_probe).unwrap();
    let r1 = revealed.caret_point(line1_probe).unwrap();
    assert!(
        (r0.0 - p0.0).abs() < 1e-3
            && (r0.1 - p0.1).abs() < 1e-3
            && (r1.0 - p1.0).abs() < 1e-3
            && (r1.1 - p1.1).abs() < 1e-3,
        "revealing link on lower line shifted upstream carets: ({p0:?}, {p1:?}) -> ({r0:?}, {r1:?})"
    );

    let tail_caret = doc.len() - 2;
    let preedited = narrow_render(&mut host, tail_caret, "longimepreeditcomposition");
    let m0 = preedited.caret_point(line0_probe).unwrap();
    let m1 = preedited.caret_point(line1_probe).unwrap();
    assert!(
        (m0.0 - p0.0).abs() < 1e-3
            && (m0.1 - p0.1).abs() < 1e-3
            && (m1.0 - p1.0).abs() < 1e-3
            && (m1.1 - p1.1).abs() < 1e-3,
        "IME preedit on lower line shifted upstream carets: ({p0:?}, {p1:?}) -> ({m0:?}, {m1:?})"
    );
}

/// Hit each physical cell center and map the resulting byte back to the
/// logical cell. Bring clipped columns into view before checking them.
fn check_grid_centers(laid: &mut Laid, source: &str, range: &Range<usize>) {
    let (left, right) = laid.column_bounds();
    let (i, top, k, rect, cols, rows) = {
        let mut tables = laid.iter_blocks().flat_map(|(i, top, block)| {
            block
                .tables()
                .map(move |(k, rect, cols, rows)| (i, top, k, rect, cols, rows))
        });
        let (i, top, k, rect, cols, rows) = tables.next().expect("rendered table");
        assert!(tables.next().is_none());
        assert_eq!((rows.len(), cols.len()), (2, 3), "{source:?}");
        (i, top, k, rect, cols.to_vec(), rows.to_vec())
    };
    let x0 = left + rect.x;
    let y0 = laid.origin_y(0., 0.) + top + rect.y;
    let mut y = y0;
    for (r, height) in rows.iter().enumerate() {
        let mut x = x0;
        for (c, width) in cols.iter().enumerate() {
            let center = x + width * 0.5;
            let (offset, clip) = laid.shift(i, k);
            let visible_end = clip.map_or(right, |v| (left + v.right()).min(right));
            if !(x0..visible_end).contains(&(center - offset)) {
                let target = (x0 + visible_end) * 0.5;
                laid.scroll_table(0., 0., x0 + 1., y0 + 1., target - center + offset)
                    .expect("bring clipped column into view");
            }
            let cx = center - laid.shift(i, k).0;
            assert!((x0..visible_end).contains(&cx), "{source:?}");
            let actual = laid
                .source_at(0., 0., cx, y + height * 0.5)
                .and_then(|hit| hit.checked_sub(range.start))
                .and_then(|at| {
                    plinth_markdown::cells::cell_at(Default::default(), &source[range.clone()], at)
                });
            assert_eq!(actual, Some((r, c)), "{source:?} width={}", right - left);
            x += width;
        }
        y += height;
    }
}

#[test]
fn table_cell_centers_survive_nesting_zoom_and_horizontal_scrolling() {
    let mut h = Harness::new("");
    for (parent, margin) in [
        ("", ""),
        ("- 父\n\n", "  "),
        ("10. 父\n\n", "    "),
        ("", "> "),
        ("", "> > "),
        ("> 1. 父\n>\n", ">    "),
        ("- 父\n\n", "  > "),
        ("- 父\n  - 子\n\n", "    "),
    ] {
        for framed in [false, true] {
            let row = |s: &str| {
                if framed {
                    format!("{margin}| {s} |")
                } else {
                    format!("{margin}{s}")
                }
            };
            for align in ["---", ":---", "---:", ":--:"] {
                let head = row("A | B | C");
                let divider = row(&format!("{align} | {align} | {align}"));
                for value in [
                    "甲",
                    "前   后",
                    "a\\|b",
                    "`x y`",
                    "[x](a.md)",
                    "$10",
                    "$x^2$",
                    "行<br>行",
                    "**粗**",
                    "🧑‍💻",
                    "　",
                    "e\u{301}",
                    "",
                    "> 字",
                    "尾\\迎",
                ] {
                    let content = row(&format!("前 | {value} | 尾"));
                    let doc = format!("开头\n\n{parent}{head}\n{divider}\n{content}\n\n后文\n");
                    for eol in ["\n", "\r\n"] {
                        let source = doc.replace('\n', eol);
                        h.rope = Rope::from_str(&source);
                        h.session = DocumentSession::default();
                        h.session.reset(Some(42));
                        h.session.dispatch(SessionInput::Settle {
                            rope: &h.rope,
                            edit: None,
                        });
                        let parsed = h.session.parsed.as_ref().unwrap().clone();
                        let table = parsed
                            .leaves
                            .iter()
                            .find(|l| l.kind.is_table())
                            .expect("parsed table");
                        let focus = source.find("前 | ").unwrap() + "前 | ".len();
                        for (w, size) in [(232., 18.), (460., 15.), (860., 13.)] {
                            h.width = w;
                            h.base = size;
                            for caret in [0, focus] {
                                h.selection = Selection::point(h.rope.byte_to_char(caret));
                                check_grid_centers(&mut h.render("", None), &source, &table.range);
                            }
                        }
                    }
                }
            }
        }
    }
}
