use super::*;

mod attachments;
mod header_hover;
mod tabs_and_home;
#[cfg(target_os = "macos")]
mod vibrancy;

#[test]
fn notebook_links_resolve_targets_without_a_backlinks_footer() {
    use plinth_preview::note_links::WIKI_TARGET;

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
        .position(|(_, url)| url.strip_prefix(WIKI_TARGET) == Some("薄荷"))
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
    use plinth_preview::note_links::WIKI_TARGET;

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
        .position(|(_, url)| url.strip_prefix(WIKI_TARGET) == Some("薄荷"))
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
    let candidate = app
        .overlays
        .picker
        .hits
        .iter()
        .position(|&i| app.overlays.picker.notebook.as_ref().unwrap().index.notes[i].path == other)
        .unwrap();
    app.overlays.picker.selected = candidate;
    app.accept_notebook_search();
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(other.as_path())
    );
    assert_eq!(std::fs::read_to_string(&tea).unwrap(), "[[薄荷]]");
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn notebook_saves_within_one_second_and_flushes_the_latest_edit_before_switching() {
    use web_time::{Duration, Instant};

    let (mut app, root) = note_app("minc-writing-autosave");
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
    app.open_path(&tea);
    let tea_id = app.editor.active().unwrap().id;
    app.run(Command::Insert("first edit\n".into()));
    let now = Instant::now();
    let deadline = now + Duration::from_secs(1);
    assert_eq!(app.auto_save_tick(now), Some(deadline));
    app.run(Command::Insert("second edit\n".into()));
    assert_eq!(
        app.auto_save_tick(now + Duration::from_millis(700)),
        Some(deadline)
    );
    assert_eq!(app.auto_save_tick(deadline), None);
    app.wait_for_saves();
    assert!(
        std::fs::read_to_string(&tea)
            .unwrap()
            .contains("second edit")
    );
    assert!(!app.editor.active().unwrap().is_dirty());

    app.run(Command::Insert("before switching\n".into()));
    app.open_path(&mint);
    assert!(app.editor.document(tea_id).is_none());
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(mint.as_path())
    );
    assert!(
        std::fs::read_to_string(&tea)
            .unwrap()
            .contains("before switching")
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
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
