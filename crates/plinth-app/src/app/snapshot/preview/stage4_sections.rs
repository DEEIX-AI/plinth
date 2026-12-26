//! End-to-end snapshot tests for collapsible Markdown headings (#373) and whole-section dragging (#455).

use plinth_editor::FoldCommand;
use winit::event::MouseButton;
use winit::keyboard::ModifiersState;

use super::*;

fn hover_handle(app: &mut App, x: f32, y: f32) {
    app.on_mouse_move(x, y);
    if let Some(since) = app.preview.markdown.blocks.hover_since.as_mut() {
        *since =
            web_time::Instant::now() - crate::app::preview::markdown::block_ops::HANDLE_HOVER_DELAY;
    }
    let _ = app.block_handle_hover_tick(web_time::Instant::now());
    paint(app);
}

fn find_hit<'a>(
    app: &'a App,
    doc_source: &str,
    needle: &str,
) -> &'a crate::app::preview::markdown::block_ops::BlockHit {
    let start = doc_source
        .find(needle)
        .unwrap_or_else(|| panic!("missing {needle:?}"));
    app.preview
        .markdown
        .blocks
        .hits
        .iter()
        .find(|h| h.unit.range.start == start)
        .unwrap_or_else(|| panic!("no hit starting at {needle:?} ({start})"))
}

