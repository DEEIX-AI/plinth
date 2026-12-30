//! 综合快速搜索、写作索引与内联正文预览。

use super::*;

#[test]
fn quick_search_combines_files_settings_commands_and_workspaces_without_crossing_scope() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    use crate::layout::Setting;
    let (mut app, root) = note_app("quick-mixed");
    let other = root.parent().unwrap().join("个人知识库");
    std::fs::create_dir_all(&other).unwrap();
    app.state.recent = vec![root.clone(), other.clone()];
    app.config.remember_recent_files = Some(true);
    app.open_path(&root.join("薄荷.md"));
    app.open_picker();
    assert!(
        !app.overlays
            .picker
            .quick_hits()
            .any(|hit| hit == QuickHit::Location(0)),
        "current workspace default scope must not leak other workspaces"
    );
    app.press_picker_part(PickerPart::SelectScopeAllWorkspaces);
    assert!(
        app.overlays
            .picker
            .quick_hits()
            .any(|hit| hit == QuickHit::Location(0))
    );
    for (text, expected) in [
        ("grzsk", QuickHit::Location(0)),
        ("行距", QuickHit::Setting(Setting::LineHeight)),
        ("dzjms", QuickHit::Setting(Setting::MarkdownTypewriter)),
        ("typewriter", QuickHit::Setting(Setting::MarkdownTypewriter)),
        ("自动存储", QuickHit::Setting(Setting::AutoSave)),
        ("New Window", QuickHit::Command(Action::NewWindow)),
    ] {
        app.overlays.picker.input.set_text(text);
        app.picker_refresh();
        paint(&mut app);
        assert_eq!(
            app.quick_open_selection(),
            Some(expected),
            "{text}: {:?}",
            app.overlays.picker.quick_hits().collect::<Vec<_>>()
        );
        app.press_picker_part(PickerPart::ToggleTitleOnly);
        assert!(app.overlays.picker.hits.is_empty());
        app.press_picker_part(PickerPart::ToggleTitleOnly);
        assert_eq!(app.quick_open_selection(), Some(expected), "{text}");
    }
    app.overlays.picker.input.set_text("自动保存");
    app.picker_refresh();
    assert!(!app.picker_copy_selected_path());
    app.picker_accept();
    assert!(app.settings.open);
    assert_eq!(app.settings.selected, Setting::AutoSave);
    assert!(app.settings.keyboard);
    app.close_settings();
    app.open_picker();
    app.press_picker_part(PickerPart::SelectScopeAllWorkspaces);
    app.overlays.picker.input.set_text("grzsk");
    app.picker_refresh();
    app.picker_accept();
    assert_eq!(app.editor.root(), Some(other.as_path()));
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn quick_search_file_wins_ties_and_commands_run_only_when_selected() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    use crate::layout::Setting;
    let dir = sample_folder("quick-ties");
    let file = dir.join("自动保存.md");
    std::fs::write(&file, "自动保存").unwrap();
    std::fs::write(dir.join("会议纪要.md"), "hello").unwrap();
    for i in 0..28 {
        std::fs::write(dir.join(format!("history-year-july-yes-{i}.md")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    for q in ["hyjy", "huiyijiyao", "会议记要"] {
        app.overlays.picker.input.set_text(q);
        app.picker_refresh();
        let p = &app.overlays.picker;
        assert_eq!(
            p.quick_file(0)
                .and_then(|i| p.index.file(i))
                .map(|f| f.name),
            Some("会议纪要.md"),
            "{q}"
        );
        assert_eq!(app.picker_matched(0), [0, 1, 2, 3]);
    }
    app.overlays.picker.input.set_text("自动保存");
    app.picker_refresh();
    shoot(&mut app, "quick-file-and-setting");
    assert!(matches!(
        app.quick_open_selection(),
        Some(QuickHit::File(_))
    ));
    assert_eq!(
        app.overlays.picker.quick_hit(1),
        Some(QuickHit::Setting(Setting::AutoSave))
    );
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().name(), "自动保存.md");
    app.open_picker();
    app.overlays.picker.input.set_text("New File");
    app.picker_refresh();
    shoot(&mut app, "quick-command");
    assert_eq!(
        app.quick_open_selection(),
        Some(QuickHit::Command(Action::NewFile))
    );
    assert!(app.history.commands.is_empty());
    app.picker_accept();
    assert_eq!(app.history.commands.first(), Some(&Action::NewFile));
    assert!(!app.overlays.picker.open);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quick_search_prefers_body_phrases_and_highlights_late_matches_over_directory_hits() {
    let root = sample_folder("quick-body-ranking");
    std::fs::create_dir_all(root.join("nebula")).unwrap();
    std::fs::write(root.join("a.md"), "nebula followed by comet").unwrap();
    std::fs::write(
        root.join("b.md"),
        format!("{}Nebula comet", "记录".repeat(2000)),
    )
    .unwrap();
    std::fs::write(root.join("nebula/other.md"), "no match").unwrap();
    std::fs::write(root.join("nebula/text.md"), "Nebula").unwrap();
    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    let root = app.editor.root().unwrap().to_path_buf();
    let index = crate::app::workspace::note_search::index_notes(&root, &[]);
    app.overlays.picker.notebook_cache.index = Some(std::sync::Arc::new(index));
    app.overlays.picker.input.set_text("nebula comet");
    app.picker_refresh();
    let p = &app.overlays.picker;
    let idx = p.quick_file(0).unwrap();
    assert_eq!(p.index.file(idx).unwrap().name, "b.md");
    let snippet = p.quick_snippet(0).unwrap();
    assert!(app.picker_matched(0).is_empty());
    assert!(snippet.text.contains("Nebula comet"));
    assert!(
        p.quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("Nebula comet")
    );
    assert_eq!(snippet.marks.len(), 11);
    assert_eq!(p.quick_hits().len(), 2);
    app.overlays.picker.input.set_text("nebula");
    app.picker_refresh();
    shoot(&mut app, "quick-body-and-path");
    let p = &app.overlays.picker;
    assert_eq!(p.quick_hits().len(), 4);
    assert_eq!(
        p.index.file(p.quick_file(3).unwrap()).unwrap().name,
        "other.md"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn quick_search_keeps_writes_in_the_palette_and_names_ahead_of_commands() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    let dir = sample_folder("quick-safe-actions");
    for name in ["Saved Notes.md", "New File Ideas.md"] {
        std::fs::write(dir.join(name), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    for (q, expected) in [
        ("save", "Saved Notes.md"),
        ("New File", "New File Ideas.md"),
    ] {
        app.overlays.picker.input.set_text(q);
        app.picker_refresh();
        let p = &app.overlays.picker;
        assert_eq!(
            p.index.file(p.quick_file(0).unwrap()).unwrap().name,
            expected
        );
        assert!(
            !p.quick_hits()
                .any(|hit| hit == QuickHit::Command(Action::Save))
        );
    }
    let pos = app
        .overlays
        .picker
        .quick_hits()
        .position(|hit| hit == QuickHit::Command(Action::NewFile))
        .unwrap();
    app.overlays.picker.selected = pos;
    app.picker_accept_in_new_tab();
    assert!(app.overlays.picker.open);
    assert!(app.history.commands.is_empty());
    app.overlays.picker.input.set_text(">save");
    app.picker_refresh();
    assert_eq!(
        crate::app::palette()[app.overlays.picker.hits[0]],
        Action::Save
    );
}

#[test]
fn quick_search_promotes_recent_files_before_truncating_equal_matches() {
    let dir = sample_folder("quick-recent-cutoff");
    for n in 0..=plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(dir.join(format!("{n:03}-项目计划.md")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    let last = app.editor.root().unwrap().join(format!(
        "{:03}-项目计划.md",
        plinth_editor::PICKER_MAX_RESULTS
    ));
    app.open_path(&last);
    app.config.remember_recent_files = Some(true);
    app.open_picker();
    app.overlays.picker.input.set_text("xmjh");
    app.picker_refresh();
    let p = &app.overlays.picker;
    assert_eq!(p.index.absolute(p.quick_file(0).unwrap()), Some(last));
}

#[test]
fn quick_search_recent_rows_keep_their_target_and_clear_marks_on_refresh() {
    let root = sample_folder("quick-recent-rows");
    for name in ["会议纪要.md", "Plinth.md", "未打开.md"] {
        std::fs::write(root.join(name), "first\nsecond\n").unwrap();
    }
    let mut app = app_with(&root, false);
    app.open_path(&root.join("会议纪要.md"));
    app.open_path(&root.join("Plinth.md"));
    app.open_recent_files();
    let first_file = |app: &App| {
        let p = &app.overlays.picker;
        let i = p.quick_file(0)?;
        Some(p.index.file(i)?.name.to_owned())
    };
    assert_eq!(first_file(&app).as_deref(), Some("Plinth.md"));
    app.overlays.picker.input.set_text("hyjy");
    app.picker_refresh();
    assert_eq!(first_file(&app).as_deref(), Some("会议纪要.md"));
    assert_eq!(app.picker_matched(0), [0, 1, 2, 3]);
    app.overlays.picker.input.set_text("");
    app.picker_refresh();
    assert_eq!(first_file(&app).as_deref(), Some("Plinth.md"));
    assert!(app.picker_matched(0).is_empty());
    app.overlays.picker.input.set_text("未打开:2");
    app.picker_refresh();
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.goto.is_none());
    app.close_picker();
    app.open_picker();
    app.overlays.picker.input.set_text("未打开:2");
    app.picker_refresh();
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "未打开.md");
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 0));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn writing_search_merges_translated_headings_and_keeps_assets_in_their_own_section() {
    use crate::app::PickerPart;
    use crate::app::workspace::picker::{SearchGroup, picker_parts};
    let root = sample_folder("inline-search").join("Garden");
    let assets = root.join("Tahoe.asset");
    std::fs::create_dir_all(&assets).unwrap();
    for n in 0..30 {
        std::fs::write(assets.join(format!("icon-{n}.svg")), "<svg/>").unwrap();
    }
    let name = "It's hard to justify Tahoe icons.md";
    std::fs::write(
        root.join(name),
        "# Tahoe 的图标令人难评\n菜单图标的设计。\n[Menu icons](hidden-url)\n",
    )
    .unwrap();
    std::fs::write(root.join("Icon notes.md"), "A visual guide.").unwrap();
    std::fs::write(root.join("Reading.md"), "A paragraph about icons.").unwrap();
    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    let root = app.editor.root().unwrap().to_owned();
    let index = crate::app::workspace::note_search::index_notes(&root, &[]);
    app.overlays.picker.notebook_cache.index = Some(std::sync::Arc::new(index));
    app.overlays.picker.input.set_text("icon");
    app.picker_refresh();
    paint(&mut app);
    let p = &app.overlays.picker;
    assert_eq!(p.index.file(p.quick_file(0).unwrap()).unwrap().name, name);
    assert!(p.quick_snippet(0).unwrap().text.contains("图标"));
    assert!(!app.picker_matched(0).is_empty());
    let group = p
        .sections
        .iter()
        .find(|s| s.group == SearchGroup::Attachments)
        .unwrap();
    assert!(group.more);
    assert_eq!(group.row, 3);
    let parts = picker_parts(&app, app.layout.picker);
    let first = parts.row(group.row, 0.0);
    assert_eq!(parts.row_at(first.y - 1.0, 0.0), None);
    assert_eq!(parts.row_at(first.y + 1.0, 0.0), Some(group.row));
    let button = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleQuickPreview)
        .unwrap();
    press(&mut app, button);
    let expanded = picker_parts(&app, app.layout.picker);
    let preview = expanded.preview.unwrap();
    assert!(preview.bottom() <= expanded.footer.y);
    assert!(expanded.list.intersect(preview).w <= 0.0 || expanded.list.bottom() <= preview.y);
    paint(&mut app);
    press(&mut app, preview);
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.selected, 0);
    let article = app.overlays.picker.quick_detail(0).unwrap();
    assert_eq!(article.title.text, "Tahoe 的图标令人难评");
    assert!(article.body.text.contains("Menu icons"));
    assert!(!article.body.text.contains("hidden-url"));
    assert_eq!(article.body.marks.len(), 4);
    app.picker_move(true);
    let picker = &app.overlays.picker;
    assert_eq!(
        picker.quick_detail(picker.selected).unwrap().title.text,
        "Icon notes"
    );
    app.press_picker_part(PickerPart::ToggleQuickPreview);
    assert_eq!(picker_parts(&app, app.layout.picker).list.h, parts.list.h);
    app.press_picker_part(PickerPart::SearchType(Some(SearchGroup::Attachments)));
    assert_eq!(app.overlays.picker.quick_hits().len(), 30);
    app.overlays.picker.search_field = SearchField::Body;
    app.picker_refresh();
    assert_eq!(app.overlays.picker.quick_hits().len(), 2);
    app.overlays.picker.input.set_text("图标");
    app.picker_refresh();
    assert_eq!(
        app.overlays.picker.quick_heading(0).unwrap().text,
        "Tahoe 的图标令人难评"
    );
    app.overlays.picker.input.set_text("hidden-url");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());
}

#[test]
fn body_results_jump_to_visible_markdown_in_both_open_modes() {
    let root = sample_folder("quick-search-passage");
    let source = "# Report\n\n![](needle.png)\n\nA **needle** in a paragraph.\n";
    std::fs::write(root.join("Report.md"), source).unwrap();
    std::fs::write(
        root.join("Long.md"),
        format!("needle {}", "abc ".repeat(300)),
    )
    .unwrap();
    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    let root = app.editor.root().unwrap().to_owned();
    for new_tab in [false, true] {
        app.open_picker();
        let index = crate::app::workspace::note_search::index_notes(&root, &[]);
        app.overlays.picker.notebook_cache.index = Some(std::sync::Arc::new(index));
        app.overlays.picker.input.set_text("needle");
        app.overlays.picker.search_field = SearchField::Body;
        app.picker_refresh();
        let p = &app.overlays.picker;
        assert!(!app.state.quick_search_preview);
        assert_eq!(
            p.index.file(p.quick_file(0).unwrap()).unwrap().name,
            "Report.md"
        );
        if new_tab {
            app.picker_accept_in_new_tab();
        } else {
            app.picker_accept();
        }
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().line_of(doc.selection.head), 4);
        app.go_to(0, 0, 0);
    }
}

