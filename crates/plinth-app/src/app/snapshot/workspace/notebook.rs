use super::*;

mod attachments;
mod header_hover;
mod tabs_and_home;
#[cfg(target_os = "macos")]
mod vibrancy;

#[test]
fn notebook_links_resolve_targets_without_a_backlinks_footer() {
    use crate::app::hits::MarkdownHit;
    use plinth_preview::note_links::LinkTarget;

    let (mut app, root) = note_app("minc-link-navigation");
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    let copy = root.join("Export/Notebook/薄荷.md");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, "# 薄荷副本\n").unwrap();
    std::fs::write(&tea, "# 茶\n\n[[薄荷|香草]] 和 [薄荷](../薄荷.md)。\n").unwrap();
    app.open_path(&tea);
    for _ in 0..3 {
        app.wait_for_markdown();
        paint(&mut app);
    }
    let link = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, hit)| matches!(hit, MarkdownHit::Link(LinkTarget::Wiki(t)) if t == "薄荷"))
        .expect("the Wiki link is a rendered hit");
    app.open_markdown_link(link);
    for _ in 0..3 {
        app.wait_for_markdown();
        paint(&mut app);
    }
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(mint.as_path())
    );
    app.scroll_markdown_to(f32::MAX);
    paint(&mut app);

    // 不再在正文末尾渲染「引用此笔记」区域。
    let preview = &app.preview.markdown;
    let layout = preview.session.layout.as_ref().unwrap();
    assert_eq!(preview.height, layout.height());

    let index = app.note_links.index.as_ref().unwrap();
    assert!(index.backlinks(&mint).is_some());
    assert!(index.backlinks(&copy).is_none());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn notebook_links_with_equally_near_targets_open_a_choice_not_a_note() {
    use crate::app::hits::MarkdownHit;
    use plinth_preview::note_links::LinkTarget;

    let (mut app, root) = note_app("minc-link-choice");
    let tea = root.join("Recipes/茶.md");
    let other = root.join("Recipes/Herbs/薄荷.md");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&tea, "[[薄荷]]").unwrap();
    std::fs::write(&other, "# Another mint").unwrap();
    app.open_path(&tea);
    for _ in 0..3 {
        app.wait_for_markdown();
        paint(&mut app);
    }
    let link = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, hit)| matches!(hit, MarkdownHit::Link(LinkTarget::Wiki(t)) if t == "薄荷"))
        .unwrap();
    app.open_markdown_link(link);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(tea.as_path())
    );
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.hits.len(), 2);
    let index = app.note_links.index.as_ref().unwrap();
    assert!(index.backlinks(&root.join("薄荷.md")).is_none());
    assert!(index.backlinks(&other).is_none());
    let (notes, _) = app.overlays.picker.wiki_links().unwrap();
    let candidate = app
        .overlays
        .picker
        .hits
        .iter()
        .position(|&i| notes[i].path == other)
        .unwrap();
    app.overlays.picker.selected = candidate;
    app.picker_accept();
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(other.as_path())
    );
    assert_eq!(std::fs::read_to_string(&tea).unwrap(), "[[薄荷]]");
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn writing_navigation_reuses_untouched_tabs_and_preserves_redo() {
    let (mut app, root) = note_app("writing-browse-redo");
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    app.open_path(&mint);
    let first = app.editor.active().unwrap().id;
    app.open_path(&tea);
    assert!(app.editor.document(first).is_none());
    let edited = app.editor.active().unwrap().id;
    app.run(Command::Insert("draft".into()));
    app.run(Command::Undo);
    app.open_path(&mint);
    app.open_path(&tea);
    assert_eq!(app.editor.active().unwrap().id, edited);
    app.run(Command::Redo);
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(!std::fs::read_to_string(&tea).unwrap().contains("draft"));
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn notebook_saves_after_idle_without_flushing_on_switch() {
    use web_time::{Duration, Instant};

    let (mut app, root) = note_app("minc-writing-autosave");
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    assert_eq!(app.config.auto_save, None);
    assert!(app.config.save_after_idle());
    assert!(!app.config.save_on_switch());
    app.open_path(&tea);
    let tea_id = app.editor.active().unwrap().id;
    app.run(Command::Insert("first edit\n".into()));
    let now = Instant::now();
    let deadline = now + Duration::from_millis(10);
    assert_eq!(app.auto_save_tick(now), Some(deadline));
    app.run(Command::Insert("second edit\n".into()));
    let later = now + Duration::from_millis(7);
    let revised = later + Duration::from_millis(10);
    assert_eq!(app.auto_save_tick(later), Some(revised));
    assert_eq!(app.auto_save_tick(deadline), Some(revised));
    assert!(
        !std::fs::read_to_string(&tea)
            .unwrap()
            .contains("second edit")
    );
    assert_eq!(app.auto_save_tick(revised), None);
    app.wait_for_saves();
    assert!(
        std::fs::read_to_string(&tea)
            .unwrap()
            .contains("second edit")
    );
    assert!(!app.editor.active().unwrap().is_dirty());

    app.run(Command::Insert("before switching\n".into()));
    let due = app.auto_save_tick(revised).unwrap();
    app.open_path(&mint);
    app.wait_for_saves();
    assert!(app.editor.document(tea_id).unwrap().is_dirty());
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(mint.as_path())
    );
    assert!(
        !std::fs::read_to_string(&tea)
            .unwrap()
            .contains("before switching")
    );
    assert_eq!(app.auto_save_tick(revised), Some(due));
    app.auto_save_tick(due);
    app.wait_for_saves();
    assert!(
        std::fs::read_to_string(&tea)
            .unwrap()
            .contains("before switching")
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn notebook_autosave_waits_for_idle_and_ime_after_continuous_typing() {
    use web_time::{Duration, Instant};
    use winit::event::Ime;

    let (mut app, root) = note_app("typing-deadline");
    let note = root.join("薄荷.md");
    let original = std::fs::read_to_string(&note).unwrap();
    app.open_path(&note);
    let now = Instant::now();
    for i in 0..45 {
        app.run(Command::Insert("字".into()));
        let edit = now + Duration::from_millis(i * 5);
        assert_eq!(
            app.auto_save_tick(edit),
            Some(edit + Duration::from_millis(10))
        );
    }
    app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
    assert_eq!(app.auto_save_tick(now + Duration::from_secs(60)), None);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), original);
    app.on_ime(Ime::Commit("你".into()));
    let committed = now + Duration::from_secs(61);
    let due = app.auto_save_tick(committed).unwrap();
    assert_eq!(due, committed + Duration::from_millis(10));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), original);
    app.auto_save_tick(due);
    app.wait_for_saves();
    assert_eq!(
        std::fs::read_to_string(&note).unwrap(),
        format!("{}你{original}", "字".repeat(45))
    );
    assert!(!app.editor.active().unwrap().is_dirty());
}

