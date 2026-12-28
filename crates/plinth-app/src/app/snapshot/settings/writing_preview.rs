//! 写作预览应只操作示例，所有输入路径共用布局和焦点状态。

use super::*;
use winit::keyboard::{ModifiersState, NamedKey};

fn show(app: &mut App, setting: Setting) {
    let mut layout = app.settings_layout();
    if (setting.page() == Some(SettingsPage::Images) || setting.detail_parent().is_some())
        && layout.row(setting).is_none()
    {
        app.settings_open_result(setting);
        layout = app.settings_layout();
    }
    let next_scroll = (layout.row(setting).unwrap().row.y - layout.body.y + app.settings.scroll
        - 86.0)
        .clamp(0.0, layout.max_scroll());
    if next_scroll != app.settings.scroll {
        app.settings.scroll = next_scroll;
        layout = app.settings_layout();
    }
    let preview_rect = layout.row(setting).unwrap().preview.unwrap();
    click(
        app,
        (
            preview_rect.x + preview_rect.w / 2.0,
            preview_rect.y + preview_rect.h / 2.0,
        ),
    );
    let layout = app.settings_layout();
    let panel = layout.preview(setting).unwrap();
    let row = layout.row(setting).unwrap();
    assert!(row.preview.unwrap().right() < row.control.x);
    assert_eq!(panel.intersect(layout.card), panel);
    assert_eq!(panel.intersect(row.row).h, 0.0);
    assert_eq!(app.settings.preview.as_ref().unwrap().setting, setting);
}

#[test]
fn writing_preview_reveals_icons_for_the_group_without_making_rows_clickable() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));
    let pair = Setting::MarkdownAutoPair;
    let tab = Setting::MarkdownTabEscape;
    app.settings_scroll_setting_into_view(tab);
    let layout = app.settings_layout();
    let description = |s| {
        let row = layout.row(s).unwrap().row;
        (row.x + 28.0, row.bottom() - 18.0)
    };
    // 比较播放图标所在区域，确认按钮确实从画面消失，同时保留布局位置。
    let icon = |app: &App, s| {
        let rect = layout.row(s).unwrap().preview.unwrap();
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let x = ((rect.x + 4.0) * SCALE) as usize;
        let y = ((rect.y + 4.0) * SCALE) as usize;
        let size = (16.0 * SCALE) as usize;
        image
            .pixels
            .chunks_exact(image.width as usize)
            .skip(y)
            .take(size)
            .flat_map(|line| &line[x..x + size])
            .copied()
            .collect::<Vec<_>>()
    };
    app.cursor_left();
    shoot(&mut app, "writing-preview-idle");
    let idle = icon(&app, pair);
    assert!(idle.iter().all(|pixel| *pixel == idle[0]));
    assert_eq!(icon(&app, tab), idle);
    let (x, y) = description(pair);
    assert_eq!(app.settings_part_at(x, y), None);
    app.frame.dirty = false;
    app.on_mouse_move(x, y);
    assert!(app.frame.dirty);
    shoot(&mut app, "writing-preview-group");
    assert_ne!(icon(&app, pair), idle);
    let muted = icon(&app, tab);
    assert_ne!(muted, idle);
    assert_eq!(icon(&app, Setting::SelectionToolbar), idle);
    assert!(app.settings.preview_hover.deadline.is_none());
    let y = layout.row(tab).unwrap().preview.unwrap().y + 12.0;
    app.on_mouse_move(x, y);
    shoot(&mut app, "writing-preview-title");
    assert_ne!(icon(&app, tab), muted);
    assert!(app.settings.preview.is_none());
    assert!(app.settings.preview_hover.deadline.is_some());
    app.frame.dirty = false;
    app.cursor_left();
    assert!(app.frame.dirty);
    paint_once(&mut app);
    assert_eq!(icon(&app, tab), idle);
    click_part(&mut app, SettingsPart::Preview(tab));
    let (x, y) = settings_point(&app, SettingsPart::PreviewBody);
    app.on_mouse_move(x, y);
    paint_once(&mut app);
    assert_ne!(icon(&app, tab), idle);
}

#[test]
fn writing_preview_opens_on_hover_and_tracks_the_pointer_without_stealing_focus() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Editor));
    let first = Setting::MarkdownAutoPair;
    let last = Setting::MarkdownTabEscape;
    let layout = app.settings_layout();
    app.settings.scroll = layout.row(first).unwrap().row.y - layout.body.y - 130.0;
    let layout = app.settings_layout();
    let before = (app.settings.selected, app.settings.scroll, app.focus);
    for setting in [first, last] {
        let (x, y) = settings_point(&app, SettingsPart::Preview(setting));
        app.on_mouse_move(x, y);
        let preview = app.settings.preview.as_mut().unwrap();
        assert_eq!(preview.setting, setting);
        assert!(preview.hover_only);
        preview.fixed_ms = Some(845);
        app.on_mouse_move(x + 1.0, y);
        let panel = layout.preview(setting).unwrap();
        let edge = if panel.y > y { panel.y } else { panel.bottom() };
        let trigger = layout.row(setting).unwrap().preview.unwrap();
        let start = if panel.y > y {
            trigger.bottom()
        } else {
            trigger.y
        };
        app.on_mouse_move((x + panel.right()) / 2.0, (edge + start) / 2.0);
        assert!(app.settings.preview.is_some());
        app.on_mouse_move(panel.right() - 20.0, panel.y + 20.0);
        assert_eq!(app.settings.preview.as_ref().unwrap().fixed_ms, Some(845));
        assert_eq!(
            (app.settings.selected, app.settings.scroll, app.focus),
            before
        );
        let control = layout.row(setting).unwrap().control;
        app.on_mouse_move(control.x + 5.0, control.y + 5.0);
        let leave = app.settings.preview_hover.deadline.unwrap();
        app.writing_preview_tick(leave - Duration::from_millis(1));
        assert!(app.settings.preview.is_some());
        app.writing_preview_tick(leave);
        assert!(app.settings.preview.is_none());
    }
    let (x, y) = settings_point(&app, SettingsPart::Preview(first));
    app.on_mouse_move(x, y);
    press(&mut app, NamedKey::Escape);
    app.on_mouse_move(x + 1.0, y);
    assert!(app.settings.open && app.settings.preview.is_none());
    app.on_mouse_move(x - 90.0, y);
    app.on_mouse_move(x, y);
    assert!(app.settings.preview.is_some());
    app.cursor_left();
    assert!(app.settings.preview.is_none());
}