#[test]
fn notebook_index_reuses_unchanged_notes_and_removes_deleted_paths() {
    let root = sample_folder("quick-incremental");
    for file in ["kept.md", "change.md", "before.md"] {
        std::fs::write(root.join(file), "old content").unwrap();
    }
    let mut app = ranked_garden(&root);
    let root = app.editor.root().unwrap().to_path_buf();
    first_file(&mut app, "old content");
    let original = app.overlays.picker.notebook_cache.index.clone().unwrap();
    let kept = || root.join("kept.md");
    let changed = root.join("change.md");
    let old = root.join("before.md");
    let next = root.join("after.md");
    std::fs::rename(&old, &next).unwrap();
    std::fs::write(&changed, "new content").unwrap();
    app.notebook_search_changed(false, &[changed.clone(), old.clone(), next.clone()]);
    let current = app.overlays.picker.notebook_cache.index.as_ref().unwrap();
    assert!(current.notes.iter().any(|n| n.path == next));
    assert!(!current.notes.iter().any(|n| n.path == old));
    assert_eq!(
        current
            .notes
            .iter()
            .find(|n| n.path == changed)
            .unwrap()
            .preview,
        "new content"
    );
    let before = original.notes.iter().find(|n| n.path == kept()).unwrap();
    let after = current.notes.iter().find(|n| n.path == kept()).unwrap();
    assert!(std::ptr::eq(
        before.preview.as_ptr(),
        after.preview.as_ptr()
    ));
    assert_eq!(first_file(&mut app, "new content"), Some("change.md"));
}

