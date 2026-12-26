//! 搜索排序、权重、拼音与截断规则。

use super::*;

#[test]
fn ranked_garden_recovers_dual_matches_past_the_name_cutoff() {
    let root = sample_folder("quick-deep-merge");
    for n in 0..=plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(root.join(format!("Icon-{n}.md")), "unrelated").unwrap();
    }
    let target = "It's hard to justify Tahoe icons.md";
    std::fs::write(
        root.join(target),
        "# Tahoe 的图标令人难评\nMenu icons and toolbar icons.",
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    app.state.quick_search_preview = true;
    assert_eq!(first_file(&mut app, "icon"), Some(target));
    assert_eq!(app.overlays.picker.selected, 0);
    assert!(!app.picker_matched(0).is_empty());
}

#[test]
fn ranked_garden_scores_density_and_multiword_proximity() {
    let root = sample_folder("quick-density");
    std::fs::write(root.join("Icon A.md"), "icon xxxxxx xxxxxx xxxxxx").unwrap();
    std::fs::write(root.join("Icon B.md"), "icon icon icon icon icon").unwrap();
    std::fs::write(
        root.join("far.md"),
        format!("alpha {} beta", "words ".repeat(150)),
    )
    .unwrap();
    std::fs::write(root.join("near.md"), "A short passage with alpha and beta").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some("Icon B.md"));
    assert_eq!(first_file(&mut app, "alpha beta"), Some("near.md"));
}

#[test]
fn ranked_garden_body_respects_literals_and_scope() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-literal");
    std::fs::create_dir_all(root.join("in")).unwrap();
    for path in ["outside.md", "in/reading.md"] {
        std::fs::write(
            root.join(path),
            "Meeting 12:30 and C# with @someone, a > b.",
        )
        .unwrap();
    }
    let mut app = ranked_garden(&root);
    app.overlays.picker.search_scope =
        crate::app::workspace::picker::SearchScope::Folder("in".into());
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    for q in ["12:30", "C#", "@someone", "> b", ":30"] {
        assert_eq!(first_file(&mut app, q), Some("reading.md"), "{q}");
        assert_eq!(app.overlays.picker.quick_hits().len(), 1);
    }
}

#[test]
fn ranked_garden_prioritizes_explicit_paths_and_surfaces_exact_actions() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    let root = sample_folder("quick-intent");
    std::fs::create_dir_all(root.join("品牌素材")).unwrap();
    std::fs::write(root.join("品牌素材/icon.svg"), "<svg/>").unwrap();
    for i in 0..32 {
        std::fs::write(
            root.join(format!("doc{i}.md")),
            "品牌素材/icon.svg 自动保存 New Window",
        )
        .unwrap();
    }
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "品牌素材/icon.svg"), Some("icon.svg"));
    for (text, expected) in [
        ("自动保存", QuickHit::Setting(Setting::AutoSave)),
        ("New Window", QuickHit::Command(Action::NewWindow)),
    ] {
        first_file(&mut app, text);
        assert!(
            app.overlays
                .picker
                .quick_hits()
                .take(5)
                .any(|h| h == expected),
            "{text}"
        );
    }
}

#[test]
fn broad_queries_keep_late_winners_and_their_passages() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-broad");
    let filler = "正文".repeat(200);
    for i in 0..=plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(
            root.join(format!("note-{i:03}.md")),
            format!("{filler} needle"),
        )
        .unwrap();
    }
    std::fs::write(
        root.join("winner.md"),
        format!("# Needle\n\n{filler} needle needle"),
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    assert_eq!(first_file(&mut app, "needle"), Some("winner.md"));
    let p = &app.overlays.picker;
    assert!(p.quick_detail(0).is_some());
    assert!(p.quick_snippet(1).unwrap().text.contains("needle"));
}

#[test]
fn short_queries_and_terms_split_across_name_and_body_work_on_cold_articles() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-cold-terms");
    std::fs::write(
        root.join("Tahoe.md"),
        format!("{} 菜单 Icon", "正文".repeat(2000)),
    )
    .unwrap();
    std::fs::write(root.join("other.md"), "无关内容").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "tahoe 菜单"), Some("Tahoe.md"));
    assert!(
        app.overlays
            .picker
            .quick_snippet(0)
            .unwrap()
            .text
            .contains("菜单")
    );
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    assert_eq!(first_file(&mut app, "tahoe 菜单"), None);
    assert_eq!(first_file(&mut app, "ic"), Some("Tahoe.md"));
    assert!(
        app.overlays
            .picker
            .quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("Icon")
    );
    assert_eq!(first_file(&mut app, "菜单 zz"), None);
}