#[test]
fn writing_preview_title_waits_before_opening_and_switches_without_restarting() {
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.open_settings_page(Some(SettingsPage::Editor));
    let first = Setting::MarkdownAutoPair;
    let last = Setting::MarkdownTabEscape;
    let layout = app.settings_layout();
    app.settings.scroll = layout.row(first).unwrap().row.y - layout.body.y - 130.0;
    let layout = app.settings_layout();
    let x = layout.row(first).unwrap().row.x + 30.0;
    let y = |s| layout.row(s).unwrap().preview.unwrap().y + 12.0;
    let start = Instant::now();
    app.on_mouse_move(x, y(first));
    let due = app.writing_preview_tick(start).unwrap();
    assert!(due >= start + Duration::from_millis(350));
    app.on_mouse_move(x + 8.0, y(first));
    assert_eq!(
        app.writing_preview_tick(due - Duration::from_millis(1)),
        Some(due)
    );
    assert!(app.settings.preview.is_none());
    app.on_mouse_move(x, y(first) + 20.0);
    assert_eq!(app.writing_preview_tick(due), None);
    assert!(app.settings.preview.is_none());
    app.on_mouse_move(x, y(first));
    app.writing_preview_tick(app.settings.preview_hover.deadline.unwrap());
    assert_eq!(app.settings.preview.as_ref().unwrap().setting, first);
    app.on_mouse_move(x, y(last));
    assert_eq!(app.settings.preview.as_ref().unwrap().setting, last);
    let start = Instant::now();
    app.on_mouse_move(x, y(last) + 20.0);
    let leave = app.settings.preview_hover.deadline.unwrap();
    assert!(leave >= start + Duration::from_millis(120));
    let (px, py) = settings_point(&app, SettingsPart::PreviewBody);
    app.on_mouse_move(px, py);
    app.writing_preview_tick(leave);
    assert!(app.settings.preview.is_some());
    click_part(&mut app, SettingsPart::Preview(last));
    app.on_mouse_move(x, y(last) + 20.0);
    app.writing_preview_tick(app.settings.preview_hover.deadline.unwrap());
    assert!(app.settings.preview.is_none());
    app.on_mouse_move(x, y(first));
    app.settings_scroll_by(-25.0);
    assert_eq!(app.writing_preview_tick(due), None);
    assert!(app.settings.preview.is_none());
}

#[test]
fn writing_preview_autoplays_every_example_without_editing_settings() {
    let save = std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some_and(|dir| !dir.is_empty());
    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.settings.standalone = true;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(800.0, 618.0, SCALE);
        app.relayout();
        app.open_settings_page(Some(SettingsPage::Editor));
        let before = app.config.clone();
        let theme = if dark { "dark" } else { "light" };
        for (page, count) in [
            (SettingsPage::Editor, 21),
            (SettingsPage::Markdown, 25),
            (SettingsPage::Files, 1),
            (SettingsPage::Workspaces, 4),
            (SettingsPage::Appearance, 4),
            (
                SettingsPage::Interface,
                3 + plinth_config::Motion::ALL.len(),
            ),
            (SettingsPage::Images, 7),
        ] {
            app.settings_show_page(page);
            let layout = app.settings_layout();
            let mut examples: Vec<_> = layout
                .rows
                .iter()
                .filter(|r| r.preview.is_some())
                .map(|r| r.setting)
                .collect();
            if page == SettingsPage::Interface {
                app.settings_open_menu(Setting::MotionSettings);
                examples.extend(
                    app.settings_layout()
                        .rows
                        .iter()
                        .filter(|r| r.preview.is_some())
                        .map(|r| r.setting),
                );
                app.close_settings_subpage();
                app.settings_open_menu(Setting::StatusBarSettings);
                assert!(
                    app.settings_layout()
                        .segment_rects(Setting::StatusBarMode)
                        .is_some(),
                );
                app.close_settings_subpage();
            }
            if page == SettingsPage::Images {
                app.settings_open_menu(Setting::ImageDetails);
                examples.extend(
                    app.settings_layout()
                        .rows
                        .iter()
                        .filter(|r| r.preview.is_some())
                        .map(|r| r.setting),
                );
                app.close_settings_subpage();
            }
            assert_eq!(examples.len(), count);
            for setting in examples {
                show(&mut app, setting);
                let at = match setting {
                    Setting::MarkdownAutoPair => 1800,
                    Setting::MarkdownTabEscape => 1010,
                    Setting::NewDocDefaultH1 => 940,
                    Setting::HeadingShortcutsTypora => 1520,
                    Setting::AutoSpaceCjk => 2250,
                    Setting::CjkShortcuts => 2580,
                    Setting::MarkdownSmartQuotes | Setting::AutoPairCjk | Setting::CornerQuotes => {
                        1640
                    }
                    Setting::MarkdownSmartDashes | Setting::MarkdownTextReplacements => 1900,
                    Setting::MarkdownFocus | Setting::MarkdownTypewriter => 3160,
                    Setting::MarkdownCollapsibleHeadings => 1850,
                    Setting::MarkdownDragHeadingSection => 1500,
                    _ => 2470,
                };
                let preview = app.settings.preview.as_mut().unwrap();
                preview.fixed_ms = Some(at);
                if save {
                    shoot(&mut app, &format!("writing-{setting:?}-{theme}"));
                } else {
                    paint_once(&mut app);
                }
                let preview = app.settings.preview.as_ref().unwrap();
                if let crate::app::settings::preview::Scene::Markdown(sample) = &preview.scene {
                    let sheet = sample.layout.as_ref().unwrap();
                    assert!(
                        sheet.blocks.iter().all(|b| !b.items().is_empty()),
                        "{setting:?}"
                    );
                    assert!(
                        sheet.height() <= layout.preview(setting).unwrap().h - 20.0,
                        "{setting:?} {}",
                        sheet.height()
                    );
                }
                assert!(app.hits.selection_bar.is_empty());
                click_part(&mut app, SettingsPart::PreviewBody);
                assert!(app.settings.preview.is_some());
                app.cursor_left();
                assert!(app.settings.preview.is_none());
            }
        }
        assert_eq!(app.config, before);
        assert!(app.editor.active().is_none());
    }
}