#[test]
fn quick_search_only_indexes_notes_for_content_queries() {
    use crate::app::workspace::picker::SearchGroup;
    let root = sample_folder("quick-lazy");
    std::fs::write(root.join("Garden.md"), "# 音乐笔记\n独特段落").unwrap();
    let mut app = ranked_garden(&root);
    for query in ["", ">find", "@symbol", ":42", "Garden:2"] {
        first_file(&mut app, query);
        assert!(
            app.overlays.picker.notebook_cache.index.is_none(),
            "{query}"
        );
    }
    app.overlays.picker.search_field = SearchField::Name;
    assert_eq!(first_file(&mut app, "Garden"), Some("Garden.md"));
    assert!(app.overlays.picker.notebook_cache.index.is_none());
    app.overlays.picker.search_field = SearchField::All;
    app.overlays.picker.search_type = Some(SearchGroup::Attachments);
    first_file(&mut app, "Garden");
    assert!(app.overlays.picker.notebook_cache.index.is_none());
    app.overlays.picker.search_type = None;
    assert_eq!(first_file(&mut app, "独特段落"), Some("Garden.md"));
}

#[test]
fn quick_search_combines_aliases_and_translated_names_with_body_terms() {
    let root = sample_folder("quick-aliases").join("Garden");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("Tahoe icons.md"),
        format!(
            "---\naliases: [苹果菜单设计, Orchard]\n---\n# Tahoe 的图标令人难评\n{}\n工具栏布局",
            "正文".repeat(500)
        ),
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    for query in [
        "苹果菜单设计",
        "tb",
        "Orchrad",
        "Orchard 图标",
        "pgcdsj 工具栏布局",
        "Tahoe 工具栏布局",
    ] {
        assert_eq!(
            first_file(&mut app, query),
            Some("Tahoe icons.md"),
            "{query}"
        );
        let p = &app.overlays.picker;
        if query.ends_with("工具栏布局") {
            assert!(
                p.quick_snippet(0).unwrap().text.contains("工具栏布局"),
                "{query}"
            );
            assert!(
                p.quick_detail(0).unwrap().body.text.contains("工具栏布局"),
                "{query}"
            );
        }
        assert_eq!(
            (0..p.hits.len()).filter_map(|i| p.quick_file(i)).count(),
            1,
            "{query}"
        );
    }
    assert_eq!(
        first_file(&mut app, "Tahoe 工具栏布局"),
        Some("Tahoe icons.md")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 5);
    app.open_picker();
    app.overlays.picker.search_field = SearchField::Name;
    assert_eq!(first_file(&mut app, "苹果菜单设计"), None);
    assert_eq!(first_file(&mut app, "图标"), None);
    app.overlays.picker.search_field = SearchField::Body;
    assert_eq!(first_file(&mut app, "苹果菜单设计"), None);
    assert_eq!(first_file(&mut app, "图标"), Some("Tahoe icons.md"));
}

