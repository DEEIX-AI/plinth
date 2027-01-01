use super::*;
use plinth_config::Tab;

#[test]
fn startup_behavior_controls_launch_targets_and_default_folder() {
    use plinth_config::{Config, Session, StartupBehavior, State};
    use plinth_editor::Editor;

    let base = search_folder("startup-behavior");
    let ws = base.join("ws");
    let default_dir = base.join("default-dir");
    let backup = base.join("backups");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&default_dir).unwrap();
    std::fs::create_dir_all(&backup).unwrap();

    let saved_note = ws.join("saved.md");
    std::fs::create_dir(ws.join("other")).unwrap();
    std::fs::write(&saved_note, "# Saved Note\n").unwrap();
    let canon_ws = plinth_config::files::canonicalize(&ws).unwrap();
    let canon_note = plinth_config::files::canonicalize(&saved_note).unwrap();
    let canon_default = plinth_config::files::canonicalize(&default_dir).unwrap();

    let mut state = State::default();
    state.register_notebook(&canon_ws);
    state.last = Some(canon_ws.clone());
    state.set_session(Session {
        folder: canon_ws.clone(),
        tabs: vec![Tab::File(canon_note.clone())],
        expanded_folders: vec![canon_ws.join("other")],
        active: Some(0),
        ..Session::default()
    });

    let empty_args = crate::cli::Args::default();

    // 1. Default (RestoreFilesAndFolders): restores last folder and saved files.
    let mut editor = Editor::default();
    let (problems, _) = crate::open_launch_targets(
        &mut editor,
        &empty_args,
        &Config::default(),
        &state,
        Some(&backup),
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(editor.root(), Some(canon_ws.as_path()));
    assert_eq!(editor.documents.len(), 1);
    assert_eq!(
        editor.workspace.as_ref().unwrap().expanded_folders(),
        [canon_ws.join("other")]
    );
    assert_eq!(
        editor.documents[0].path.as_deref(),
        Some(canon_note.as_path())
    );

    // Opening the folder explicitly restores its tree, without opening saved tabs.
    let args = crate::cli::parse([canon_ws.clone().into_os_string()]).unwrap();
    let mut explicit = Editor::default();
    crate::open_launch_targets(&mut explicit, &args, &Config::default(), &state, None);
    assert!(explicit.documents.is_empty());
    assert_eq!(
        explicit.workspace.unwrap().expanded_folders(),
        [canon_ws.join("other")]
    );

    // 2. RestoreFilesAndFolders with empty saved tabs leaves documents empty so the new tab opens.
    let mut empty_tabs_state = state.clone();
    empty_tabs_state.set_session(Session {
        folder: canon_ws.clone(),
        tabs: Vec::new(),
        ..Session::default()
    });
    let mut home_app = blank_app(false);
    home_app.panels.sidebar.legacy_chrome = false;
    home_app.state = empty_tabs_state.clone();
    crate::open_launch_targets(
        &mut home_app.editor,
        &empty_args,
        &Config::default(),
        &home_app.state,
        Some(&backup),
    );
    assert!(home_app.editor.documents.is_empty());
    home_app.ensure_default_home_tab();
    assert_eq!(
        home_app.editor.active().and_then(|d| d.reading.as_ref()),
        Some(&plinth_editor::Reading::NewTab)
    );

    // 3. RestoreFolders: reopens folder without saved file tabs, showing the new tab when no dirty backup exists.
    let restore_folders_cfg = Config {
        startup_behavior: Some(StartupBehavior::RestoreFolders),
        ..Config::default()
    };
    let mut folders_only = blank_app(false);
    folders_only.panels.sidebar.legacy_chrome = false;
    folders_only.state = state.clone();
    crate::open_launch_targets(
        &mut folders_only.editor,
        &empty_args,
        &restore_folders_cfg,
        &folders_only.state,
        Some(&backup),
    );
    assert_eq!(folders_only.editor.root(), Some(canon_ws.as_path()));
    assert!(folders_only.editor.documents.is_empty());
    assert_eq!(
        folders_only
            .editor
            .workspace
            .as_ref()
            .unwrap()
            .expanded_folders(),
        [canon_ws.join("other")]
    );
    folders_only.ensure_default_home_tab();
    assert_eq!(
        folders_only
            .editor
            .active()
            .and_then(|d| d.reading.as_ref()),
        Some(&plinth_editor::Reading::NewTab)
    );

    // 半写入的临时文件不是可恢复草稿，也不应改变单文件打开方式。
    let store = plinth_editor::backup::Backups::new(&backup, Some(&canon_ws));
    std::fs::create_dir_all(store.dir()).unwrap();
    let partial = store.dir().join("draft.tmp");
    std::fs::write(&partial, "incomplete").unwrap();
    std::fs::write(store.dir().join(".DS_Store"), "metadata").unwrap();
    let direct_args = crate::cli::parse([canon_note.clone().into_os_string()]).unwrap();
    let mut single = Editor::default();
    crate::open_launch_targets(
        &mut single,
        &direct_args,
        &Config::default(),
        &state,
        Some(&backup),
    );
    assert!(single.root().is_none());
    assert!(partial.exists());

    // RestoreFolders still restores hot-exit untitled backups when present.
    let mut dirty_app = app_with(&canon_note, false);
    dirty_app.config.auto_save = Some(plinth_config::AutoSave::Off);
    dirty_app.backup.root = Some(backup.clone());
    dirty_app.new_file();
    dirty_app.run(Command::Insert("hot exit draft".into()));
    dirty_app.finish_live_edit();
    dirty_app.request_quit();
    dirty_app.save_session();
    let dirty_state = dirty_app.state.clone();
    drop(dirty_app);

    // 指定单篇文件也不能绕过工作区中尚未恢复的草稿。
    let mut direct = Editor::default();
    crate::open_launch_targets(
        &mut direct,
        &direct_args,
        &Config::default(),
        &dirty_state,
        Some(&backup),
    );
    assert_eq!(direct.root(), Some(canon_ws.as_path()));
    assert!(
        direct
            .documents
            .iter()
            .any(|doc| doc.is_dirty() && doc.path.is_none())
    );

    let mut restored_hot_exit = Editor::default();
    let (_, _) = crate::open_launch_targets(
        &mut restored_hot_exit,
        &empty_args,
        &restore_folders_cfg,
        &dirty_state,
        Some(&backup),
    );
    assert_eq!(restored_hot_exit.root(), Some(canon_ws.as_path()));
    assert!(restored_hot_exit.documents.iter().any(|doc| {
        doc.path.is_none()
            && doc
                .text()
                .rope()
                .is_some_and(|r| r.to_string().contains("hot exit draft"))
    }));
    assert!(
        !restored_hot_exit
            .documents
            .iter()
            .any(|doc| doc.path.as_deref() == Some(canon_note.as_path()))
    );

    // 单文件自身也有草稿时，无关的工作区草稿不能让用户看到旧的磁盘内容。
    drop(super::session::folderless_draft(
        &backup,
        &canon_note,
        "local draft ",
    ));
    let mut recovered = Editor::default();
    crate::open_launch_targets(
        &mut recovered,
        &direct_args,
        &Config::default(),
        &dirty_state,
        Some(&backup),
    );
    assert!(recovered.active().unwrap().is_dirty());
    assert_eq!(
        recovered
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap(),
        "local draft # Saved Note\n"
    );

    // 4. Show the start page without creating a draft or opening a workspace.
    let config_path = base.join("config.json");
    std::fs::write(&config_path, r#"{"editor":{"startupBehavior":"new-file"}}"#).unwrap();
    let (start_cfg, warnings) = Config::load_from(&config_path);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        start_cfg.effective_startup_behavior(),
        StartupBehavior::StartPage
    );
    let mut start_editor = Editor::default();
    crate::open_launch_targets(&mut start_editor, &empty_args, &start_cfg, &state, None);
    assert!(start_editor.workspace.is_none());
    assert!(start_editor.documents.is_empty());

    // 5. The start page can open the default folder in the sidebar.
    let start_with_dir_cfg = Config {
        startup_behavior: Some(StartupBehavior::StartPage),
        default_file_location: Some(canon_default.to_string_lossy().into_owned()),
        ..Config::default()
    };
    let mut default_loc_editor = Editor::default();
    crate::open_launch_targets(
        &mut default_loc_editor,
        &empty_args,
        &start_with_dir_cfg,
        &state,
        None,
    );
    assert_eq!(default_loc_editor.root(), Some(canon_default.as_path()));
    assert!(default_loc_editor.documents.is_empty());

    // 6. Legacy restore_folder: false falls back to the start page.
    let legacy_cfg = Config {
        restore_folder: Some(false),
        ..Config::default()
    };
    let mut legacy_editor = Editor::default();
    crate::open_launch_targets(&mut legacy_editor, &empty_args, &legacy_cfg, &state, None);
    assert!(legacy_editor.workspace.is_none());
    assert!(legacy_editor.documents.is_empty());

    // 7. Explicit CLI target overrides the start page.
    let cli_args = crate::cli::parse([canon_note.clone().into_os_string()]).unwrap();
    let mut cli_editor = Editor::default();
    crate::open_launch_targets(&mut cli_editor, &cli_args, &start_cfg, &state, None);
    assert!(cli_editor.root().is_none());
    let mut workspace_editor = Editor::default();
    let config = Config {
        external_file_open: Some(plinth_config::ExternalFileOpen::NewWindow),
        ..start_cfg.clone()
    };
    crate::open_launch_targets(&mut workspace_editor, &cli_args, &config, &state, None);
    assert_eq!(workspace_editor.root(), Some(canon_ws.as_path()));
    assert!(
        cli_editor
            .documents
            .iter()
            .any(|doc| doc.path.as_deref() == Some(canon_note.as_path()))
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn initial_setup_is_resumable_and_uses_start_page_hits() {
    use crate::app::{SetupAction::*, SetupPage, StartAction::Setup};
    // Language is process-wide. Exercise the switch away from the default in a child.
    if std::env::var_os("PLINTH_TEST_SETUP_EN").is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                concat!(
                    module_path!(),
                    "::initial_setup_is_resumable_and_uses_start_page_hits"
                )
                .split_once("::")
                .unwrap()
                .1,
            ])
            .env("PLINTH_TEST_SETUP_EN", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("1 passed"),
            "{stdout} {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.state = Default::default();
    app.note_version(true);
    assert_eq!(app.setup_page(), Some(SetupPage::Appearance));
    app.state = plinth_config::State::parse(&app.state.to_json());
    app.setup = None;
    app.note_version(false);
    assert_eq!(app.setup_page(), None);
    app.note_version(true);
    app.relayout();
    if std::env::var_os("PLINTH_TEST_SETUP_EN").is_some() {
        app.run_setup(Language(plinth_i18n::LocaleChoice::Fixed(
            plinth_i18n::Locale::EnUs,
        )));
        assert_eq!(plinth_i18n::locale(), plinth_i18n::Locale::EnUs);
        app.run_setup(Theme(plinth_config::ThemeChoice::Dark));
        assert!(app.palette.dark);
        shoot(&mut app, "setup-dark");
    } else {
        shoot(&mut app, "setup-appearance");
    }
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(380., 410., SCALE);
    app.measure_fonts();
    app.relayout();
    shoot(
        &mut app,
        &format!("setup-small-{}", plinth_i18n::locale().tag()),
    );
    assert!(
        app.hits.start.entries().all(|(r, action)| app
            .hits
            .start
            .at(r.x + r.w / 2., r.y + r.h / 2.)
            == Some(action))
    );
    let press = |app: &mut App, action| {
        let row = app.hits.start.rect_of(&Setup(action)).unwrap();
        click(app, (row.x + row.w * 0.5, row.y + row.h * 0.5));
        paint(app);
    };
    press(&mut app, Style(1));
    assert_eq!(
        app.theme.active.meta.id,
        plinth_theme::builtin_themes()[1].meta.id
    );
    press(&mut app, Size(Some(18)));
    assert_eq!(app.markdown_base_size(), 18.);
    press(&mut app, Size(None));
    assert_eq!(app.config.markdown_font_size, None);
    press(&mut app, Next);
    shoot(
        &mut app,
        &format!("setup-workspace-{}", plinth_i18n::locale().tag()),
    );
    app.on_picked(Pick::OpenFolder, None);
    assert_eq!(app.setup_page(), Some(SetupPage::Workspace));
    press(&mut app, Back);
    press(&mut app, Next);
    press(&mut app, Write);
    assert!(app.editor.active().is_some());
    assert!(app.editor.root().is_none());
    assert!(!app.state.setup_pending);
}

#[test]
fn initial_setup_only_creates_a_workspace_when_requested() {
    use crate::app::SetupAction::*;
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.state.version = Some("0.0.1".into());
    app.note_version(true);
    assert_eq!(app.setup_page(), None);
    app.state = Default::default();
    app.note_version(true);
    app.run_setup(Next);
    assert!(app.editor.root().is_none());
    app.run_setup(Personal);
    assert!(app.editor.root().unwrap().join("Welcome.md").is_file());
    assert!(!app.state.setup_pending);
}

#[test]
fn initial_setup_skip_and_existing_folder_leave_no_sample() {
    use crate::app::SetupAction::*;
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.state = Default::default();
    app.note_version(true);
    app.run_setup(Skip);
    app.note_version(true);
    assert!(app.is_start_home());
    assert_eq!(app.setup_page(), None);
    app.state = Default::default();
    app.note_version(true);
    app.run_setup(Next);
    let dir = empty_folder("setup-existing");
    app.on_picked(Pick::OpenFolder, Some(dir.clone()));
    assert_eq!(
        app.editor.root(),
        Some(plinth_config::files::canonicalize(&dir).unwrap().as_path())
    );
    assert!(!app.state.setup_pending);
    assert!(!dir.join("Welcome.md").exists());
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}