#[test]
fn writing_preview_workspace_and_page_samples_are_isolated() {
    use crate::app::settings::preview::{Scene, WorkspaceSample};
    use Setting::*;
    use plinth_config::{FileTreeVisibility, LayoutPreset};
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.config.files_visibility = Some(FileTreeVisibility::SupportedOnly);
    app.config.ui_layout_preset = Some(LayoutPreset::Workbench);
    app.config.ui_tab_bar_mode = Some(plinth_config::TabBarMode::MultiOnly);
    app.config.markdown_first_line_indent = Some(2);
    let before = app.config.clone();
    app.open_settings_page(Some(SettingsPage::Workspaces));
    for (setting, times) in [
        (Outline, &[370, 1360, 2850, 4120][..]),
        (FilesExclude, &[840, 2200]),
        (TreeMenuStyle, &[2670]),
        (CompactFolders, &[360, 2080]),
        (LayoutPreset, &[2100]),
        (TabBarMode, &[500, 2020]),
        (FirstLineIndent, &[500, 2020]),
    ] {
        let page = setting.page().unwrap();
        if app.settings.selected.page() != Some(page) {
            app.settings_show_page(page);
        }
        show(&mut app, setting);
        for &ms in times {
            app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
            shoot(&mut app, &format!("workspace-{setting:?}-{ms}"));
        }
        match &app.settings.preview.as_ref().unwrap().scene {
            Scene::Workspace(WorkspaceSample::Filter { visible, .. }) => {
                assert_eq!(*visible, [true, true, false, true]);
            }
            Scene::Markdown(page) => {
                let layout = page.layout.as_ref().unwrap();
                assert_eq!(layout.blocks.len(), 2);
                assert_eq!(
                    layout.indent,
                    if setting == FirstLineIndent { 2.0 } else { 0.0 }
                );
            }
            _ => {}
        }
        assert!(app.hits.outline.is_empty() && app.overlays.context_menu.is_none());
        app.cursor_left();
    }
    assert_eq!(app.config, before);
    assert!(app.editor.active().is_none() && app.editor.workspace.is_none());

    app.config.files_visibility = Some(FileTreeVisibility::All);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(625.0, 618.0, SCALE);
    app.relayout();
    app.settings_show_page(SettingsPage::Workspaces);
    app.settings_scroll_setting_into_view(FilesExclude);
    shoot(&mut app, "files-mode-all");
    assert!(
        app.settings_layout()
            .row(FilesVisibility)
            .unwrap()
            .preview
            .is_none()
    );
}

#[test]
fn writing_preview_tables_diagrams_and_properties_use_real_blocks() {
    use crate::app::settings::preview::Scene;
    use Setting::*;
    use plinth_typeset::Item;
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Markdown));
    for setting in [
        MarkdownTableHorizontalScroll,
        MarkdownDiagramCollapseTall,
        MarkdownMermaidEnabled,
        MarkdownMathEnabled,
        MarkdownFrontMatterView,
        MarkdownHideEmptyFrontMatter,
        MarkdownBulletMarker,
    ] {
        show(&mut app, setting);
        for ms in [500, 2550] {
            app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
            shoot(&mut app, &format!("detail-{setting:?}-{ms}"));
        }
        let preview = app.settings.preview.as_ref().unwrap();
        if let Scene::Markdown(sample) = &preview.scene {
            let layout = sample.layout.as_ref().unwrap();
            let first = &layout.blocks[0];
            match setting {
                MarkdownTableHorizontalScroll => assert!(first.scroller(0).unwrap().max() > 0.0),
                MarkdownDiagramCollapseTall => {
                    assert!(layout.expanded.as_ref().unwrap().height > first.height)
                }
                MarkdownMermaidEnabled => assert!(
                    first
                        .items()
                        .iter()
                        .any(|i| matches!(i, Item::Code { diagram: true, .. }))
                ),
                MarkdownMathEnabled | MarkdownFrontMatterView => {
                    assert_eq!(layout.blocks.len(), 2, "{setting:?}")
                }
                MarkdownHideEmptyFrontMatter => assert_eq!(layout.blocks.len(), 1),
                _ => unreachable!(),
            }
        }
        app.cursor_left();
    }
}