#[test]
fn dotted_names_and_versions_keep_document_matches() {
    let root = sample_folder("quick-dotted");
    std::fs::write(
        root.join("Pine.md"),
        "---\naliases: [Vue.js]\n---\n版本号为 v1.2\n",
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    for query in ["Pine v1.2", "Vue.js"] {
        assert_eq!(first_file(&mut app, query), Some("Pine.md"), "{query}");
    }
}

#[test]
fn quick_search_keeps_the_snapshot_for_attachment_updates() {
    let root = sample_folder("quick-assets-only");
    std::fs::write(root.join("article.md"), "# Article\nneedle").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "needle"), Some("article.md"));
    let idx = app.overlays.picker.notebook_cache.index.clone().unwrap();
    let path = app.editor.root().unwrap().join("asset.png");
    std::fs::write(&path, "image").unwrap();
    app.notebook_search_changed(false, &[path]);
    assert!(std::sync::Arc::ptr_eq(
        &idx,
        app.overlays.picker.notebook_cache.index.as_ref().unwrap()
    ));
    let folder = app.editor.root().unwrap().join("imported.jpg");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("inside.md"), "imported").unwrap();
    app.notebook_search_changed(false, std::slice::from_ref(&folder));
    assert!(
        app.overlays
            .picker
            .notebook_cache
            .index
            .as_ref()
            .unwrap()
            .notes
            .iter()
            .any(|n| n.path == folder.join("inside.md"))
    );
}