#[test]
fn notebook_autosave_does_not_retry_a_locked_revision_or_delay_the_next_edit() {
    use web_time::{Duration, Instant};
    let (mut app, root) = note_app("locked-auto-save");
    let note = root.join("薄荷.md");
    let original = std::fs::read_to_string(&note).unwrap();
    app.open_path(&note);
    let lock = plinth_config::WorkspaceLayout::new(&root)
        .acquire_lock()
        .unwrap();
    let now = Instant::now();
    app.run(Command::Insert("A".into()));
    let due = app.auto_save_tick(now).unwrap();
    assert_eq!(app.auto_save_tick(due), None);
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    assert!(app.editor.active().unwrap().is_dirty());
    drop(lock);
    let later = now + Duration::from_secs(60);
    assert_eq!(app.auto_save_tick(later), None);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), original);
    app.run(Command::Insert("B".into()));
    let due = later + Duration::from_millis(10);
    assert_eq!(app.auto_save_tick(later), Some(due));
    assert_eq!(app.auto_save_tick(due), None);
    app.wait_for_saves();
    assert_eq!(
        std::fs::read_to_string(note).unwrap(),
        format!("AB{original}")
    );
}

#[test]
fn notebook_autosave_keeps_manual_history_between_periodic_snapshots() {
    use crate::app::workspace::local_history::list_snapshots;
    let (mut app, root) = note_app("history-cadence");
    let note = root.join("薄荷.md");
    let history = root.join("history");
    app.history.local_history_root = Some(history.clone());
    app.open_path(&note);
    let id = app.editor.active().unwrap().id;
    for s in ["A", "B", "C"] {
        app.run(Command::Insert(s.into()));
        app.auto_save(&[id]);
        app.wait_for_saves();
    }
    assert!(std::fs::read_to_string(&note).unwrap().starts_with("ABC"));
    assert_eq!(list_snapshots(&history, &note).len(), 1);
    app.save_active();
    app.wait_for_saves();
    assert_eq!(list_snapshots(&history, &note).len(), 2);
    *app.history.recent_snapshots.get_mut(&note).unwrap() -= web_time::Duration::from_secs(300);
    app.run(Command::Insert("D".into()));
    app.auto_save(&[id]);
    app.wait_for_saves();
    let snapshots = list_snapshots(&history, &note);
    assert_eq!(snapshots.len(), 3);
    assert!(snapshots[0].preview.starts_with("ABCD"));
}