#[test]
fn writing_preview_image_sources_and_unified_diff_stay_in_the_sample() {
    use crate::app::settings::preview::{FileSample, ImageSource, Scene};
    use plinth_config::{ImageInsertAction, ImagePathStyle};

    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let mut app = blank_app(dark);
        app.settings.standalone = true;
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(800.0, 618.0, SCALE);
        app.relayout();
        app.open_settings_page(Some(SettingsPage::Editor));
        show(&mut app, Setting::DiffInline);
        let preview = app.settings.preview.as_ref().unwrap();
        let Scene::Diff(sample) = &preview.scene else {
            unreachable!()
        };
        assert_eq!(sample.marks[0].len(), 1);
        assert_eq!(sample.marks[0][0], 0..2);
        assert_eq!(sample.marks[1], sample.marks[0]);
        assert_eq!(preview.moment(false).index, 3);
        for ms in [280, 850, 2020] {
            app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
            shoot(&mut app, &format!("diff-{theme}-{ms}"));
        }
        app.cursor_left();
        app.settings_show_page(SettingsPage::Images);
        for (setting, action, style, name) in [
            (
                Setting::ImageInsertAction,
                ImageInsertAction::CopyExternal,
                ImagePathStyle::Relative,
                "external",
            ),
            (
                Setting::ImageInsertAction,
                ImageInsertAction::CopyAlways,
                ImagePathStyle::DotSlash,
                "inside",
            ),
            (
                Setting::ImageInsertAction,
                ImageInsertAction::KeepPath,
                ImagePathStyle::DotSlash,
                "keep",
            ),
            (
                Setting::ImageLocalizeRemote,
                ImageInsertAction::KeepPath,
                ImagePathStyle::Absolute,
                "remote",
            ),
        ] {
            app.config.markdown_image_insert_action = Some(action);
            app.config.markdown_image_path_style = Some(style);
            let before = app.config.clone();
            show(&mut app, setting);
            let preview = app.settings.preview.as_ref().unwrap();
            let Scene::Files(FileSample::Image { source, target }) = &preview.scene else {
                unreachable!()
            };
            assert_eq!(
                preview.moment(false).index,
                if setting == Setting::ImageLocalizeRemote {
                    2
                } else {
                    3
                }
            );
            if setting == Setting::ImageLocalizeRemote {
                assert_eq!(*source, ImageSource::Remote);
                assert_eq!(target, &format!("![bay]({})", ImageSource::SAVED));
            } else {
                assert_eq!(*source, ImageSource::Local(action));
                let path = match action {
                    ImageInsertAction::CopyExternal => "img/bay.png",
                    ImageInsertAction::CopyAlways => "./img/bay.png",
                    ImageInsertAction::KeepPath => source.path(),
                };
                assert_eq!(target, &format!("![bay]({path})"));
            }
            for ms in [280, 1120, 1830, 2370] {
                app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
                shoot(&mut app, &format!("image-{name}-{theme}-{ms}"));
            }
            assert_eq!(app.config, before);
            app.cursor_left();
        }
        assert!(app.editor.active().is_none() && app.editor.workspace.is_none());
    }
}