#[test]
fn repeated_paragraph_opens_the_previewed_chapter_in_both_modes() {
    let root = sample_folder("quick-repeated-chapters");
    let source = format!(
        "# 指南\n\n第一章 工具栏布局\n\n{}第二章 工具栏布局\n\n视觉规范\n",
        "无关的段落。\n\n".repeat(200)
    );
    let expected = source
        .lines()
        .position(|line| line.contains("第二章"))
        .unwrap();
    std::fs::write(root.join("guide.md"), source).unwrap();
    for new_tab in [false, true] {
        let mut app = ranked_garden(&root);
        app.overlays.picker.search_field = SearchField::Body;
        assert_eq!(
            first_file(&mut app, "工具栏布局 视觉规范"),
            Some("guide.md")
        );
        assert!(
            app.overlays
                .picker
                .quick_snippet(0)
                .unwrap()
                .text
                .contains("第二章")
        );
        if new_tab {
            app.picker_accept_in_new_tab();
        } else {
            app.picker_accept();
        }
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().line_of(doc.selection.head), expected);
    }
}

#[test]
fn inline_article_keeps_the_actual_match_when_the_filename_also_matches() {
    let root = sample_folder("inline-translated-hit");
    let file = "Tahoe icons.md";
    let source = format!(
        "# Tahoe 的图标令人难评\n\n{}\n\n作者写道 a confusing icon 出现在这里。",
        "早期的引言".repeat(230)
    );
    std::fs::write(root.join(file), source).unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some(file));
    let p = &app.overlays.picker;
    let snippet = p.quick_snippet(0).unwrap();
    assert!(snippet.text.contains("confusing icon"), "{}", snippet.text);
    assert_eq!(snippet.marks.len(), 4);
    assert!(
        p.quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("confusing icon")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 4);
}