#[test]
fn quick_search_can_preview_and_open_text_past_the_old_prefix() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-long-note");
    let mut source = "普通正文 segment.\n".repeat(32_000);
    source.push_str("A **distant** lantern at the end.\n");
    std::fs::write(root.join("long.md"), source).unwrap();
    let mut app = ranked_garden(&root);
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    assert_eq!(first_file(&mut app, "distant lantern"), Some("long.md"));
    let p = &app.overlays.picker;
    assert!(p.quick_snippet(0).unwrap().text.contains("distant lantern"));
    assert!(
        p.quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("distant lantern")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 32_000);
}

#[test]
fn quick_search_ranks_remembered_names_before_infixes_in_the_dialog() {
    let root = sample_folder("quick-remembered");
    let target = "It's hard to justify Tahoe icons.md";
    for name in [target, "Apple Silicon.md", "Lexicon.md", "Wi-Fi 设置.md"] {
        std::fs::write(root.join(name), "").unwrap();
    }
    let mut app = ranked_garden(&root);
    for query in ["icon", "ico", "ＩＣＯ", "It’s hard"] {
        assert_eq!(first_file(&mut app, query), Some(target), "{query}");
    }
    assert_eq!(first_file(&mut app, "wifi"), Some("Wi-Fi 设置.md"));
}

#[test]
fn quick_search_preview_keeps_rows_visible_beside_the_detail_on_wide_cards() {
    use crate::app::workspace::picker::picker_parts;
    let root = sample_folder("quick-side-preview");
    std::fs::write(root.join("notes.md"), "# Notes\nA passage about icons.").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some("notes.md"));
    let wide = plinth_render::Rect::new(10.0, 20.0, 900.0, 460.0);
    let compact = plinth_render::Rect::new(10.0, 20.0, 540.0, 460.0);
    let rows = picker_parts(&app, wide).list;
    app.state.quick_search_preview = true;
    let parts = picker_parts(&app, wide);
    let detail = parts.preview.unwrap();
    assert_eq!(parts.list.h, rows.h);
    assert_eq!(detail.x, parts.list.right());
    assert_eq!(detail.right(), wide.right());
    assert!(detail.w >= 320.0 && parts.list.w >= 340.0);
    assert!(detail.bottom() <= parts.footer.y);
    let small = picker_parts(&app, compact);
    assert_eq!(small.list.w, compact.w);
    assert!(small.list.bottom() <= small.preview.unwrap().y);
}

#[test]
fn mixed_search_prepares_only_displayable_excerpts_and_keeps_the_last_winner() {
    let root = sample_folder("quick-bounded-excerpts");
    std::fs::create_dir(root.join("late")).unwrap();
    let intro = "ordinary ".repeat(160);
    for i in 0..250 {
        std::fs::write(root.join(format!("{i:03}.md")), format!("{intro} needle")).unwrap();
    }
    std::fs::write(
        root.join("late/winner.md"),
        format!("# Needle\n{intro} needle needle"),
    )
    .unwrap();
    std::fs::write(root.join("needle.svg"), "<svg/>").unwrap();
    let mut app = ranked_garden(&root);
    use crate::app::workspace::note_search::SearchNote;
    app.ensure_notebook_search_cache();
    SearchNote::take_window_count();
    assert_eq!(first_file(&mut app, "needle"), Some("winner.md"));
    let made = SearchNote::take_window_count();
    assert!(made <= 9, "made {made} excerpts for four rows");
    let picker = &app.overlays.picker;
    assert!(picker.sections[0].more);
    assert!(picker.quick_detail(0).is_some());
    assert!(picker.quick_snippet(1).unwrap().text.contains("needle"));
    app.press_picker_part(crate::app::PickerPart::SearchType(Some(
        crate::app::workspace::picker::SearchGroup::Documents,
    )));
    assert_eq!(
        app.overlays.picker.quick_hits().len(),
        plinth_editor::PICKER_MAX_RESULTS
    );
}

#[test]
fn quick_search_word_starts_survive_heading_and_body_ranking() {
    let root = sample_folder("quick-word-start");
    let target = "It's hard to justify Tahoe icons.md";
    std::fs::write(
        root.join(target),
        "# Tahoe 的图标令人难评\nMenu icons and toolbar icons.",
    )
    .unwrap();
    for name in ["Apple Silicon", "Lexicon", "Emoticons"] {
        std::fs::write(root.join(format!("{name}.md")), format!("# {name}\n{name}")).unwrap();
    }
    let mut app = ranked_garden(&root);
    for field in [SearchField::All, SearchField::Body] {
        app.overlays.picker.search_field = field;
        for query in ["icon", "ico", "ＩＣＯ"] {
            assert_eq!(first_file(&mut app, query), Some(target), "{query}");
        }
        assert_eq!(first_file(&mut app, "Lexicon"), Some("Lexicon.md"));
    }
}