#[test]
fn writing_preview_image_storage_uses_sample_paths_and_the_effective_link_options() {
    use crate::app::settings::preview::{FileSample, Scene};
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(760., 618., SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Images));
    app.config.markdown_image_folder = Some("private".into());
    app.panels.project_image_folder = Some("shared".into());
    let before = app.config.clone();
    show(&mut app, Setting::ImageLocation);
    let preview = app.settings.preview.as_mut().unwrap();
    let Scene::Files(FileSample::Location { saved, link }) = &preview.scene else {
        unreachable!()
    };
    assert_eq!(saved, "img/bay.png");
    assert_eq!(link, "![bay](../img/bay.png)");
    assert_eq!(preview.moment(false).index, 2);
    preview.fixed_ms = Some(2350);
    shoot(&mut app, "image-location-example");
    app.cursor_left();
    show(&mut app, Setting::ImageAskName);
    let preview = app.settings.preview.as_ref().unwrap();
    assert_eq!(preview.moment(false).index, 2);
    for ms in [850, 1700, 3060] {
        app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
        shoot(&mut app, &format!("image-ask-name-{ms}"));
    }
    assert!(app.bars.goto_input.is_none());
    assert!(app.editor.active().is_none());
    assert_eq!(app.config, before);
    app.cursor_left();
    app.panels.project_image_folder = None;
    app.config.markdown_image_html = Some(true);
    app.config.markdown_image_empty_alt = Some(true);
    app.panels.project_markdown.image_path_style = Some(plinth_config::ImagePathStyle::DotSlash);
    show(&mut app, Setting::ImageLocation);
    let preview = app.settings.preview.as_ref().unwrap();
    let Scene::Files(FileSample::Location { saved, link }) = &preview.scene else {
        unreachable!()
    };
    assert_eq!(saved, "day/img/bay.png");
    assert_eq!(link, r#"<img src="./img/bay.png" alt="">"#);
    app.cursor_left();
    show(&mut app, Setting::ImageEscapeUrl);
    let preview = app.settings.preview.as_ref().unwrap();
    let Scene::Files(FileSample::Attachment { output, .. }) = &preview.scene else {
        unreachable!()
    };
    assert_eq!(output, r#"<img src="./bay%201%232.png" alt="">"#);
    app.panels.project_markdown.escape_image_url = Some(false);
    app.panels.project_markdown.localize_remote_images = Some(false);
    for (setting, expected) in [
        (
            Setting::ImageEscapeUrl,
            r#"<img src="./bay 1%232.png" alt="">"#,
        ),
        (
            Setting::ImageLocalizeRemote,
            "![bay](https://a.test/bay.png)",
        ),
    ] {
        app.cursor_left();
        show(&mut app, setting);
        let scene = &app.settings.preview.as_ref().unwrap().scene;
        assert!(
            matches!(scene, Scene::Files(FileSample::Attachment { output, .. }) if output == expected)
        );
    }
}

#[test]
fn writing_preview_respects_file_actions_and_property_display() {
    use crate::app::settings::preview::{FileSample, Scene};
    use plinth_config::{DropFileAction, FrontMatterView, LinkUpdatePolicy};

    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));
    let capture = |app: &mut App, setting, ms, name: &str| {
        app.cursor_left();
        show(app, setting);
        app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
        shoot(app, name);
        if matches!(&app.settings.preview.as_ref().unwrap().scene, Scene::Files(file) if file.asks())
        {
            for ms in [2500, 3120] {
                app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
                shoot(app, &format!("{name}-{ms}"));
            }
        }
        assert!(app.editor.active().is_none());
    };
    for choice in [DropFileAction::InsertLink, DropFileAction::Ask] {
        app.config.markdown_drop_file_action = Some(choice);
        capture(
            &mut app,
            Setting::MarkdownDropFileAction,
            2100,
            &format!("drop-{choice:?}"),
        );
        assert!(matches!(app.settings.preview.as_ref().unwrap().scene,
            Scene::Files(FileSample::Drop { action, .. }) if action == choice));
    }
    app.settings_show_page(SettingsPage::Files);
    for choice in [LinkUpdatePolicy::Never, LinkUpdatePolicy::Ask] {
        app.config.auto_update_links_on_rename = Some(choice);
        capture(
            &mut app,
            Setting::AutoUpdateLinksOnRename,
            2100,
            &format!("rename-{choice:?}"),
        );
        assert!(matches!(app.settings.preview.as_ref().unwrap().scene,
            Scene::Files(FileSample::Rename { policy, .. }) if policy == choice));
    }
    app.settings_show_page(SettingsPage::Images);
    capture(&mut app, Setting::ImageName, 500, "image-template");
    capture(&mut app, Setting::ImageName, 2350, "image-filename");
    assert!(matches!(&app.settings.preview.as_ref().unwrap().scene,
        Scene::Files(FileSample::Attachment { folder: Some(folder), output, .. })
        if std::path::Path::new(folder) == std::path::Path::new("assets/Trip")
            && output == "Trip-20260501-080000.png"));
    capture(&mut app, Setting::ImageEscapeUrl, 2300, "image-escape");
    app.settings_show_page(SettingsPage::Markdown);
    for view in [FrontMatterView::Source, FrontMatterView::Hidden] {
        app.config.markdown_front_matter_view = Some(view);
        let setting = Setting::MarkdownFrontMatterView;
        capture(&mut app, setting, 2300, &format!("properties-{view:?}"));
        let Scene::Markdown(page) = &app.settings.preview.as_ref().unwrap().scene else {
            panic!("missing property preview");
        };
        let sheet = page.layout.as_ref().unwrap();
        assert_eq!(
            sheet.blocks.len(),
            if view == FrontMatterView::Hidden {
                1
            } else {
                2
            }
        );
        assert!(sheet.height() <= app.settings_layout().preview(setting).unwrap().h - 20.0);
    }
}

#[test]
fn writing_preview_link_and_clipboard_gestures_stay_in_the_sample() {
    use Setting::*;
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));
    for setting in [
        MarkdownCopyAsMarkdown,
        MarkdownPasteHtmlAsMarkdown,
        MarkdownLinkClick,
    ] {
        let before = app.config.clone();
        show(&mut app, setting);
        for ms in [850, 1200, 2300] {
            app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
            shoot(&mut app, &format!("writing-{setting:?}-{ms}"));
        }
        assert_eq!(app.config, before);
        if setting == MarkdownLinkClick {
            app.config.markdown_hide_syntax = Some(true);
            shoot(&mut app, "writing-link-hidden");
            app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
            shoot(&mut app, "writing-link-note");
            assert!(app.preview.markdown.link_popover.is_none());
        }
        assert!(app.editor.active().is_none());
        app.cursor_left();
    }
}