#[test]
fn inline_article_variants_keep_original_text_marks_and_source_line() {
    let root = sample_folder("inline-variants");
    std::fs::write(
        root.join("guide.md"),
        format!(
            "# 设计\n\n{}\n\n这里有 ＩＣＯＮ 和 It’s a test。\n\n结尾 plain icon and it's over.",
            "Ｔｅｓｔ".repeat(200)
        ),
    )
    .unwrap();
    for (text, original, line) in [
        ("icon", "ＩＣＯＮ", 4),
        ("ＩｃＯＮ", "ＩＣＯＮ", 4),
        ("it's", "It’s", 4),
        ("it’s", "It’s", 4),
        ("ＰＬＡＩＮ", "plain", 6),
        ("it’s over", "it's over", 6),
    ] {
        let mut app = ranked_garden(&root);
        app.overlays.picker.search_field = SearchField::Body;
        assert_eq!(first_file(&mut app, text), Some("guide.md"), "{text}");
        let p = &app.overlays.picker;
        let snippet = p.quick_snippet(0).unwrap();
        assert!(snippet.text.contains(original), "{text} {:?}", snippet.text);
        let highlighted: String = snippet
            .marks
            .iter()
            .map(|&i| snippet.text.chars().nth(i).unwrap())
            .collect();
        assert_eq!(highlighted, original.replace(' ', ""));
        assert!(p.quick_detail(0).unwrap().body.text.contains(original));
        app.picker_accept_in_new_tab();
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().line_of(doc.selection.head), line, "{text}");
    }
}