fn drag_handle_to(app: &mut App, from: (f32, f32), to_y: f32, mods: ModifiersState) {
    app.pointer.modifiers = mods;
    hover_handle(app, from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    let mid_y = from.1 + if to_y >= from.1 { 10.0 } else { -10.0 };
    app.on_mouse_move(from.0, mid_y);
    app.on_mouse_move(from.0, to_y);
    paint(app);
    app.on_mouse_up(MouseButton::Left);
    app.pointer.modifiers = ModifiersState::empty();
    settle(app);
}

#[test]
fn default_drag_heading_moves_whole_section_and_alt_reverts_to_single_block() {
    let source = concat!(
        "# Doc\n\n",
        "## Alpha\n\n",
        "Alpha body\n\n",
        "### Sub A\n\n",
        "- item 1\n- item 2\n\n",
        "## Beta\n\n",
        "Beta body\n",
    );
    let (mut app, dir) = live_doc("stage4-section-default-on", source);
    settle(&mut app);
    assert!(app.drag_heading_section_active());
    assert!(app.markdown_collapsible_headings_on());

    // Default drag (no Alt) moves the entire H2 section (including H3, list, and paragraph) verbatim.
    let alpha = find_hit(&app, source, "## Alpha").clone();
    let beta_body = find_hit(&app, source, "Beta body").clone();
    let from = (
        alpha.handle.x + alpha.handle.w * 0.5,
        alpha.handle.y + alpha.handle.h * 0.5,
    );
    drag_handle_to(
        &mut app,
        from,
        beta_body.rect.bottom() + 4.0,
        ModifiersState::empty(),
    );
    let after = doc_text(&app);
    assert!(after.find("## Beta").unwrap() < after.find("## Alpha").unwrap());
    assert!(after.contains("## Alpha\n\nAlpha body\n\n### Sub A\n\n- item 1\n- item 2"));

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // Holding Alt temporarily reverts to single-block heading move.
    let alpha = find_hit(&app, source, "## Alpha").clone();
    let beta_body = find_hit(&app, source, "Beta body").clone();
    let from = (
        alpha.handle.x + alpha.handle.w * 0.5,
        alpha.handle.y + alpha.handle.h * 0.5,
    );
    drag_handle_to(
        &mut app,
        from,
        beta_body.rect.bottom() + 4.0,
        ModifiersState::ALT,
    );
    let single = doc_text(&app);
    assert!(single.find("Alpha body").unwrap() < single.find("## Alpha").unwrap());

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn setting_drag_heading_section_off_moves_single_block_and_alt_moves_section() {
    let source = concat!(
        "# Doc\n\n",
        "## Alpha\n\n",
        "Alpha body\n\n",
        "## Beta\n\n",
        "Beta body\n",
    );
    let (mut app, dir) = live_doc("stage4-section-setting-off", source);
    app.config.markdown_drag_heading_section = Some(false);
    settle(&mut app);
    assert!(!app.drag_heading_section_active());

    // With setting OFF, default drag moves only the heading block.
    let alpha = find_hit(&app, source, "## Alpha").clone();
    let beta_body = find_hit(&app, source, "Beta body").clone();
    let from = (
        alpha.handle.x + alpha.handle.w * 0.5,
        alpha.handle.y + alpha.handle.h * 0.5,
    );
    drag_handle_to(
        &mut app,
        from,
        beta_body.rect.bottom() + 4.0,
        ModifiersState::empty(),
    );
    let single = doc_text(&app);
    assert!(single.find("Alpha body").unwrap() < single.find("## Alpha").unwrap());

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // Holding Alt moves the entire section.
    let alpha = find_hit(&app, source, "## Alpha").clone();
    let beta_body = find_hit(&app, source, "Beta body").clone();
    let from = (
        alpha.handle.x + alpha.handle.w * 0.5,
        alpha.handle.y + alpha.handle.h * 0.5,
    );
    drag_handle_to(
        &mut app,
        from,
        beta_body.rect.bottom() + 4.0,
        ModifiersState::ALT,
    );
    let after = doc_text(&app);
    assert!(after.find("## Beta").unwrap() < after.find("## Alpha").unwrap());
    assert!(after.contains("## Alpha\n\nAlpha body"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mid_drag_alt_toggle_switches_between_section_mode_and_single_heading() {
    let source = concat!(
        "# Doc\n\n",
        "## Alpha\n\n",
        "Alpha body\n\n",
        "## Beta\n\n",
        "Beta body\n",
    );
    let (mut app, dir) = live_doc("stage4-section-mid-drag-alt", source);
    settle(&mut app);

    let alpha = find_hit(&app, source, "## Alpha").clone();
    let beta_body = find_hit(&app, source, "Beta body").clone();
    let from = (
        alpha.handle.x + alpha.handle.w * 0.5,
        alpha.handle.y + alpha.handle.h * 0.5,
    );

    hover_handle(&mut app, from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(from.0, from.1 + 12.0);
    app.on_mouse_move(from.0, beta_body.rect.bottom() + 4.0);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .unwrap()
            .section_mode
    );

    // Press Alt mid-drag -> switches to single-block mode.
    app.pointer.modifiers = ModifiersState::ALT;
    app.sync_block_drag_modifiers();
    assert!(
        !app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .unwrap()
            .section_mode
    );

    // Release Alt mid-drag -> switches back to section mode.
    app.pointer.modifiers = ModifiersState::empty();
    app.sync_block_drag_modifiers();
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .unwrap()
            .section_mode
    );
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);

    let after = doc_text(&app);
    assert!(after.find("## Beta").unwrap() < after.find("## Alpha").unwrap());
    assert!(after.contains("## Alpha\n\nAlpha body"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn short_click_heading_handle_selects_section_by_default_and_alt_click_selects_single_block() {
    let source = concat!(
        "# Doc\n\n",
        "## Alpha\n\n",
        "Alpha body\n\n",
        "## Beta\n\n",
        "Beta body\n",
    );
    let (mut app, dir) = live_doc("stage4-section-short-click", source);
    settle(&mut app);

    let alpha = find_hit(&app, source, "## Alpha").clone();
    let pt = (
        alpha.handle.x + alpha.handle.w * 0.5,
        alpha.handle.y + alpha.handle.h * 0.5,
    );

    // Short click selects full section (heading + body).
    hover_handle(&mut app, pt.0, pt.1);
    app.pointer.modifiers = ModifiersState::empty();
    super::click(&mut app, pt);
    paint(&mut app);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    // Second click toggles selection off.
    super::click(&mut app, pt);
    paint(&mut app);
    assert!(app.active_block_selection().is_none());

    // Alt+click selects only the heading block.
    hover_handle(&mut app, pt.0, pt.1);
    app.pointer.modifiers = ModifiersState::ALT;
    super::click(&mut app, pt);
    app.pointer.modifiers = ModifiersState::empty();
    paint(&mut app);
    assert_eq!(
        app.active_block_selection().unwrap().raw_ranges(),
        vec![alpha.unit.range]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dropping_section_below_collapsed_heading_inserts_after_hidden_body() {
    let source = concat!(
        "# Doc\n\n",
        "## Alpha\n\n",
        "Alpha hidden body\n\n",
        "## Beta\n\n",
        "Beta body\n",
    );
    let (mut app, dir) = live_doc("stage4-drop-below-collapsed", source);
    app.config.markdown_collapsible_headings = Some(true);
    app.preview.markdown.session.folds.bump_rev();
    settle(&mut app);

    // Collapse ## Alpha (hit index 1).
    let alpha_fold = app.preview.markdown.heading_fold_hits[1].clone();
    super::click(
        &mut app,
        (
            alpha_fold.toggle_rect.x + alpha_fold.toggle_rect.w * 0.5,
            alpha_fold.toggle_rect.y + alpha_fold.toggle_rect.h * 0.5,
        ),
    );
    settle(&mut app);

    // Drag ## Beta up to just below the collapsed ## Alpha heading.
    let alpha = find_hit(&app, source, "## Alpha").clone();
    let beta = find_hit(&app, source, "## Beta").clone();
    drag_handle_to(
        &mut app,
        (
            beta.handle.x + beta.handle.w * 0.5,
            beta.handle.y + beta.handle.h * 0.5,
        ),
        alpha.rect.bottom() + 2.0,
        ModifiersState::empty(),
    );

    let after = doc_text(&app);
    let alpha_pos = after.find("## Alpha").unwrap();
    let hidden_pos = after.find("Alpha hidden body").unwrap();
    let beta_pos = after.find("## Beta").unwrap();
    assert!(alpha_pos < hidden_pos);
    assert!(
        hidden_pos < beta_pos,
        "dropping below collapsed heading should not split it from its hidden body: {after:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn in_page_anchor_and_live_find_auto_unfold_collapsed_headings() {
    let source = concat!(
        "# Root\n\n",
        "Intro\n\n",
        "## Hidden Target\n\n",
        "Secret needle phrase\n\n",
        "### Nested Child\n\n",
        "Nested body\n",
    );
    let (mut app, dir) = live_doc("stage4-auto-unfold-anchor-find", source);
    app.config.markdown_collapsible_headings = Some(true);
    app.preview.markdown.session.folds.bump_rev();
    settle(&mut app);

    let target_fold = app.preview.markdown.heading_fold_hits[1].clone();
    super::click(
        &mut app,
        (
            target_fold.toggle_rect.x + target_fold.toggle_rect.w * 0.5,
            target_fold.toggle_rect.y + target_fold.toggle_rect.h * 0.5,
        ),
    );
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(target_fold.block_index + 1)
    );

    // Live Preview reveal_match (used by Cmd+F) auto-unfolds the collapsed heading.
    let needle_start = source[..source.find("Secret needle phrase").unwrap()]
        .chars()
        .count();
    let needle_end = needle_start + "Secret needle phrase".chars().count();
    app.reveal_match(needle_start, needle_end);
    settle(&mut app);
    assert!(
        !app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(target_fold.block_index + 1)
    );

    // Collapse parent again and verify jumping to a hidden nested child anchor unfolds the parent.
    let target_fold = app.preview.markdown.heading_fold_hits[1].clone();
    super::click(
        &mut app,
        (
            target_fold.toggle_rect.x + target_fold.toggle_rect.w * 0.5,
            target_fold.toggle_rect.y + target_fold.toggle_rect.h * 0.5,
        ),
    );
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(target_fold.block_index + 2)
    );

    app.jump_to_anchor("nested-child");
    settle(&mut app);
    assert!(
        !app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(target_fold.block_index + 2)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn renaming_file_migrates_persisted_heading_folds() {
    let source = "# Top\n\n## Alpha\n\nBody\n";
    let (mut app, dir) = live_doc("stage4-rename-migrates-folds", source);
    let old_path = app.editor.active().unwrap().path.clone().unwrap();
    let new_path = old_path.with_file_name("renamed-note.md");
    app.update_state(|s| {
        s.markdown_folded_headings
            .insert(old_path.clone(), vec!["h2:0:Alpha".into()]);
    });

    app.relocate_workspace_references(&old_path, &new_path);

    assert!(!app.state.markdown_folded_headings.contains_key(&old_path));
    assert_eq!(
        app.state.markdown_folded_headings.get(&new_path),
        Some(&vec!["h2:0:Alpha".to_owned()])
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn collapsible_headings_default_on_toggle_nested_commands_and_state_persistence() {
    let source = concat!(
        "# Root\n\n",
        "Root intro\n\n",
        "## Parent\n\n",
        "Parent body\n\n",
        "### Child\n\n",
        "Child body\n\n",
        "## Sibling\n\n",
        "Sibling body\n",
    );
    let (mut app, dir) = live_doc("stage4-collapsible-headings", source);
    settle(&mut app);

    // Default ON: fold hits are populated immediately.
    assert!(app.markdown_collapsible_headings_on());
    assert_eq!(app.preview.markdown.heading_fold_hits.len(), 4);

    // Toggle OFF: fold hits clear.
    app.config.markdown_collapsible_headings = Some(false);
    app.preview.markdown.session.folds.bump_rev();
    settle(&mut app);
    assert!(!app.markdown_collapsible_headings_on());
    assert!(app.preview.markdown.heading_fold_hits.is_empty());

    // Re-enable setting.
    app.config.markdown_collapsible_headings = Some(true);
    app.preview.markdown.session.folds.bump_rev();
    settle(&mut app);
    assert_eq!(app.preview.markdown.heading_fold_hits.len(), 4);

    // Collapse ### Child first, then ## Parent.
    let child_hit = app.preview.markdown.heading_fold_hits[2].clone();
    let child_pt = (
        child_hit.toggle_rect.x + child_hit.toggle_rect.w * 0.5,
        child_hit.toggle_rect.y + child_hit.toggle_rect.h * 0.5,
    );
    super::click(&mut app, child_pt);
    settle(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(laid.is_block_hidden(child_hit.block_index + 1));

    let parent_hit = app.preview.markdown.heading_fold_hits[1].clone();
    let parent_pt = (
        parent_hit.toggle_rect.x + parent_hit.toggle_rect.w * 0.5,
        parent_hit.toggle_rect.y + parent_hit.toggle_rect.h * 0.5,
    );
    super::click(&mut app, parent_pt);
    settle(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(laid.is_block_hidden(parent_hit.block_index + 1));
    assert!(laid.is_block_hidden(child_hit.block_index));

    // Clicking the collapsed `⋯` pill expands ## Parent while keeping ### Child folded.
    let pill = app.preview.markdown.heading_fold_hits[1]
        .pill_rect
        .expect("collapsed heading has pill");
    super::click(&mut app, (pill.x + pill.w * 0.5, pill.y + pill.h * 0.5));
    settle(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(!laid.is_block_hidden(parent_hit.block_index + 1));
    assert!(!laid.is_block_hidden(child_hit.block_index));
    assert!(laid.is_block_hidden(child_hit.block_index + 1));

    // Persist check: state holds the folded child key for this document path.
    let doc_path = app.editor.active().unwrap().path.clone().unwrap();
    assert!(
        app.state
            .markdown_folded_headings
            .get(&doc_path)
            .is_some_and(|keys| keys.iter().any(|k| k.contains("Child")))
    );

    // FoldLevel(2) collapses H2+ and leaves H1 visible.
    assert!(app.fold_markdown_headings(FoldCommand::FoldLevel(2)));
    settle(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(!laid.is_block_hidden(0));
    assert!(!laid.is_block_hidden(1));
    assert!(laid.is_block_hidden(parent_hit.block_index + 1));

    // Auto-unfold reveals a source offset inside a collapsed section.
    let child_body_byte = source.find("Child body").unwrap();
    assert!(app.reveal_markdown_source(child_body_byte));
    settle(&mut app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(!laid.is_block_hidden(child_hit.block_index + 1));

    // FoldAll & UnfoldAll round-trip cleanly.
    assert!(app.fold_markdown_headings(FoldCommand::FoldAll));
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(1)
    );
    assert!(app.fold_markdown_headings(FoldCommand::UnfoldAll));
    settle(&mut app);
    assert!(
        !app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(1)
    );
    assert!(!app.state.markdown_folded_headings.contains_key(&doc_path));

    // Restore from persisted state onto a fresh doc id.
    let doc_id = app.editor.active().unwrap().id;
    app.update_state(|s| {
        s.markdown_folded_headings
            .insert(doc_path.clone(), vec!["h2:0:Parent".into()]);
    });
    app.preview.markdown.session.folds.remove_doc(doc_id);
    app.restore_doc_heading_folds(doc_id, &doc_path);
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(parent_hit.block_index + 1)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_collapsed_heading_moves_hidden_section_and_preserves_fold_state() {
    let source = concat!(
        "# Doc\n\n",
        "## Alpha\n\n",
        "Hidden alpha body\n\n",
        "### Hidden sub\n\n",
        "Hidden sub body\n\n",
        "## Beta\n\n",
        "Beta body\n",
    );
    let (mut app, dir) = live_doc("stage4-drag-collapsed-section", source);
    app.config.markdown_collapsible_headings = Some(true);
    app.config.markdown_drag_heading_section = Some(false);
    app.preview.markdown.session.folds.bump_rev();
    settle(&mut app);

    // Collapse ## Alpha (hit index 1).
    let alpha_fold = app.preview.markdown.heading_fold_hits[1].clone();
    super::click(
        &mut app,
        (
            alpha_fold.toggle_rect.x + alpha_fold.toggle_rect.w * 0.5,
            alpha_fold.toggle_rect.y + alpha_fold.toggle_rect.h * 0.5,
        ),
    );
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(alpha_fold.block_index + 1)
    );

    // Drag collapsed ## Alpha WITHOUT Alt and with dragHeadingSection OFF -> still moves full hidden section!
    let alpha = find_hit(&app, source, "## Alpha").clone();
    let beta_body = find_hit(&app, source, "Beta body").clone();
    drag_handle_to(
        &mut app,
        (
            alpha.handle.x + alpha.handle.w * 0.5,
            alpha.handle.y + alpha.handle.h * 0.5,
        ),
        beta_body.rect.bottom() + 4.0,
        ModifiersState::empty(),
    );

    let after = doc_text(&app);
    assert!(after.find("## Beta").unwrap() < after.find("## Alpha").unwrap());
    assert!(after.contains("## Alpha\n\nHidden alpha body\n\n### Hidden sub\n\nHidden sub body"));

    // ## Alpha remains collapsed at its destination.
    let doc_id = app.editor.active().unwrap().id;
    let parsed = app.preview.markdown.parsed_for(doc_id).unwrap().clone();
    let new_alpha_idx = parsed
        .blocks
        .iter()
        .position(|b| matches!(b, plinth_preview::markdown::Block::Heading(2, i) if i.text.trim() == "Alpha"))
        .unwrap();
    assert!(app.is_heading_folded(doc_id, &parsed, new_alpha_idx));

    // Single Undo restores original document.
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn collapsible_headings_keep_drag_handle_unshifted_at_narrow_width_and_reveal_on_hover() {
    let source = concat!(
        "# Title\n\n",
        "Intro paragraph\n\n",
        "## Section\n\n",
        "Hidden body line\n\n",
        "## Next\n\n",
        "Editable paragraph\n",
    );
    let (mut app, dir) = live_doc("stage4-trailing-fold-narrow", source);
    app.config.markdown_collapsible_headings = Some(true);
    app.preview.markdown.session.folds.bump_rev();

    let background = app.palette.frame_bg;
    let renderer =
        plinth_render::Renderer::offscreen(520.0, 800.0, SCALE, background, None, None).unwrap();
    app.frame.renderer = Some(renderer);
    app.relayout();
    app.clamp_scroll();
    settle(&mut app);

    let (body_left, _) = app.preview.markdown.blocks.body_x.unwrap();
    let title_hit = find_hit(&app, source, "# Title").clone();
    let intro_hit = find_hit(&app, source, "Intro paragraph").clone();
    let section_hit = find_hit(&app, source, "## Section").clone();
    let rail = app.layout.outline_rail;

    // Heading drag handles stay aligned with paragraph handles and never shift into outline_rail.
    assert!((title_hit.handle.x - intro_hit.handle.x).abs() < 0.01);
    assert!((title_hit.handle.w - intro_hit.handle.w).abs() < 0.01);
    assert!((section_hit.handle.x - intro_hit.handle.x).abs() < 0.01);
    assert!((section_hit.handle.w - intro_hit.handle.w).abs() < 0.01);
    if rail.w > 0.0 {
        assert!(title_hit.handle.intersect(rail).w <= 0.0);
        assert!(section_hit.handle.intersect(rail).w <= 0.0);
    }

    // Trailing fold toggle sits to the right of the heading text.
    let sec_fold = app
        .preview
        .markdown
        .heading_fold_hits
        .iter()
        .find(|h| h.block_index == section_hit.unit.block_index)
        .unwrap()
        .clone();
    assert!(sec_fold.toggle_rect.x > body_left);
    assert!(!sec_fold.collapsed);

    // Expanded toggle reveals on row hover, tracks button hover, and clears on leave.
    app.on_mouse_move(
        sec_fold.row_rect.x + 10.0,
        sec_fold.row_rect.y + sec_fold.row_rect.h * 0.5,
    );
    assert!(app.preview.markdown.hover_heading_row.is_some());
    assert!(app.preview.markdown.hover_heading_fold.is_none());

    app.on_mouse_move(
        sec_fold.toggle_rect.x + sec_fold.toggle_rect.w * 0.5,
        sec_fold.toggle_rect.y + sec_fold.toggle_rect.h * 0.5,
    );
    assert!(app.preview.markdown.hover_heading_fold.is_some());
    assert_eq!(
        app.preview.markdown.hover_heading_row,
        app.preview.markdown.hover_heading_fold
    );

    // Move away to blank area below content -> both hover states clear.
    app.on_mouse_move(body_left + 10.0, 760.0);
    assert!(app.preview.markdown.hover_heading_row.is_none());
    assert!(app.preview.markdown.hover_heading_fold.is_none());

    // Collapse ## Section and verify typing in a visible paragraph still works cleanly (patch_edited path).
    super::click(
        &mut app,
        (
            sec_fold.toggle_rect.x + sec_fold.toggle_rect.w * 0.5,
            sec_fold.toggle_rect.y + sec_fold.toggle_rect.h * 0.5,
        ),
    );
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(sec_fold.block_index + 1)
    );

    let edit_byte = source.find("Editable paragraph").unwrap() + "Editable paragraph".len();
    let edit_char = source[..edit_byte].chars().count();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(edit_char);
    let key = crate::app::input::keyboard::KeyPress {
        state: winit::event::ElementState::Pressed,
        logical_key: winit::keyboard::Key::Character("!".into()),
        physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Digit1),
        location: winit::keyboard::KeyLocation::Standard,
        text: Some("!".to_owned()),
        repeat: false,
    };
    app.on_key_press(&key, "!", None);
    settle(&mut app);
    assert!(doc_text(&app).contains("Editable paragraph!"));
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(sec_fold.block_index + 1)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn heading_fold_split_borrow_paths_handle_reveal_caret_selection_and_anchor() {
    let source = concat!(
        "# Root\n\n",
        "Intro\n\n",
        "## Section\n\n",
        "Hidden body paragraph\n\n",
        "### Nested Target\n\n",
        "Nested body\n",
    );
    let (mut app, dir) = live_doc("heading-fold-split-borrow", source);
    settle(&mut app);

    let doc = app.editor.active().unwrap();
    let doc_id = doc.id;
    let rev = doc.revision;
    let body_start = source.find("Hidden body paragraph").unwrap();
    let body_end = body_start + "Hidden body paragraph".len();

    // No headings folded yet: reveal_markdown_source returns false immediately.
    assert!(!app.reveal_markdown_source(body_start));

    // Place caret and overlapping block selection inside the section body, then fold ## Section.
    let body_char = source[..body_start + 3].chars().count();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(body_char);
    app.preview.markdown.blocks.selection =
        Some(crate::app::preview::markdown::block_ops::BlockSelection {
            doc: doc_id,
            revision: rev,
            anchor: plinth_richtext::ByteOffset::range(body_start..body_end),
            ranges: vec![plinth_richtext::ByteOffset::range(body_start..body_end)],
        });
    let section_block = app.preview.markdown.heading_fold_hits[1].block_index;
    assert!(app.toggle_heading_fold_by_block(section_block));
    settle(&mut app);

    // Caret moved out of hidden body to heading end, and overlapping block selection cleared.
    let heading_end_char = source[..source.find("Hidden body").unwrap()]
        .trim_end()
        .chars()
        .count();
    let caret_char = app.editor.active().unwrap().selection.head;
    assert_eq!(caret_char, heading_end_char);
    assert!(app.preview.markdown.blocks.selection.is_none());

    // reveal_markdown_source unfolds the collapsed section when target byte is hidden.
    assert!(app.reveal_markdown_source(body_start));
    settle(&mut app);
    assert!(!app.reveal_markdown_source(body_start));

    // Re-fold ## Section, then jump to ### Nested Target via pending anchor scroll.
    assert!(app.toggle_heading_fold_by_block(section_block));
    settle(&mut app);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(section_block + 1)
    );
    app.preview.markdown.pending_anchor = Some((doc_id, "nested-target".to_owned()));
    app.scroll_to_pending_anchor();
    settle(&mut app);
    assert!(
        !app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .is_block_hidden(section_block + 1)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folding_moves_text_selections_out_of_the_hidden_body_before_typing() {
    use plinth_core::Selection;
    for (label, selection) in [
        ("reverse", Selection::new(7, 3)),
        ("forward", Selection::new(3, 7)),
        ("inside", Selection::point(5)),
        ("eof", Selection::point(8)),
    ] {
        let (mut app, dir) = live_doc(&format!("fold-text-{label}"), "# A\nbody");
        app.editor.active_mut().unwrap().selection = selection;
        assert!(app.toggle_heading_fold_by_block(0));
        settle(&mut app);
        assert!(
            app.preview
                .markdown
                .session
                .layout
                .as_ref()
                .unwrap()
                .is_block_hidden(1)
        );
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::point(3),
            "{label}"
        );
        app.insert_typed_text("X".into());
        settle(&mut app);
        assert_eq!(doc_text(&app), "# AX\nbody", "{label}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn deleting_a_nested_list_item_preserves_the_parent_paragraph_and_undo() {
    let source = "- parent\n  -\n    child\n\n  only parent\n- dst\n";
    let (mut app, dir) = live_doc("nested-child-delete", source);
    let hit = find_hit(&app, source, "  -\n");
    let range = plinth_richtext::ByteOffset::range(hit.unit.range.clone());
    let doc = app.editor.active().unwrap();
    app.preview.markdown.blocks.selection =
        Some(crate::app::preview::markdown::block_ops::BlockSelection {
            doc: doc.id,
            revision: doc.revision,
            anchor: range.clone(),
            ranges: vec![range],
        });
    assert!(app.delete_block_selection());
    assert_eq!(doc_text(&app), "- parent\n\n  only parent\n- dst\n");
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typing_before_a_footnote_keeps_the_trailing_paragraph_in_preview() {
    let (mut app, dir) = live_editing_doc(
        "footnote-tail",
        "xyz\n\n[^a]: note\n\nsuffix\n",
        "xyz",
        |_| {},
    );
    app.insert_typed_text("!".into());
    settle(&mut app);
    let after = doc_text(&app);
    let parsed = app.preview.markdown.session.parsed.as_deref().unwrap();
    assert_eq!(after, "xyz!\n\n[^a]: note\n\nsuffix\n");
    assert_eq!(
        parsed.ranges,
        plinth_preview::markdown::parse(&after).ranges
    );
    let _ = std::fs::remove_dir_all(&dir);
}