#[test]
fn writing_preview_footnotes_contents_and_code_use_document_layout() {
    use Setting::*;
    use plinth_typeset::Item;
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Markdown));
    for (setting, numbered) in [
        (MarkdownExtFootnotes, false),
        (MarkdownExtToc, false),
        (MarkdownCodeWordWrap, false),
        (MarkdownCodeWordWrap, true),
    ] {
        app.config.markdown_code_line_numbers = Some(numbered);
        let layout = app.settings_layout();
        app.settings.scroll += layout.row(setting).unwrap().row.y - layout.body.y - 90.0;
        let (x, y) = settings_point(&app, SettingsPart::Preview(setting));
        app.on_mouse_move(x, y);
        for ms in [945, 2340] {
            app.settings.preview.as_mut().unwrap().fixed_ms = Some(ms);
            shoot(&mut app, &format!("writing-{setting:?}-{ms}-{numbered}"));
        }
        let preview = app.settings.preview.as_ref().unwrap();
        let crate::app::settings::preview::Scene::Markdown(sample) = &preview.scene else {
            panic!("{setting:?}")
        };
        let blocks = &sample.layout.as_ref().unwrap().blocks;
        match setting {
            MarkdownExtFootnotes => {
                assert_eq!(blocks.len(), 3);
                assert!(!blocks[0].text().contains("[^1]"));
                assert!(blocks[2].text().contains("1892"));
            }
            MarkdownExtToc => {
                assert_eq!(blocks.len(), 1);
                for title in sample.source.lines().skip(1) {
                    assert!(
                        blocks[0]
                            .text()
                            .contains(title.trim_start_matches('#').trim())
                    );
                }
                assert!(!blocks[0].text().contains("[TOC]"));
            }
            _ => {
                let mut numbers = 0;
                let mut baselines = vec![];
                for item in blocks[0].items() {
                    if let Item::Text { baseline, span, .. } = item {
                        if span.is_none() {
                            numbers += 1;
                        } else if !baselines.contains(baseline) {
                            baselines.push(*baseline);
                        }
                    }
                }
                let lines = sample.source.lines().count();
                assert_eq!(numbers, if numbered { lines } else { 0 });
                assert!(baselines.len() > lines);
            }
        }
        app.cursor_left();
    }
}

#[test]
fn writing_preview_search_keyboard_and_dismissal_do_not_activate_the_row() {
    let mut app = blank_app(false);
    app.open_settings();
    let setting = Setting::MarkdownTabEscape;
    app.settings.search.set_text(setting.label());
    app.settings_search_changed();
    app.settings_enter_results();
    let before = app.switch_on(setting);
    press(&mut app, NamedKey::Tab);
    assert!(app.settings.preview_focus);
    press(&mut app, NamedKey::Enter);
    assert!(app.settings.preview.is_some());
    app.config.ui_animations = Some(true);
    let now = web_time::Instant::now();
    let due = app.writing_preview_tick(now).unwrap();
    assert!(due > now);
    assert_eq!(app.writing_preview_tick(now), Some(due));
    assert!(app.writing_preview_tick(due).unwrap() > due);
    app.config.ui_animations = Some(false);
    assert_eq!(app.writing_preview_tick(due), None);
    press(&mut app, NamedKey::Escape);
    assert!(app.settings.open && app.settings.preview.is_none() && app.settings.preview_focus);
    app.config.ui_animations = Some(true);
    assert_eq!(app.writing_preview_tick(due), None);
    assert_eq!(app.settings.search.text(), setting.label());
    click_part(&mut app, SettingsPart::Preview(setting));
    assert!(app.settings.preview.is_some());
    let (x, y) = settings_point(&app, SettingsPart::Switch(setting));
    app.on_mouse_move(x, y);
    app.writing_preview_tick(app.settings.preview_hover.deadline.unwrap());
    assert!(app.settings.preview.is_none());
    assert_eq!(app.switch_on(setting), before);
    click_part(&mut app, SettingsPart::Preview(setting));
    app.settings_scroll_by(-60.0);
    assert!(app.settings.preview.is_none());
    click_part(&mut app, SettingsPart::Preview(setting));
    app.close_settings();
    assert!(app.settings.preview.is_none());
}

#[test]
fn writing_preview_uses_group_order_only_when_both_sides_fit() {
    use Setting::*;
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(800.0, 618.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));

    // 多行分组中，首项和中间项优先向上，末项优先向下。
    let layout = app.settings_layout();
    app.settings.scroll = layout.row(MarkdownSmartQuotes).unwrap().row.y - layout.body.y - 150.0;
    for (setting, down) in [
        (MarkdownSmartQuotes, false),
        (MarkdownSmartDashes, false),
        (MarkdownTextReplacements, true),
    ] {
        click_part(&mut app, SettingsPart::Preview(setting));
        let layout = app.settings_layout();
        let row = layout.row(setting).unwrap().row;
        let panel = layout.preview(setting).unwrap();
        assert!(row.y - layout.body.y >= panel.h + 17.0);
        assert!(layout.body.bottom() - row.bottom() >= panel.h + 17.0);
        assert_eq!(panel.y > row.bottom(), down, "{setting:?}");
        assert_eq!(panel.intersect(row).h, 0.0);
        assert_eq!(
            app.settings_part_at(panel.x + 30.0, panel.y + 20.0),
            Some(SettingsPart::PreviewBody)
        );
        shoot(&mut app, &format!("writing-position-{setting:?}"));
        press(&mut app, NamedKey::Escape);
    }

    // 可用高度扣掉间距和安全边距后，刚好能放下时不翻转，少一个像素时翻转。
    let layout = app.settings_layout();
    let h = layout.body.h;
    let row_h = layout.row(MarkdownTabEscape).unwrap().row.h;
    let space = 82.0 + 9.0 + 8.0;
    for (setting, offset, down) in [
        (MarkdownAutoPair, space, false),
        (MarkdownAutoPair, space - 1.0, true),
        (MarkdownTabEscape, h - row_h - space, true),
        (MarkdownTabEscape, h - row_h - space + 1.0, false),
        // 打字机模式不是组末项，且其浮层比输入演示高。
        (MarkdownTypewriter, 200.0, false),
        (MarkdownTypewriter, 150.0, true),
    ] {
        let layout = app.settings_layout();
        app.settings.scroll += layout.row(setting).unwrap().row.y - layout.body.y - offset;
        let layout = app.settings_layout();
        let panel = layout.preview(setting).unwrap();
        let row = layout.row(setting).unwrap().row;
        assert_eq!(panel.y > row.bottom(), down, "{setting:?} at {offset}");
        assert_eq!(panel.intersect(row).h, 0.0);
        assert_eq!(panel.intersect(layout.body), panel);
    }
}