#[test]
fn quick_search_preview_survives_reopening_and_can_be_disabled() {
    use crate::app::PickerPart;
    use crate::app::workspace::picker::picker_parts;
    let root = sample_folder("quick-preview-reopen");
    std::fs::write(root.join("note.md"), "# Notes\nA passage about icons.").unwrap();
    let mut app = ranked_garden(&root);
    for enabled in [true, false] {
        assert_eq!(first_file(&mut app, "icon"), Some("note.md"));
        paint(&mut app);
        app.press_picker_part(PickerPart::ToggleQuickPreview);
        app.close_picker();
        app.open_picker();
        assert_eq!(first_file(&mut app, "icon"), Some("note.md"));
        paint(&mut app);
        assert_eq!(
            picker_parts(&app, app.picker_rect()).preview.is_some(),
            enabled
        );
    }
}

#[test]
fn quick_search_empty_badge_keeps_the_icon_legible_in_light_and_dark() {
    use crate::app::workspace::picker::picker_parts;
    use plinth_render::Color;

    let root = sample_folder("quick-empty-badge");
    for dark in [false, true] {
        let mut app = app_with(&root, dark);
        app.panels.sidebar.legacy_chrome = false;
        app.config.ui_animations = Some(false);
        app.state.quick_search_preview = false;
        app.open_picker();
        app.overlays.picker.search_field = SearchField::Name;
        app.overlays.picker.input.set_text("arm64");
        app.picker_refresh();
        assert!(app.overlays.picker.hits.is_empty());
        shoot(
            &mut app,
            if dark {
                "quick-empty-dark"
            } else {
                "quick-empty-light"
            },
        );

        // Sample inside the 44px badge, to the left of the 20px search glyph.
        let list = picker_parts(&app, app.picker_rect()).list;
        let x = list.x + list.w * 0.5 - 16.0;
        let y = list.y + list.h * 0.42 - 27.0;
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let pixel =
            image.pixels[(y * SCALE) as usize * image.width as usize + (x * SCALE) as usize];
        let fill = Color::hex(pixel);
        assert!(fill.contrast(app.palette.popup_bg) > 1.05, "missing badge");
        assert!(
            fill.contrast(app.palette.text_muted) >= 3.0,
            "dark={dark}, badge={pixel:08x}"
        );
    }
}

fn old_search_file(path: &std::path::Path, content: &str) {
    use std::time::{Duration, SystemTime};
    std::fs::write(path, content).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(40 * 86400))
        .unwrap();
}

#[test]
fn quick_modified_filters_before_limiting_attachment_results() {
    use crate::app::workspace::picker::{ModifiedFilter, SearchGroup};
    let root = empty_folder("quick-modified-limit");
    for i in 0..plinth_editor::PICKER_MAX_RESULTS {
        old_search_file(&root.join(format!("report-{i:04}.pdf")), "");
    }
    std::fs::write(root.join("report-last.pdf"), b"").unwrap();
    let mut app = ranked_garden(&root);
    let picker = &mut app.overlays.picker;
    picker.search_field = SearchField::Name;
    picker.search_type = Some(SearchGroup::Attachments);
    picker.input.set_text("report");
    app.picker_refresh();
    assert_eq!(
        app.overlays.picker.hits.len(),
        plinth_editor::PICKER_MAX_RESULTS
    );
    app.overlays.picker.modified_filter = Some(ModifiedFilter::Days7);
    assert_eq!(first_file(&mut app, "report"), Some("report-last.pdf"));
    assert_eq!(app.overlays.picker.hits.len(), 1);
}

