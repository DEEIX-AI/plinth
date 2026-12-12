//! 状态栏的测试：路径（面包屑）及其目录菜单的分段悬停与点击、目录内容的排序与勾选、菜单图标，
//! 以及新版本的提示。

use plinth_editor::EntryKind;

use super::*;
use crate::app::status::breadcrumb::{FolderEntry, folder_entries};
use crate::app::status::motion::STATUS_SLIDE;
use std::time::Duration;

#[test]
fn all_pages_use_the_window_margin_by_default() {
    let dir = sample_folder("status-bottom-margin");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Note\n\nA paragraph.\n").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.store.state_path = Some(dir.join("state.json"));
    let check = |app: &mut App| {
        paint(app);
        assert!(app.hits.status.is_empty());
        assert_eq!(app.layout.status.h, 0.0);
        assert_eq!(app.layout.editor.bottom(), app.layout.window.bottom());
        assert_eq!(app.layout.sidebar.bottom(), app.layout.window.bottom());
    };

    assert!(!app.status_bar_shown());
    check(&mut app);
    app.open_path(&dir);
    assert!(app.library_shown());
    check(&mut app);
    app.open_path(&note);
    assert!(app.editor.active().unwrap().path.is_some());
    check(&mut app);

    app.flash("Copied");
    assert_eq!(app.notice.text.as_deref(), Some("Copied"));
    check(&mut app);

    app.config.status_bar = Some(true);
    assert!(app.status_bar_shown());
    app.track_words();
    paint(&mut app);
    assert_eq!(app.layout.status.h, STATUS_HEIGHT);
    let keys: Vec<_> = app
        .status
        .motion
        .entries()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| *k != StatusKey::SaveState)
        .collect();
    assert_eq!(
        keys,
        [
            StatusKey::ModifiedDate,
            StatusKey::Words,
            StatusKey::Lines,
            StatusKey::ReadTime,
        ]
    );
    assert_eq!(
        app.hits.status.iter().map(|(_, i)| *i).collect::<Vec<_>>(),
        [crate::app::StatusItem::Words]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_writing_status_bar_shows_words_lines_and_read_time_directly() {
    use crate::app::StatusKey;

    let dir = sample_folder("status-writing-md");
    let note = dir.join("note.md");
    let text = "# 标题\n\n中文和 English 混排，共两段测试内容。\n";
    std::fs::write(&note, text).unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.terminal_enabled = Some(true);
    app.open_path(&note);
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        plinth_editor::PreviewMode::Preview
    );

    // 默认隐藏状态栏；开启后直接展示字数、行数与预计阅读时间，无需悬停，无只读锁或可点击热区。
    assert!(!app.status_bar_shown());
    app.config.status_bar = Some(true);
    app.track_words();
    paint(&mut app);

    let entries = app.status.motion.entries();
    assert_eq!(entries.len(), 4, "{entries:?}");
    assert_eq!(entries[0].0, StatusKey::ModifiedDate);
    assert_eq!(entries[1].0, StatusKey::Words);
    assert_eq!(entries[2].0, StatusKey::Lines);
    assert_eq!(entries[3].0, StatusKey::ReadTime);
    assert!(entries[1].1.contains('字'), "{entries:?}");
    assert!(entries[2].1.contains('行'), "{entries:?}");
    assert!(entries[3].1.contains("分钟阅读"), "{entries:?}");
    assert_eq!(
        app.hits.status.iter().map(|(_, i)| *i).collect::<Vec<_>>(),
        [crate::app::StatusItem::Words]
    );

    // 选中片段后更新字数，同时继续直接展示行数与阅读时长。
    let start = text.find("中文和").unwrap();
    let from = text[..start].chars().count();
    let to = from + "中文和".chars().count();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(from, to);
    app.track_words();
    paint(&mut app);
    let entries = app.status.motion.entries();
    let words = entries
        .iter()
        .find(|(k, _)| *k == StatusKey::Words)
        .unwrap()
        .1;
    assert!(words.contains("3 / "), "{words}");
    assert_eq!(entries[2].0, StatusKey::Lines);
    assert_eq!(entries[3].0, StatusKey::ReadTime);

    // 写作状态栏缓存创建时间戳与编辑时间戳，并在保存后递增版本号失效，支持开关与格式切换。
    let (created_secs, modified_secs) = app.active_file_date_secs(Some(&note));
    assert!(
        modified_secs.is_some(),
        "expected modified timestamp for {note:?}"
    );
    assert_eq!(
        app.active_file_date_secs(Some(&note)),
        (created_secs, modified_secs)
    );
    let before_gen = app.status.file_date_gen;
    let doc_id = app.editor.active().unwrap().id;
    app.mark_document_saved(doc_id);
    assert_ne!(app.status.file_date_gen, before_gen);
    paint(&mut app);

    // 打开创建日期并关闭字数/阅读时长后，状态栏即时同步可见项与日期格式。
    app.settings_toggle(Setting::StatusBarShowCreated);
    app.settings_toggle(Setting::StatusBarShowWords);
    app.settings_toggle(Setting::StatusBarShowReadTime);
    app.set_segmented_choice(Setting::StatusBarDateFormat, 3); // DateOnly: YYYY-MM-DD
    paint(&mut app);
    let keys: Vec<_> = app
        .status
        .motion
        .entries()
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| *k != StatusKey::SaveState)
        .collect();
    if created_secs.is_some() {
        assert_eq!(
            keys,
            [
                StatusKey::CreatedDate,
                StatusKey::ModifiedDate,
                StatusKey::Lines
            ]
        );
    } else {
        assert_eq!(keys, [StatusKey::ModifiedDate, StatusKey::Lines]);
    }
    let modified_text = app
        .status
        .motion
        .entries()
        .iter()
        .find(|(k, _)| *k == StatusKey::ModifiedDate)
        .unwrap()
        .1;
    assert_eq!(modified_text.len(), 10, "{modified_text:?}");

    // 触发右上角即时通知时仍正常展示浮层消息，状态栏底部不再出现未读通知角标。
    app.notify(crate::app::NoticeKind::Info, "同步完成");
    paint(&mut app);
    assert_eq!(app.notice.text.as_deref(), Some("同步完成"));
    assert!(app.hits.status.is_empty());

    // 开始页与笔记本库视图也展示工作区信息而非空白状态栏。
    app.open_path(&dir);
    paint(&mut app);
    assert!(app.library_shown());
    assert!(
        app.status
            .motion
            .entries()
            .iter()
            .any(|(k, _)| *k == StatusKey::WorkspaceInfo)
    );

    app.close_folder();
    app.editor.documents.clear();
    app.editor.active = None;
    paint(&mut app);
    assert!(
        app.status
            .motion
            .entries()
            .iter()
            .any(|(k, label)| *k == StatusKey::WorkspaceInfo && *label == "未打开文档")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_settings_button_stays_at_the_right_end_of_the_status_bar() {
    let dir = sample_folder("status-settings");
    let mut app = app_with(&dir, false);
    app.settings_toggle(Setting::TerminalModule);
    paint(&mut app);
    fn pill(app: &App, wanted: StatusItem) -> Option<Rect> {
        let hit = app.hits.status.iter().find(|(_, item)| *item == wanted);
        hit.map(|(rect, _)| *rect)
    }

    // 最右边是设置；状态栏不再放置重复的终端开关，只通过顶栏进入。
    let settings = pill(&app, StatusItem::Settings).unwrap();
    assert!(settings.right() < app.layout.status.right());
    assert!(app.hits.status.len() == 1);

    // 悬停时提示命令名，点击打开设置。
    let at = (settings.x + settings.w / 2.0, settings.y + settings.h / 2.0);
    app.on_mouse_move(at.0, at.1);
    assert_eq!(app.pointer.hover, Hover::Status(StatusItem::Settings));
    assert!(app.pointer.hover.has_tooltip());
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.settings.open);
    app.close_settings();
    paint(&mut app);

    // 关掉终端模块：设置按钮的位置不变。
    app.settings_toggle(Setting::TerminalModule);
    paint(&mut app);
    assert_eq!(pill(&app, StatusItem::Settings), Some(settings));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_crumb_opens_the_folder_it_names() {
    let dir = search_folder("breadcrumb");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let main = root.join("src/main.rs");
    app.open_path(&main);
    paint(&mut app);

    // 路径由目录名、`src`、`main.rs` 三段组成，每段都可点击。
    let crumbs = app.crumbs();
    let names: Vec<&str> = crumbs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names[1..], ["src", "main.rs"]);
    assert_eq!(crumbs[0].path.as_deref(), Some(root.as_path()));
    assert_eq!(crumbs[2].path.as_deref(), Some(main.as_path()));
    assert_eq!(app.hits.crumbs.len(), 3);

    // 鼠标位于某一段内时悬停该段；位于两段之间的箭头上时没有悬停项。
    let (src, _) = app.hits.crumbs[1];
    let y = src.y + src.h / 2.0;
    app.on_mouse_move(src.x + 4.0, y);
    assert_eq!(app.pointer.hover, Hover::Crumb(1));
    app.on_mouse_move(src.x - 4.0, y);
    assert_eq!(app.pointer.hover, Hover::None);

    // 测试中没有窗口（等同没有系统菜单）：点击后菜单画在窗口中，该段保持按下的样子，Esc 关掉。
    app.on_mouse_move(src.x + 4.0, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.popup().is_some());
    assert_eq!(
        app.overlays.menu_button,
        Some(crate::app::MenuButton::Crumb(1))
    );
    app.popup_logical_key(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Escape,
    ));
    assert_eq!(app.overlays.menu_button, None);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(main.as_path())
    );

    // 目录名这一段列出根目录的内容：与文件树一样不列出 `.git`；目录在前，与文件之间用分隔线隔开；
    // 各组内按名字自然排序且不区分大小写；通往当前文件的 `src` 打勾。
    let summary = |entries: Vec<FolderEntry>| -> Vec<String> {
        entries
            .into_iter()
            .map(|e| match e {
                FolderEntry::Item {
                    name,
                    kind,
                    checked,
                    ..
                } => {
                    let slash = if kind == EntryKind::Dir { "/" } else { "" };
                    let tick = if checked { " ✓" } else { "" };
                    format!("{name}{slash}{tick}")
                }
                FolderEntry::Separator => "—".to_owned(),
                FolderEntry::Note(text) => format!("（{text}）"),
            })
            .collect()
    };
    assert_eq!(
        summary(folder_entries(&root, &main)),
        [
            "empty/",
            "src/ ✓",
            "—",
            "a.txt",
            "Cargo.toml",
            "data.bin",
            "Dockerfile",
            "img_CubLwUlc3Adg-NoCRm7Qz2Kp.txt",
            "img_WNoiTOenBOrb4lcV1xYt8.json",
            "short.rs",
        ]
    );
    // `src` 段与 `main.rs` 段列出的都是 `src` 的内容，当前文件打勾。
    assert_eq!(
        summary(folder_entries(&root.join("src"), &main)),
        ["config.rs", "main.rs ✓"]
    );
    assert_eq!(
        summary(folder_entries(&root.join("empty"), &main)),
        ["（空目录）"]
    );
    let gone = folder_entries(&root.join("gone"), &main);
    assert!(matches!(&gone[..], [FolderEntry::Note(text)] if text.starts_with("无法读取：")));

    // 未命名的文档没有路径，只显示名字，不可点击。
    app.new_file();
    paint(&mut app);
    assert_eq!(app.crumbs().len(), 1);
    assert!(app.crumbs()[0].path.is_none());
    assert!(app.hits.crumbs.is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn config_files_show_and_copy_the_key_under_the_caret() {
    let dir = std::env::temp_dir().join(format!("plinth-keypath-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("package.json");
    std::fs::write(
        &file,
        "{\n  \"scripts\": {\n    \"build\": \"tsc\"\n  }\n}\n",
    )
    .unwrap();
    let mut app = app_with(&file, false);

    let at = app.editor.active().unwrap().text().line_start(2) + 15;
    app.select(at, at);
    paint(&mut app);
    assert_eq!(app.key_path().as_deref(), Some("scripts.build"));
    app.run_action(crate::keymap::Action::CopyKeyPath);
    assert_eq!(app.clipboard.copied.as_deref(), Some("scripts.build"));

    // 光标移出键所在的位置后，没有可显示的键路径。
    app.select(0, 0);
    assert_eq!(app.key_path(), None);
    app.run_action(crate::keymap::Action::CopyKeyPath);
    assert_eq!(
        app.status.message.as_deref(),
        Some("光标不在 JSON、YAML 或 TOML 的键中")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_folder_menu_uses_the_same_icons_as_the_file_tree() {
    for dark in [false, true] {
        let dir = sample_folder(if dark {
            "crumb-icons-dark"
        } else {
            "crumb-icons-light"
        });
        let mut app = app_with(&dir, dark);
        paint(&mut app);
        let names = [
            ("src", true),
            ("main.rs", false),
            ("README.md", false),
            ("a.png", false),
        ];
        let icons = crate::app::status::breadcrumb::tests::menu_icons_for(&mut app, &names);
        // 每一项都有图标；文件图标取文件树中该类型的颜色（比较最不透明的像素）。
        for ((name, is_dir), icon) in names.iter().zip(&icons) {
            let icon = icon.as_ref().unwrap_or_else(|| panic!("{name}"));
            let px = *icon.pixels.iter().max_by_key(|&&px| px >> 24).unwrap();
            assert_eq!(px >> 24, 0xff, "{name}");
            let want = if *is_dir {
                app.palette.folder
            } else {
                app.palette.file_icon(name).1
            };
            let got = |shift: u32| f32::from(((px >> shift) & 0xff) as u8) / 255.0;
            assert!((got(16) - want.r).abs() < 0.02, "{name}");
            assert!((got(8) - want.g).abs() < 0.02, "{name}");
            assert!((got(0) - want.b).abs() < 0.02, "{name}");
        }

        // 设置 `PLINTH_SNAPSHOT_DIR` 时，把图标并排铺在菜单底色上写成 PNG，供人工检查。
        if let Some(dir) = std::env::var_os("PLINTH_SNAPSHOT_DIR") {
            let (w, h) = (
                icons[0].as_ref().unwrap().width,
                icons[0].as_ref().unwrap().height,
            );
            let bg: u32 = if dark { 0x2b2b30 } else { 0xf2f2f4 };
            let mut sheet = vec![0xff00_0000 | bg; (w * 5 * h) as usize];
            for (k, icon) in icons.iter().flatten().enumerate() {
                for y in 0..h {
                    for x in 0..w {
                        let px = icon.pixels[(y * w + x) as usize];
                        let a = px >> 24;
                        let mix = |s: u32| {
                            let b = (bg >> s) & 0xff;
                            ((px >> s) & 0xff) + b * (255 - a) / 255
                        };
                        sheet[(y * w * 5 + k as u32 * w + x) as usize] =
                            0xff00_0000 | mix(16) << 16 | mix(8) << 8 | mix(0);
                    }
                }
            }
            let image = Image {
                pixels: sheet,
                width: w * 5,
                height: h,
            };
            let name = if dark {
                "crumb-icons-dark"
            } else {
                "crumb-icons-light"
            };
            write_png(&PathBuf::from(dir).join(format!("{name}.png")), &image).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_found_update_shows_in_the_status_bar_and_the_setting_turns_checks_off() {
    let dir = sample_folder("status-update");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let has_update = |app: &App| {
        app.hits
            .status
            .iter()
            .any(|(_, i)| *i == StatusItem::Update)
    };
    assert!(!has_update(&app));

    // 后台检查找到了新版本：状态栏上有可以点的提示；收起后不再显示。
    *app.link.shared.update.borrow_mut() = Some("0.1.400".into());
    paint(&mut app);
    assert!(has_update(&app));
    app.open_status_menu(StatusItem::Update);
    assert!(app.overlays.context_menu.is_none());
    *app.link.shared.update.borrow_mut() = None;
    paint(&mut app);
    assert!(!has_update(&app));

    // 定时检查默认开着，设置里可以关掉。
    assert!(app.switch_on(Setting::CheckUpdates));
    app.settings_toggle(Setting::CheckUpdates);
    assert_eq!(app.config.update_auto_check, Some(false));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_update_button_shows_each_step_of_the_update() {
    use crate::plinth::UpdateState;
    let dir = sample_folder("status-update-steps");
    let mut app = app_with(&dir.join("short.rs"), false);
    *app.link.shared.update.borrow_mut() = Some("0.1.560".into());
    let button = |app: &mut App| {
        paint(app);
        let rect = (app.hits.status.iter())
            .find(|(_, i)| *i == StatusItem::Update)
            .unwrap()
            .0;
        app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let tip = crate::view::tests::tooltip(app).unwrap().1;
        (rect.w, tip)
    };
    let set = |app: &mut App, state| *app.link.shared.update_state.borrow_mut() = state;

    // 找到新版本：按钮上只写「更新」，版本号在悬停提示里。
    let (found, tip) = button(&mut app);
    assert!(tip.contains("0.1.560"), "{tip}");

    // 下载中：按钮上是百分比，从个位数到 100% 宽度不变；提示里有版本号和百分比。
    set(&mut app, UpdateState::Downloading("0.1.560".into(), 5));
    let (five, tip) = button(&mut app);
    assert!(tip.contains("0.1.560") && tip.contains("5%"), "{tip}");
    set(&mut app, UpdateState::Downloading("0.1.560".into(), 100));
    assert_eq!(button(&mut app).0, five);

    // 装好了：按钮写「重新启动」，比「更新」宽。
    set(&mut app, UpdateState::Ready("0.1.560".into()));
    let (ready, tip) = button(&mut app);
    assert!(ready > found && tip.contains("0.1.560"), "{tip}");

    // 失败：按钮写「重试」，原因在提示里。
    set(&mut app, UpdateState::InstallFailed("网络连接中断".into()));
    let (_, tip) = button(&mut app);
    assert!(tip.contains("网络连接中断"), "{tip}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 截图：状态栏上的更新按钮。
///
/// 依次截取：找到新版本、悬停在按钮上、从「更新」变成百分比的途中（120 ms）、下载到 42%、
/// 装好了、失败了；深色配色下再截找到新版本和下载中。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_update_button() {
    use crate::plinth::UpdateState;
    for dark in [false, true] {
        let dir = sample_folder("status-update-shot");
        let mut app = app_with(&dir.join("short.rs"), dark);
        let tag = if dark { "dark" } else { "light" };
        *app.link.shared.update.borrow_mut() = Some("0.1.560".into());
        shoot(&mut app, &format!("update-{tag}-found"));
        let set = |app: &mut App, state| *app.link.shared.update_state.borrow_mut() = state;
        set(&mut app, UpdateState::Downloading("0.1.560".into(), 42));
        shoot(&mut app, &format!("update-{tag}-downloading"));
        if !dark {
            set(&mut app, UpdateState::Found("0.1.560".into()));
            paint(&mut app);
            let rect = (app.hits.status.iter())
                .find(|(_, i)| *i == StatusItem::Update)
                .unwrap()
                .0;
            app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            shoot(&mut app, "update-light-hover");
            app.on_mouse_move(10.0, 10.0);
            app.status.motion.animate_without_window = true;
            set(&mut app, UpdateState::Downloading("0.1.560".into(), 0));
            paint(&mut app);
            app.status.motion.freeze(Duration::from_millis(120));
            shoot(&mut app, "update-light-to-progress-120");
            app.status.motion.freeze(STATUS_SLIDE);
            app.status.motion.settle();
            app.status.motion.animate_without_window = false;
            set(&mut app, UpdateState::Ready("0.1.560".into()));
            shoot(&mut app, "update-light-ready");
            set(&mut app, UpdateState::InstallFailed("网络连接中断".into()));
            shoot(&mut app, "update-light-failed");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 没有系统菜单时（macOS 以外的平台，以及没有窗口的测试中）目录菜单画在窗口中：和系统菜单一样
/// 列出该段的目录，打勾的当前文件（或通往它的目录）尽量对准被点击的段，文字和段的文字对齐；子目录
/// 停留时才读出内容展开；选中文件打开它。
#[test]
fn the_folder_menu_is_drawn_in_the_window_without_a_system_menu() {
    use crate::app::PopupRow;
    use winit::keyboard::{Key, NamedKey};

    let dir = search_folder("breadcrumb-popup");
    std::fs::create_dir_all(dir.join("src/nested")).unwrap();
    std::fs::write(dir.join("src/nested/deep.rs"), "fn deep() {}\n").unwrap();
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let main = root.join("src/main.rs");
    app.open_path(&main);
    paint(&mut app);

    // 点 `main.rs` 一段：列出 `src` 的内容，目录在前、文件在后，`main.rs` 打勾。
    let (crumb, _) = app.hits.crumbs[2];
    click(&mut app, (crumb.x + 4.0, crumb.y + crumb.h / 2.0));
    paint(&mut app);
    let level = app.popup().expect("窗口内的目录菜单").levels[0].clone();
    let names: Vec<String> = (level.rows.iter())
        .map(|row| match row {
            PopupRow::Entry {
                name, dir, checked, ..
            } => format!(
                "{name}{}{}",
                if *dir { "/" } else { "" },
                if *checked { " ✓" } else { "" }
            ),
            PopupRow::Separator => "—".into(),
            _ => "?".into(),
        })
        .collect();
    assert_eq!(names, ["nested/", "—", "config.rs", "main.rs ✓"]);
    // 打勾的一项是最后一项：对准状态栏会伸出窗口，整个菜单往上挪，留在窗口中。
    assert_eq!(level.rect.x + crate::app::POPUP_TEXT_X, crumb.x);
    assert!(level.rect.bottom() <= app.layout.window.bottom());
    assert!(level.row_rects[3].bottom() > crumb.y - 24.0);

    // 停在子目录上：展开它的内容；点中间的文件打开它，菜单关掉。
    let nested = level.row_rects[0];
    app.on_mouse_move(nested.x + 20.0, nested.y + nested.h / 2.0);
    paint(&mut app);
    let sub = app.popup().unwrap().levels[1].clone();
    assert!(
        matches!(&sub.rows[..], [PopupRow::Entry { name, dir: false, .. }] if name == "deep.rs")
    );
    let deep = sub.row_rects[0];
    click(&mut app, (deep.x + 20.0, deep.y + deep.h / 2.0));
    assert!(app.popup().is_none());
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(root.join("src/nested/deep.rs").as_path())
    );

    // 键盘：↓ 移到下一项，→ 展开目录，↩ 打开文件。
    let (crumb, _) = app.hits.crumbs[0];
    click(&mut app, (crumb.x + 4.0, crumb.y + crumb.h / 2.0));
    paint(&mut app);
    let press = |app: &mut App, key: NamedKey| {
        app.popup_logical_key(&Key::Named(key));
        paint(app);
    };
    press(&mut app, NamedKey::ArrowDown);
    let first = app.popup().unwrap().levels[0].hover;
    assert!(matches!(
        &app.popup().unwrap().levels[0].rows[first.unwrap()],
        PopupRow::Entry { dir: true, .. }
    ));
    press(&mut app, NamedKey::Escape);
    assert!(app.popup().is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 截图：状态栏右侧各项的过渡。
///
/// 依次截取：未打开文件时；打开文件后各项出现途中（60 ms、120 ms）；选中文字后光标位置一项
/// 变宽、新文字淡入的途中（160 ms）。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_status_motion() {
    let dir = sample_folder("status-motion");
    let path = dir.join("notes.txt");
    std::fs::write(&path, "hello world\n".repeat(40)).unwrap();
    let mut app = app_with(&dir, false);
    app.status.motion.animate_without_window = true;
    shoot(&mut app, "status-motion-empty");

    app.open_path(&path);
    paint(&mut app);
    for ms in [60, 120] {
        app.status.motion.freeze(Duration::from_millis(ms));
        shoot(&mut app, &format!("status-motion-enter-{ms}"));
    }
    app.status.motion.freeze(STATUS_SLIDE);
    app.status.motion.settle();

    app.select(0, 300);
    paint(&mut app);
    app.status.motion.freeze(Duration::from_millis(160));
    shoot(&mut app, "status-motion-select-160");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 提示条记着种类，到期淡出时仍是那一种；隐藏状态栏时临时消息改用提示条，是一般的信息。
#[test]
fn notices_keep_their_kind() {
    use crate::app::NoticeKind;
    let dir = sample_folder("notice-kinds");
    let mut app = app_with(&dir.join("short.rs"), false);
    for kind in [
        NoticeKind::Info,
        NoticeKind::Done,
        NoticeKind::Warning,
        NoticeKind::Error,
    ] {
        app.notify(kind, "无法保存「short.rs」：磁盘已满");
        paint(&mut app);
        assert_eq!(app.notice.kind, kind);
        assert!(app.hits.notice_card.is_some());
    }
    app.notice.until = Some(web_time::Instant::now());
    app.tick();
    let ghost = app.notice.leaving.as_ref().map(|g| g.kind);
    assert!(ghost.is_none() || ghost == Some(NoticeKind::Error));

    app.config.status_bar = Some(false);
    app.flash("已复制路径");
    assert_eq!(app.notice.kind, NoticeKind::Info);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicking_words_zoom_and_backlinks_status_pills_opens_expected_targets() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use crate::app::{OutlineMode, OutlineTarget, SidebarView, StatusItem, StatusKey};

    let dir = sample_folder("status-words-zoom-backlinks");
    std::fs::write(dir.join("target.md"), "# Target\n\nBody text here.\n").unwrap();
    std::fs::write(dir.join("linker.md"), "# Linker\n\nSee [[target]].\n").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.status_bar = Some(true);
    app.open_path(&dir.join("target.md"));
    app.track_words();
    app.set_zoom(125);
    app.ensure_note_links();
    for _ in 0..100 {
        app.poll_note_links();
        if app.note_links.index.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    paint(&mut app);

    let entries = app.status.motion.entries();
    assert!(entries.iter().any(|(k, _)| *k == StatusKey::Words));
    assert!(
        entries
            .iter()
            .any(|(k, text)| *k == StatusKey::Zoom && *text == "125%")
    );
    assert!(entries.iter().any(|(k, _)| *k == StatusKey::Backlinks));

    app.open_status_menu(StatusItem::Words);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::WordCountUnit)
    );

    app.open_status_menu(StatusItem::Zoom);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(&MenuTarget::Zoom)
    );
    assert!(app.menu_checked(MenuCommand::ZoomPercent(125)));

    app.open_status_menu(StatusItem::Backlinks);
    assert_eq!(app.panels.sidebar.view, SidebarView::Outline);
    assert_eq!(app.panels.outline.mode, OutlineMode::Backlinks);
    paint(&mut app);
    assert_eq!(app.panels.outline.backlinks.len(), 1);
    app.press_outline(OutlineTarget::Backlink(0));
    assert_eq!(
        app.editor
            .active()
            .and_then(|d| d.path.as_deref())
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str()),
        Some("linker.md")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 截取四种提示条：信息、完成、警告、出错，浅色与深色各一组。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_notice_kinds() {
    use crate::app::NoticeKind;
    for dark in [false, true] {
        let dir = sample_folder("notice-kinds-shot");
        let mut app = app_with(&dir.join("short.rs"), dark);
        let tag = if dark { "dark" } else { "light" };
        for (kind, name, message) in [
            (NoticeKind::Info, "info", "不同主机之间不能移动，已改为复制"),
            (NoticeKind::Done, "done", "已下载「short.rs」"),
            (
                NoticeKind::Warning,
                "warning",
                "仓库中更改的文件过多，仅显示前 5000 个",
            ),
            (NoticeKind::Error, "error", "无法保存「short.rs」：磁盘已满"),
        ] {
            app.notify(kind, message);
            app.notice.entering = None;
            shoot(&mut app, &format!("notice-{tag}-{name}"));
        }
    }
}