#[test]
fn notebook_preserves_the_open_document_if_switching_cannot_save_it() {
    let (mut app, root) = note_app("minc-writing-conflict");
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    app.open_path(&tea);
    let tea_id = app.editor.active().unwrap().id;
    app.run(Command::Insert("local edit\n".into()));
    std::fs::write(&tea, "An external process replaced this note.\n").unwrap();

    // 冲突中的文档不能自动保存时保留在原标签中，新打开的文件切到旁边的标签打开，互不覆盖。
    app.open_path(&mint);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(mint.as_path())
    );
    let tea_doc = app.editor.document(tea_id).unwrap();
    assert!(tea_doc.is_dirty());
    assert_eq!(
        std::fs::read_to_string(&tea).unwrap(),
        "An external process replaced this note.\n"
    );

    // 切换目录展开状态时保留冲突中的标签。
    paint(&mut app);
    let recipes = root.join("Recipes");
    let row = app
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .row_of(&recipes)
        .unwrap();
    let expanded = app.editor.workspace.as_ref().unwrap().rows()[row].expanded;
    let at = tree_row_center(&app, row);
    click(&mut app, at);
    assert_ne!(
        app.editor.workspace.as_ref().unwrap().rows()[row].expanded,
        expanded
    );
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));
    let tea_doc = app.editor.document(tea_id).unwrap();
    assert!(tea_doc.is_dirty());
    assert_eq!(
        std::fs::read_to_string(&tea).unwrap(),
        "An external process replaced this note.\n"
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn notebook_switch_prompts_to_save_when_auto_save_is_off() {
    let (mut app, root) = note_app("minc-switch-confirm");
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    let original_tea = std::fs::read_to_string(&tea).unwrap();

    app.open_path(&tea);
    let tea_id = app.editor.active().unwrap().id;
    app.run(Command::Insert("unsaved draft\n".into()));

    // 自动保存关闭且当前标签有未保存修改时，切换打开其他文件不会丢失草稿。
    app.open_path(&mint);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(mint.as_path())
    );
    assert!(app.editor.document(tea_id).unwrap().is_dirty());
    assert_eq!(std::fs::read_to_string(&tea).unwrap(), original_tea);

    // 关闭含有未保存修改的标签时提示确认：取消保留、放弃不写盘、保存则写回磁盘。
    let tea_idx = app.editor.index_of(tea_id).unwrap();
    app.close_tab(tea_idx);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(app.closing.prompt.is_none());
    assert!(app.editor.document(tea_id).is_some());
    assert_eq!(std::fs::read_to_string(&tea).unwrap(), original_tea);

    let tea_idx = app.editor.index_of(tea_id).unwrap();
    app.close_tab(tea_idx);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Save);
    app.wait_for_saves();
    assert!(app.closing.prompt.is_none());
    assert!(app.editor.document(tea_id).is_none());
    assert!(
        std::fs::read_to_string(&tea)
            .unwrap()
            .contains("unsaved draft")
    );

    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn auto_save_uses_the_same_timer_for_attached_and_external_files() {
    use plinth_config::AutoSave;
    use web_time::Instant;
    let (mut app, a, b) = attached_workspace("save-scope");
    let outside = a.parent().unwrap().join("outside.md");
    std::fs::write(&outside, "outside").unwrap();
    app.config.auto_save = None;
    let note = b.join("note.md");
    app.open_path(&note);
    app.run(Command::Insert("B".into()));
    app.open_path(&outside);
    app.wait_for_saves();
    assert!(!std::fs::read_to_string(&note).unwrap().starts_with('B'));
    app.run(Command::Insert("A".into()));
    let now = Instant::now();
    let due = app.auto_save_tick(now).unwrap();
    assert_eq!(due, now + web_time::Duration::from_millis(10));
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "outside");
    app.auto_save_tick(due);
    app.wait_for_saves();
    assert!(std::fs::read_to_string(&note).unwrap().starts_with('B'));
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "Aoutside");
    app.run(Command::Insert("B".into()));
    let id = app.editor.active().unwrap().id;
    app.panels.sidebar.legacy_chrome = false;
    app.run_action(crate::keymap::Action::CloseTab);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Cancel);
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "Aoutside");
    app.config.auto_save = Some(AutoSave::OnFocusChange);
    app.auto_save(&[id]);
    app.wait_for_saves();
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "ABoutside");
}