#[test]
fn latin_word_preview_and_jump_prefer_the_same_occurrence() {
    let root = sample_folder("quick-word-position");
    std::fs::write(
        root.join("notes.md"),
        format!(
            "# Lexicon\n\n{}{}\n\nAn icon on the menu.",
            "Lexicon ".repeat(15),
            "filler ".repeat(300)
        ),
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some("notes.md"));
    let picker = &app.overlays.picker;
    assert!(picker.quick_snippet(0).unwrap().text.contains("An icon"));
    assert!(
        picker
            .quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("An icon")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 4);
}

#[test]
fn quick_cutoff_retains_recent_file_and_heading_before_shorter_pinyin_hits() {
    let root = sample_folder("quick-cutoff-recent");
    let file = "A longer title 图标设计.md";
    let heading = "迟到的文章.md";
    std::fs::write(root.join(file), "unrelated").unwrap();
    std::fs::write(root.join(heading), "# Tahoe 的图标令人难评").unwrap();
    // Exercise the intermediate trim as well as the final 200-name cutoff.
    for i in 0..2 * plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(root.join(format!("图标{i}.md")), format!("# 图标 {i}")).unwrap();
    }
    let mut app = ranked_garden(&root);
    let root = app.editor.root().unwrap();
    app.state.recent_files = vec![root.join(heading), root.join(file)];
    app.config.remember_recent_files = Some(true);
    assert_eq!(first_file(&mut app, "tubiao"), Some(heading));
    let p = &app.overlays.picker;
    assert_eq!(p.index.file(p.quick_file(1).unwrap()).unwrap().name, file);
}

#[test]
fn folded_terms_require_the_same_words_across_name_and_body() {
    let root = sample_folder("quick-folded-terms");
    std::fs::write(root.join("icon.md"), "icon").unwrap();
    std::fs::write(root.join("Icon guide.md"), "toolbar").unwrap();
    let mut app = ranked_garden(&root);
    for query in [
        "icon toolbar",
        "ＩＣＯＮ icon toolbar",
        "icon ＩＣＯＮ toolbar",
    ] {
        assert_eq!(first_file(&mut app, query), Some("Icon guide.md"));
        let p = &app.overlays.picker;
        assert_eq!(
            (0..p.quick_hits().len())
                .filter_map(|i| p.quick_file(i))
                .count(),
            1,
            "{query}"
        );
        assert!(p.quick_snippet(0).unwrap().text.contains("toolbar"));
    }
}

#[test]
fn quick_search_uses_recent_files_to_break_pinyin_ties_only() {
    let root = sample_folder("quick-recent-pinyin");
    let target = "A much longer article.md";
    std::fs::write(root.join(target), "# Tahoe 的图标令人难评\n菜单设计").unwrap();
    for i in 0..6 {
        std::fs::write(root.join(format!("图标{i}.md")), "unrelated").unwrap();
    }
    std::fs::write(root.join("图标.svg"), "<svg/>").unwrap();
    let mut app = ranked_garden(&root);
    let article = app.editor.root().unwrap().join(target);
    app.state.recent_files = vec![article];
    app.config.remember_recent_files = Some(true);
    assert_eq!(first_file(&mut app, "tubiao"), Some(target));
    assert_eq!(first_file(&mut app, "图标1"), Some("图标1.md"));
    assert_eq!(first_file(&mut app, "图标.svg"), Some("图标.svg"));
    app.config.remember_recent_files = Some(false);
    assert_ne!(first_file(&mut app, "tubiao"), Some(target));
}

#[test]
fn mixed_search_makes_room_for_a_fourth_document_and_an_attachment() {
    let root = sample_folder("quick-mixed-four");
    for name in [
        "Icon notes.md",
        "Icon manual.md",
        "The icon.md",
        "A long title with icons.md",
        "icon.svg",
        "icons.png",
    ] {
        std::fs::write(root.join(name), "").unwrap();
    }
    let mut app = ranked_garden(&root);
    first_file(&mut app, "icon");
    let picker = &app.overlays.picker;
    let file = |row| {
        picker
            .index
            .file(picker.quick_file(row).unwrap())
            .unwrap()
            .name
    };
    assert_eq!(file(3), "A long title with icons.md");
    assert_eq!(file(4), "icon.svg");
    assert!(picker.sections[1].more);
    assert_eq!(first_file(&mut app, "icons.png"), Some("icons.png"));
}
