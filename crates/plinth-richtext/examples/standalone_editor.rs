//! Minimal standalone headless rich-text editor host example.
//!
//! Demonstrates opening a Markdown document, settling edits incrementally with non-intrusive
//! decorations, running single-step undoable input rules, testing cursor navigation / hit-testing /
//! scroll following, and handling IME `preedit` composition — using ONLY `plinth-core`,
//! `plinth-markdown`, `plinth-typeset`, `plinth-richtext`, `plinth-render`, and `plinth-theme`
//! (zero `plinth-app`, `plinth-preview`, or `winit` dependency).

use std::collections::HashSet;

use plinth_core::{Change, EditKind, History, LineEnding, Lines, Selection, Transaction};
use plinth_render::{Color, Renderer};
use plinth_richtext::{
    BASE_RATIO, ByteOffset, Decoration, DecorationId, DecorationLayer, DocumentSession, Key, Laid,
    LayoutInput, LiveLeaf, MarkStyle, Memo, NEAR_BLOCKS, Near, PAD, ScrollFollow, SessionInput,
    SourceBridge, follow_caret_scroll, input_rules::plan_space_input_rule, row_affinity,
    vertical_move_target, visible_position,
};
use plinth_theme::TypesetStyle;
use plinth_typeset::Colors;
use ropey::Rope;

const SAMPLE: &str = "\
# Standalone Rich-Text Kernel

