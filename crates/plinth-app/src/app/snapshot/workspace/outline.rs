use super::*;
use crate::keymap::Action;

fn settle(app: &mut App) {
    settle_markdown(app, 8);
}

#[test]
fn right_sidebar_outline_command_opens_single_heading() {
    let dir = sample_folder("outline-command");
    let path = dir.join("note.md");
    std::fs::write(&path, "# Heading\n\nText.\n").unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    settle(&mut app);
    assert!(app.panels.outline.items.is_empty());
    assert!(app.run_action(Action::ShowOutline));
    app.panels.right_sidebar.motion = None;
    settle(&mut app);
    assert!(app.right_sidebar_present());
    assert_eq!(
        app.sidebar_tool(),
        crate::app::workspace::right_sidebar::tools::Tool::Outline
    );
    assert_eq!(app.panels.outline.items.len(), 1);
    assert_eq!(app.panels.right_sidebar.tools.rows[0].name, "Heading");

    // Removing the last heading must keep the right panel available for Undo.
    let refresh = |app: &mut App| {
        if let Some(due) = app.sync_outline(web_time::Instant::now()) {
            app.sync_outline(due);
        }
        settle(app);
    };
    app.focus = Focus::Editor;
    app.select(0, 2);
    app.run(Command::Insert(" ".into()));
    refresh(&mut app);
    assert!(app.right_sidebar_present());
    assert!(app.panels.right_sidebar.tools.rows.is_empty());
    app.run(Command::Undo);
    refresh(&mut app);
    assert_eq!(app.panels.right_sidebar.tools.rows[0].name, "Heading");
}

#[test]
fn scroll_pacing_outline_tracks_viewport_in_right_sidebar() {
    let dir = sample_folder("outline-scroll-pacing");
    let path = dir.join("headings.md");
    let mut text = String::from("Intro[^a]\n\n[^a]: footnote\n\n");
    let mut headings = Vec::new();
    for i in 0..120 {
        headings.push(text.len());
        text.push_str(&format!("## 第 {i} 节\n\nBody text.\n\n"));
    }
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    assert!(app.run_action(Action::ShowOutline));
    app.panels.right_sidebar.motion = None;
    settle(&mut app);
    assert_eq!(app.panels.outline.items.len(), headings.len());
    let max = app.preview.markdown.max_scroll();
    assert!(max > 0.0);
    for y in [0.0, max * 0.25, max * 0.9, max, max * 0.5, 0.0] {
        app.scroll_markdown_to(y);
        paint(&mut app);
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let probe = md.scroll()
            + if md.scroll() >= md.max_scroll() - 1.0 {
                md.area.h * 0.5
            } else {
                24.0
            };
        let expected = headings
            .iter()
            .take_while(|&&byte| laid.content_y(laid.source_top(byte).unwrap()).max(0.0) <= probe)
            .count()
            .saturating_sub(1);
        assert_eq!(app.outline_current(), Some(expected));
        let (track, _) = app.hits.panel.scrollbar.unwrap();
        let h = app.sidebar_list_row_height();
        let top = expected as f32 * h - app.panels.right_sidebar.plugin.scroll;
        assert!(
            top >= -0.1 && top + h <= track.h + 0.1,
            "heading {expected} at {top}"
        );
        if y == max {
            // Scrolling the outline independently must survive a repaint.
            app.panels.right_sidebar.plugin.scroll = 0.0;
            paint(&mut app);
            assert_eq!(app.panels.right_sidebar.plugin.scroll, 0.0);
        }
    }
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    settle(&mut app);
    assert_eq!(app.outline_current(), Some(0));
}

#[test]
fn right_sidebar_outline_command_respects_fullscreen_diagram() {
    let path = sample_folder("viewer-outline").join("note.md");
    std::fs::write(
        &path,
        "# Title\n\n```mermaid\nflowchart LR\n  A --> B\n```\n",
    )
    .unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    settle(&mut app);
    app.hits.markdown_expand = Some("flowchart LR\n  A --> B\n".into());
    app.open_diagram_view();
    assert!(!app.outline_view_available());
    app.show_outline();
    assert!(!app.right_sidebar_present());
    app.close_diagram_view();
    assert!(app.outline_view_available());
    app.show_outline();
    assert!(app.right_sidebar_present());
}

#[test]
fn outline_compresses_skipped_heading_levels_and_omits_flat_gutter() {
    let dir = sample_folder("outline-compact-depths");
    let skipped = dir.join("skipped.md");
    std::fs::write(&skipped, "# Title\n\n### Child\n\n##### Leaf\n").unwrap();
    let flat = dir.join("flat.md");
    std::fs::write(&flat, "## First\n\n## Second\n").unwrap();

    let mut app = app_with(&skipped, false);
    assert!(app.run_action(Action::ShowOutline));
    app.panels.right_sidebar.motion = None;
    settle(&mut app);
    assert_eq!(app.panels.outline.depths, vec![0, 1, 2]);
    assert!(app.panels.outline.has_parents);
    assert_eq!(
        app.panels
            .right_sidebar
            .tools
            .rows
            .iter()
            .map(|r| r.depth)
            .collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    assert!(app.panels.right_sidebar.tools.has_parents);

    app.open_path(&flat);
    settle(&mut app);
    assert_eq!(app.panels.outline.depths, vec![0, 0]);
    assert!(!app.panels.outline.has_parents);
    assert!(!app.panels.right_sidebar.tools.has_parents);
    let _ = std::fs::remove_dir_all(dir);
}