#[test]
fn writing_preview_flips_in_a_short_window_and_preserves_keyboard_order() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(625.0, 520.0, SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Editor));
    let tab = Setting::MarkdownTabEscape;
    let pair = Setting::MarkdownAutoPair;
    let layout = app.settings_layout();
    app.settings.scroll = (layout.row(tab).unwrap().row.bottom() - layout.body.bottom() + 20.0)
        .clamp(0.0, layout.max_scroll());
    app.open_writing_preview(tab);
    let layout = app.settings_layout();
    let panel = layout.preview(tab).unwrap();
    assert!(panel.bottom() < layout.row(tab).unwrap().row.y);
    assert_eq!(panel.intersect(layout.card), panel);
    shoot(&mut app, "writing-short-window");
    press(&mut app, NamedKey::Escape);
    app.pointer.modifiers = ModifiersState::SHIFT;
    press(&mut app, NamedKey::Shift);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, tab);
    assert!(!app.settings.preview_focus);
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, pair);
    assert!(app.settings.preview_focus);
    app.pointer.modifiers = ModifiersState::empty();
    press(&mut app, NamedKey::Tab);
    assert_eq!(app.settings.selected, tab);
    assert!(!app.settings.preview_focus);
    show(&mut app, tab);
    click_part(&mut app, SettingsPart::Preview(pair));
    assert_eq!(app.settings.preview.as_ref().unwrap().setting, pair);
    assert!(app.settings.preview.is_some());
    press(&mut app, NamedKey::Escape);
    app.open_writing_preview(Setting::MarkdownFocus);
    shoot(&mut app, "writing-narrow-focus");
    let config = app.config.clone();
    press(&mut app, NamedKey::ArrowDown);
    assert!(app.settings.preview.is_some());
    press(&mut app, NamedKey::Escape);
    press(&mut app, NamedKey::ArrowRight);
    assert!(app.settings.preview_focus);
    assert_eq!(app.config, config);
}

#[test]
fn compact_window_keeps_preview_triggers_clear_and_clickable() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(620., 410., SCALE);
    app.relayout();
    app.open_settings();
    for setting in [
        Setting::MarkdownFrontMatterView,
        Setting::FilesExclude,
        Setting::MarkdownTableHorizontalScroll,
        Setting::Outline,
    ] {
        app.settings_show_page(setting.page().unwrap());
        let layout = app.settings_layout();
        let scroll =
            (app.settings.scroll + layout.row(setting).unwrap().row.y - layout.body.y - 160.)
                .clamp(0., layout.max_scroll());
        app.settings.scroll = scroll;
        let layout = app.settings_layout();
        let trigger = layout.row(setting).unwrap().preview.unwrap();
        let point = (trigger.x + trigger.w / 2., trigger.y + trigger.h / 2.);
        app.on_mouse_move(point.0, point.1);
        let panel = layout.preview(setting).unwrap();
        assert!(app.settings.preview.is_some());
        assert_eq!(panel.intersect(layout.body), panel);
        for part in [trigger, layout.row(setting).unwrap().control] {
            let overlap = panel.intersect(part);
            assert!(overlap.w == 0. || overlap.h == 0., "{setting:?} {part:?}");
        }
        assert_eq!(
            app.settings_part_at(point.0, point.1),
            Some(SettingsPart::Preview(setting))
        );
        press(&mut app, NamedKey::Escape);
        assert!(app.settings.preview.is_none());
        assert_eq!(app.settings.scroll, scroll);
    }
}

#[test]
fn centered_markdown_samples_fit_the_short_window_in_full() {
    use crate::app::settings::preview::Scene;
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(620., 410., SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Markdown));
    for setting in [
        Setting::MarkdownFrontMatterView,
        Setting::MarkdownTableHorizontalScroll,
    ] {
        let layout = app.settings_layout();
        let row = layout.row(setting).unwrap().row;
        app.settings.scroll =
            (app.settings.scroll + row.y - layout.body.y - (layout.body.h - row.h) / 2.)
                .clamp(0., layout.max_scroll());
        let layout = app.settings_layout();
        let panel = layout.preview(setting).unwrap();
        let row = layout.row(setting).unwrap();
        for part in [row.control, row.preview.unwrap()] {
            let overlap = part.intersect(panel);
            assert!(overlap.w == 0. || overlap.h == 0.);
        }
        click_part(&mut app, SettingsPart::Preview(setting));
        let preview = app.settings.preview.as_mut().unwrap();
        preview.fixed_ms = Some(2350);
        preview.transition = None;
        shoot(&mut app, &format!("centered-{setting:?}"));
        let Scene::Markdown(page) = &app.settings.preview.as_ref().unwrap().scene else {
            panic!("expected a Markdown example");
        };
        let sheet = page.layout.as_ref().unwrap();
        let scale = page.fit_scale(panel.h, app.fonts.ui);
        assert!(scale > 0. && scale <= 1.);
        assert!((sheet.height() + 20.) * scale <= panel.h + 0.01);
        assert_eq!(page.fit_scale(240., app.fonts.ui), 1.);
        press(&mut app, NamedKey::Escape);
    }
}