#[test]
fn quick_modified_rechecks_reused_indices_after_a_rebuild() {
    use crate::app::workspace::picker::ModifiedFilter;
    use std::time::{Duration, Instant};
    let root = empty_folder("quick-modified-rebuild");
    old_search_file(&root.join("bravo.md"), "");
    let mut app = ranked_garden(&root);
    let picker = &mut app.overlays.picker;
    picker.search_field = SearchField::Name;
    picker.modified_filter = Some(ModifiedFilter::Days7);
    app.picker_refresh();
    assert_eq!(app.overlays.picker.index.file(0).unwrap().name, "bravo.md");
    assert!(app.overlays.picker.hits.is_empty());
    std::fs::write(root.join("alpha.md"), b"").unwrap();
    app.overlays.picker.index.refresh();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.overlays.picker.index.is_ready() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
        app.picker_indexed();
    }
    let picker = &app.overlays.picker;
    assert_eq!(picker.index.file(0).unwrap().name, "alpha.md");
    assert_eq!(picker.hits.len(), 1);
    assert_eq!(picker.quick_file(0), Some(0));
}

#[test]
fn quick_modified_applies_to_headings_aliases_and_body() {
    use crate::app::workspace::picker::ModifiedFilter;
    let root = empty_folder("quick-modified-notes");
    let content = "---\naliases: [Orchard]\n---\n# Meadow\nWaterfall";
    old_search_file(&root.join("old.md"), content);
    std::fs::write(root.join("new.md"), content).unwrap();
    let mut app = ranked_garden(&root);
    app.overlays.picker.modified_filter = Some(ModifiedFilter::Days7);
    for query in ["Orchard", "Meadow", "Waterfall"] {
        assert_eq!(first_file(&mut app, query), Some("new.md"), "{query}");
        assert_eq!(app.overlays.picker.hits.len(), 1, "{query}");
    }
}

#[test]
fn quick_modified_updates_open_results_when_a_file_changes_in_place() {
    use crate::app::workspace::picker::ModifiedFilter;
    let root = empty_folder("quick-modified-in-place");
    let path = root.join("report.pdf");
    old_search_file(&path, "old");
    let mut app = ranked_garden(&root);
    app.overlays.picker.search_field = SearchField::Name;
    app.overlays.picker.modified_filter = Some(ModifiedFilter::Days7);
    assert_eq!(first_file(&mut app, "report"), None);
    let files = app.overlays.picker.index.search_snapshot();
    let path = files.absolute(0).unwrap();
    std::fs::write(&path, "updated").unwrap();
    app.apply_changes(plinth_editor::Changes {
        paths: vec![path.clone()],
        rescan: false,
    });
    assert_eq!(app.overlays.picker.quick_file(0), Some(0));
    assert_eq!(first_file(&mut app, "repo"), Some("report.pdf"));

    old_search_file(&path, "restored");
    app.picker_touched(vec![path]);
    assert!(app.overlays.picker.hits.is_empty());
    assert!(app.overlays.picker.index.same_search_snapshot(&files));
}

#[test]
fn quick_modified_rechecks_saved_notes_without_a_file_table_rebuild() {
    use crate::app::workspace::picker::ModifiedFilter;
    let root = empty_folder("quick-modified-saved-note");
    old_search_file(&root.join("note.md"), "# Meadow\nWaterfall");
    let mut app = ranked_garden(&root);
    app.overlays.picker.modified_filter = Some(ModifiedFilter::Days7);
    assert_eq!(first_file(&mut app, "Waterfall"), None);
    let path = app.overlays.picker.index.absolute(0).unwrap();
    std::fs::write(&path, "# River\nWaterfall").unwrap();
    app.notebook_search_changed(false, &[path]);
    assert_eq!(app.overlays.picker.quick_file(0), Some(0));
    assert_eq!(first_file(&mut app, "River"), Some("note.md"));
    assert_eq!(first_file(&mut app, "Meadow"), None);
}