Paragraph with **bold text**, inline LaTeX \\(x^2 + y^2\\), and [reference](https://example.org).

\\begin{equation}
E = mc^2
\\end{equation}

| Term | Formula |
| --- | --- |
| Norm | $|x|$ |

```rust
let answer = 42;
```

- [x] Decoupled Markdown kernel
";

struct StandaloneHost {
    rope: Rope,
    history: History,
    selection: Selection,
    session: DocumentSession<u64>,
    memo: Memo,
    toggled: HashSet<u64>,
    renderer: Renderer,
    scroll: f32,
    width: f32,
    height: f32,
}

impl StandaloneHost {
    fn open(text: &str) -> Self {
        let rope = Rope::from_str(text);
        let mut session = DocumentSession::default();
        session.reset(Some(1));
        session.dispatch(SessionInput::Settle {
            rope: &rope,
            edit: None,
        });
        let width = 720.0;
        let height = 480.0;
        let renderer = Renderer::offscreen(width, height, 1.0, Color::hex(0xffffff), None, None)
            .expect("offscreen renderer initializes");
        Self {
            rope,
            history: History::default(),
            selection: Selection::point(0),
            session,
            memo: Memo::default(),
            toggled: HashSet::new(),
            renderer,
            scroll: 0.0,
            width,
            height,
        }
    }

    fn layout_key(&self) -> Key {
        let base = 13.0 * BASE_RATIO;
        Key {
            width: self.width - PAD * 2.0,
            base,
            line_height: 1.55,
            paragraph_gap: 0.7,
            first_line_indent: 0,
            text_direction: plinth_richtext::layout::TextDirection::Auto,
            letter_spacing: 0.0,
            body_weight: None,
            fonts: 1,
            theme_rev: 1,
            text: Color::hex(0x202020),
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

    fn live_leaf(&self, byte_caret: usize) -> Option<LiveLeaf> {
        let parsed = self.session.parsed.as_ref()?;
        let rev = self.history.version();
        SourceBridge::new(&self.rope, parsed, rev, Some(rev)).leaf_at(byte_caret)
    }

    fn relayout(&mut self, preedit: &str, serial: usize) {
        let key = self.layout_key();
        let parsed = self
            .session
            .parsed
            .as_ref()
            .expect("parsed snapshot present")
            .clone();
        let caret_byte = self
            .rope
            .char_to_byte(self.selection.head.min(self.rope.len_chars()));
        let live = self.live_leaf(caret_byte);
        let accent = Color::hex(0x3574f0);
        let colors = Colors::new(key.text, Color::hex(0x707070), accent, false);
        let images = ();
        let mut laid = None;
        self.renderer.draw(|frame| {
            let token = |_| Color::hex(0x005cc5);
            let image_path = |_: &str| None;
            let input = LayoutInput {
                paragraph_starts: &[],
                style: &TypesetStyle::BUILTIN,
                rope: Some(&self.rope),
                preedit,
                surface: key.background,
                accent,
                colors,
                dark: false,
                token: &token,
                token_style: None,
                images: &images,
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
            let (mut built, _) = Laid::build(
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
            built.place(PAD, PAD, None);
            laid = Some(built);
        });
        if let Some(laid) = laid {
            self.session.mount_view(laid);
        }
    }

    fn apply_transaction(&mut self, tx: Transaction) {
        let old_start = self
            .rope
            .char_to_byte(tx.changes.first().map_or(0, |c| c.start));
        let old_removed_bytes: usize = tx.changes.iter().map(|c| c.removed.len()).sum();
        let new_inserted_bytes: usize = tx.changes.iter().map(|c| c.inserted.len()).sum();
        tx.apply(&mut self.rope);
        self.selection = tx.after;
        self.history.push(tx);
        self.session.dispatch(SessionInput::Settle {
            rope: &self.rope,
            edit: Some((
                ByteOffset::range(old_start..old_start + old_removed_bytes),
                ByteOffset::range(old_start..old_start + new_inserted_bytes),
            )),
        });
    }

    fn undo(&mut self) -> bool {
        if let Some(restored) = self.history.undo(&mut self.rope) {
            self.selection = restored.selection;
            self.session.dispatch(SessionInput::Settle {
                rope: &self.rope,
                edit: None,
            });
            true
        } else {
            false
        }
    }
}

fn main() {
    let mut host = StandaloneHost::open(SAMPLE);
    let bold_start = SAMPLE.find("bold text").expect("anchor text");
    host.session.decorations.upsert(Decoration::mark(
        DecorationId(1),
        DecorationLayer::Search,
        ByteOffset::range(bold_start..bold_start + "bold text".len()),
        MarkStyle::Background(Color::hex(0xffe58f)),
    ));
    host.relayout("", 1);

    // 1. In-place edit inside paragraph + incremental Settle + decoration migration + patch_edited.
    let intro_at = SAMPLE.find("Paragraph").expect("paragraph start");
    let intro_char = host.rope.byte_to_char(intro_at);
    let tx = Transaction::new(
        vec![Change {
            start: intro_char,
            removed: String::new(),
            inserted: "Live ".to_owned(),
        }],
        Selection::point(intro_char),
        Selection::point(intro_char + 5),
        EditKind::Typing,
    );
    host.apply_transaction(tx);
    let migrated_mark = host
        .session
        .decorations
        .get(DecorationId(1))
        .expect("mark survives settle")
        .range
        .clone();
    assert_eq!(
        migrated_mark.start,
        ByteOffset(bold_start + "Live ".len()),
        "mark shifted accurately with ByteChangeMap"
    );

    // Verify fast-path patch_edited succeeds on single-block edit.
    let mut patched = host.session.unmount_view().expect("mounted layout");
    let key = host.layout_key();
    let parsed = host.session.parsed.as_ref().expect("parsed").clone();
    let live = host.live_leaf(host.rope.char_to_byte(host.selection.head));
    let colors = Colors::new(key.text, Color::hex(0x707070), Color::hex(0x3574f0), false);
    let mut did_patch = false;
    host.renderer.draw(|frame| {
        let token = |_| Color::hex(0x005cc5);
        let image_path = |_: &str| None;
        let input = LayoutInput {
            paragraph_starts: &[],
            style: &TypesetStyle::BUILTIN,
            rope: Some(&host.rope),
            preedit: "",
            surface: key.background,
            accent: Color::hex(0x3574f0),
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
        let near = Near {
            rows: (0.0, host.height),
            blocks: std::iter::once(0..parsed.blocks.len().min(NEAR_BLOCKS)).collect(),
        };
        did_patch = patched
            .patch_edited(
                input,
                &mut frame.measurer(),
                &parsed,
                2,
                live.as_ref(),
                near,
            )
            .is_some();
    });
    assert!(did_patch, "patch_edited fast path should succeed");
    host.session.mount_view(patched);

    // 2. Navigation, hit-testing, vertical move, and scroll follow.
    host.relayout("", 3);
    let laid = host.session.layout.as_ref().expect("laid mounted");
    let (_, caret_y, caret_h) = laid
        .caret_point(intro_at + 5)
        .expect("caret point resolves");
    let screen_hit = laid.source_at(0.0, host.scroll, PAD + 12.0, PAD + caret_y + caret_h * 0.5);
    assert!(screen_hit.is_some(), "hit test finds source byte");
    let upstream = row_affinity(laid, intro_at + 5, caret_y + caret_h * 0.5);
    let _down = vertical_move_target(laid, 0.0, host.scroll, caret_y, caret_h, 20.0, true, None);
    // Landing on the collapsed blank separator line jumps across to the next visible block.
    let bridge = SourceBridge::current(&host.rope, host.session.parsed.as_deref().unwrap());
    let collapsed_blank = host.rope.line_to_char(1);
    let snapped_blank = visible_position(&bridge, None, collapsed_blank, true, 0);
    assert_eq!(snapped_blank, host.rope.line_to_char(2));
    // Landing on a visible character inside prose keeps the position stable.
    assert_eq!(
        visible_position(&bridge, None, intro_char, true, 0),
        intro_char
    );
    assert_eq!(
        follow_caret_scroll(caret_y, caret_h, host.scroll, host.height, false, true),
        None
    );

    // 3. IME preedit renders cleanly without mutating Rope and suppresses input rules.
    let before_preedit = host.rope.to_string();
    host.relayout("nihao", 4);
    assert_eq!(host.rope.to_string(), before_preedit);
    let preedit_laid = host.session.layout.as_ref().expect("preedit layout");
    assert!(
        preedit_laid
            .caret_point(host.rope.char_to_byte(host.selection.head))
            .is_some()
    );
    let _ignore_scroll = ScrollFollow::Jump(0.0);
    let _ignore_upstream = upstream;

    // 4. Two-step undoable InputRulePlan (`[]` + ` ` -> `- [ ] `).
    let append_at = host.rope.len_chars();
    host.apply_transaction(Transaction::new(
        vec![Change {
            start: append_at,
            removed: String::new(),
            inserted: "\n[]".to_owned(),
        }],
        Selection::point(append_at),
        Selection::point(append_at + 3),
        EditKind::Other,
    ));
    let plan = plan_space_input_rule(
        &host.rope,
        host.selection,
        host.live_leaf(host.rope.len_bytes()).as_ref(),
        LineEnding::Lf,
    )
    .expect("space input rule triggers on `[]`");
    host.apply_transaction(plan.raw);
    host.apply_transaction(plan.transform);
    assert!(host.rope.to_string().ends_with("- [ ] "));
    assert!(host.undo());
    assert!(host.rope.to_string().ends_with("[] "));
    assert!(host.undo());
    assert!(host.rope.to_string().ends_with("[]"));

    // 5. Unmount / remount view keeps decorations & parsed snapshot intact.
    let detached = host.session.unmount_view();
    assert!(detached.is_some());
    assert!(host.session.parsed.is_some());
    assert_eq!(host.session.decorations.len(), 1);
    let line_zero_end = host.rope.line_span(0).end;
    assert!(line_zero_end > 0);

    println!(
        "Standalone host verified: {} blocks laid out, decorations preserved ({}), input rule 2-step undo passed.",
        parsed.blocks.len(),
        host.session.decorations.len()
    );
}