#[test]
fn live_typography_tracks_effective_values_and_sleeps_between_changes() {
    use crate::app::settings::preview::Scene;
    use Setting::*;
    let mut app = blank_app(true);
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(520., 825., SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Appearance));
    app.config.ui_animations = Some(true);
    app.config.markdown_custom_font_size = Some(true);
    app.config.markdown_line_height = Some(1.5);
    app.config.markdown_first_line_indent = Some(1);
    app.config.markdown_paragraph_spacing = Some(0.75);
    for setting in [
        MarkdownFontSize,
        LineHeight,
        ParagraphSpacing,
        FirstLineIndent,
    ] {
        app.settings_scroll_setting_into_view(setting);
        app.open_writing_preview(setting);
        let panel = app.settings_layout().preview(setting).unwrap();
        for size in [18., 25., 28.] {
            app.config.markdown_font_size = Some(size);
            let before = app.config.clone();
            if setting == MarkdownFontSize {
                shoot(&mut app, &format!("settings-live-{size}"));
            } else {
                paint_once(&mut app);
            }
            let Scene::Markdown(page) = &app.settings.preview.as_ref().unwrap().scene else {
                panic!("expected body sample")
            };
            let sheet = page.layout.as_ref().unwrap();
            assert_eq!(sheet.blocks.len(), 2);
            assert_eq!(sheet.size, size);
            assert_eq!(sheet.gap, 0.75 * size);
            assert_eq!(sheet.indent, 1.);
            assert!(
                page.fit_scale(panel.h, app.fonts.ui) * (sheet.height() + 20.) <= panel.h + 0.01
            );
            assert_eq!(app.writing_preview_tick(web_time::Instant::now()), None);
            assert_eq!(before, app.config);
            assert!(app.editor.active().is_none());
        }
        press(&mut app, NamedKey::Escape);
        assert!(app.settings.preview.is_none());
    }
}

#[test]
fn reduced_motion_keeps_input_and_result_visible_without_timers() {
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.open_settings_page(Some(SettingsPage::Editor));
    for setting in [
        Setting::AutoSpaceCjk,
        Setting::MarkdownTabEscape,
        Setting::MarkdownAutoPair,
        Setting::MarkdownSmartQuotes,
    ] {
        app.open_writing_preview(setting);
        shoot(&mut app, &format!("settings-static-{setting:?}"));
        assert!(app.settings.preview.is_some());
        assert_eq!(app.writing_preview_tick(web_time::Instant::now()), None);
        press(&mut app, NamedKey::Escape);
    }
}

#[test]
fn dragging_a_body_slider_reuses_the_sample_and_releases_it_on_mouse_up() {
    let mut app = blank_app(false);
    app.open_settings_page(Some(SettingsPage::Appearance));
    let setting = Setting::LineHeight;
    app.settings_scroll_setting_into_view(setting);
    let layout = app.settings_layout();
    let parts = crate::layout::TickSliderParts::new(layout.row(setting).unwrap().control);
    let y = parts.track.y + parts.track.h / 2.;
    app.on_mouse_move(parts.track.x, y);
    app.on_mouse_down(MouseButton::Left);
    let mut anchor = None;
    for fraction in [0.2, 0.55, 0.9] {
        app.on_mouse_move(parts.track.x + fraction * parts.track.w, y);
        paint_once(&mut app);
        let panel = app.settings_layout().preview(setting).unwrap();
        assert_eq!(*anchor.get_or_insert(panel), panel);
        let crate::app::settings::preview::Scene::Markdown(sample) =
            &app.settings.preview.as_ref().unwrap().scene
        else {
            panic!()
        };
        assert_eq!(
            sample.layout.as_ref().unwrap().line_height,
            app.markdown_line_height()
        );
    }
    app.on_mouse_up(MouseButton::Left);
    paint_once(&mut app);
    assert!(app.settings.preview.is_none());
    assert!(app.editor.active().is_none());
}

/// Serial offscreen replay. Keep rendering and pointer costs together, without PNG encoding.
#[test]
#[ignore = "manual timing sample, run alone with --ignored --nocapture"]
fn measure_settings_preview_frames() {
    let mut app = blank_app(false);
    app.settings.standalone = true;
    app.config.ui_animations = Some(true);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(720., 618., SCALE);
    app.relayout();
    app.open_settings_page(Some(SettingsPage::Appearance));
    let settings = [
        Setting::MarkdownFontSize,
        Setting::LineHeight,
        Setting::ParagraphSpacing,
        Setting::FirstLineIndent,
    ];
    app.settings_scroll_setting_into_view(Setting::FirstLineIndent);
    let before = app.config.clone();
    for mode in ["closed", "indent", "sweep"] {
        app.clear_writing_preview();
        if mode == "indent" {
            app.show_hover_preview(Setting::FirstLineIndent);
        }
        paint_once(&mut app);
        let mut times = Vec::new();
        let mut wakes = 0;
        for frame in 0..30 {
            let now = web_time::Instant::now();
            if mode == "sweep" {
                let entry = settings[frame % settings.len()];
                if entry.has_preview() {
                    app.show_hover_preview(entry);
                } else {
                    app.clear_writing_preview();
                }
            }
            if let Some(p) = &mut app.settings.preview {
                p.transition = None;
                p.fixed_ms = Some(800 + frame as u64 * 16);
            }
            paint_once(&mut app);
            times.push(now.elapsed().as_micros());
            wakes += usize::from(app.writing_preview_tick(web_time::Instant::now()).is_some());
        }
        eprintln!("preview {mode} scheduled={wakes} us={times:?}");
        app.clear_writing_preview();
        assert_eq!(app.writing_preview_tick(web_time::Instant::now()), None);
    }
    assert_eq!(app.config, before);
}