#[test]
fn auto_save_respects_close_confirmation_and_discard() {
    use web_time::Instant;
    for discard in [false, true] {
        let (mut app, root) = note_app("pending-close");
        let note = root.join("薄荷.md");
        let original = std::fs::read(&note).unwrap();
        app.open_path(&note);
        app.config.hot_exit = Some(false);
        app.run(Command::Insert("local ".into()));
        let id = app.editor.active().unwrap().id;
        let due = app.auto_save_tick(Instant::now()).unwrap();
        // A failed close-time write asks for confirmation. The lock can clear while
        // this window is waiting for the user or for a different window to quit.
        let lock = plinth_config::WorkspaceLayout::new(&root)
            .acquire_lock()
            .unwrap();
        app.request_quit();
        assert!(app.closing.prompt.is_some());
        drop(lock);
        if discard {
            app.answer_save_prompt(SaveChoice::Discard);
            assert!(app.closing.quit_requested);
        }
        app.auto_save_tick(due);
        app.auto_save(&[id]);
        app.wait_for_saves();
        assert_eq!(std::fs::read(&note).unwrap(), original, "discard={discard}");
        if !discard {
            app.answer_save_prompt(SaveChoice::Cancel);
            app.auto_save(&[id]);
            app.wait_for_saves();
            assert!(std::fs::read(&note).unwrap().starts_with(b"local "));
        }
    }
}

#[test]
fn auto_save_close_does_not_flush_an_active_composition() {
    use winit::event::Ime;
    let (mut app, root) = note_app("ime-close");
    let note = root.join("薄荷.md");
    let original = std::fs::read(&note).unwrap();
    app.open_path(&note);
    app.run(Command::Insert("A".into()));
    app.on_ime(Ime::Preedit("ni".into(), Some((2, 2))));
    app.run_action(crate::keymap::Action::CloseTab);
    assert_eq!(std::fs::read(&note).unwrap(), original);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(app.editor.active().unwrap().is_dirty());
}

#[test]
fn auto_save_does_not_write_when_reselecting_the_active_note() {
    let (mut app, root) = note_app("same-note");
    let note = root.join("薄荷.md");
    let original = std::fs::read(&note).unwrap();
    app.open_path(&note);
    app.run(Command::Insert("A".into()));
    app.open_path(&note);
    app.wait_for_saves();
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read(&note).unwrap(), original);
}

#[test]
fn auto_save_close_tab_asks_before_writing_and_quit_only_backs_up() {
    let (mut app, root) = note_app("close-before-timer");
    let note = root.join("薄荷.md");
    let original = std::fs::read(&note).unwrap();
    app.backup.root = Some(super::session::backup_root("close-before-timer"));
    app.open_path(&note);
    app.run(Command::Insert("unsaved".into()));
    app.run_action(crate::keymap::Action::CloseTab);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Cancel);
    assert_eq!(std::fs::read(&note).unwrap(), original);
    app.request_quit();
    assert!(app.closing.quit_requested);
    assert_eq!(std::fs::read(note).unwrap(), original);
}

#[test]
fn writing_tab_survives_manual_save_undo_and_idle_save() {
    use web_time::Instant;
    for mode in ["manual", "idle", "undo", "switch"] {
        let (mut app, root) = note_app(&format!("keep-tab-{mode}"));
        let tea = root.join("Recipes/茶.md");
        let mint = root.join("薄荷.md");
        app.open_path(&tea);
        let id = app.editor.active().unwrap().id;
        app.run(Command::Insert("draft".into()));
        match mode {
            "manual" => app.save_active(),
            "idle" => {
                let due = app.auto_save_tick(Instant::now()).unwrap();
                app.auto_save_tick(due);
            }
            "undo" => app.run(Command::Undo),
            _ => app.config.save_on_switch = Some(true),
        }
        app.wait_for_saves();
        app.open_path(&mint);
        app.wait_for_saves();
        assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&mint));
        let doc = app
            .editor
            .document(id)
            .unwrap_or_else(|| panic!("lost {mode} tab"));
        assert!(!doc.is_dirty());
        assert!(!doc.is_pinned());
        assert_eq!(
            std::fs::read_to_string(&tea).unwrap().contains("draft"),
            mode != "undo"
        );
        std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }
}
