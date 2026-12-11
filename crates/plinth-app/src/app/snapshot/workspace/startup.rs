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
        editor.documents[0].path.as_deref(),
        Some(canon_note.as_path())
    );

    // 2. RestoreFilesAndFolders with empty saved tabs leaves documents empty so Library Home opens.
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
        Some(&plinth_editor::Reading::Library)
    );

    // 3. RestoreFolders: reopens folder without saved file tabs, leaving Home when no dirty backup exists.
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
    folders_only.ensure_default_home_tab();
    assert_eq!(
        folders_only
            .editor
            .active()
            .and_then(|d| d.reading.as_ref()),
        Some(&plinth_editor::Reading::Library)
    );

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

    // 4. NewFile without default_file_location opens blank draft without workspace.
    let new_file_cfg = Config {
        startup_behavior: Some(StartupBehavior::NewFile),
        ..Config::default()
    };
    let mut draft_editor = Editor::default();
    crate::open_launch_targets(&mut draft_editor, &empty_args, &new_file_cfg, &state, None);
    assert!(draft_editor.workspace.is_none());
    assert_eq!(draft_editor.documents.len(), 1);
    assert!(draft_editor.documents[0].path.is_none());

    // 5. NewFile with default_file_location opens that folder + a blank draft.
    let new_file_with_dir_cfg = Config {
        startup_behavior: Some(StartupBehavior::NewFile),
        default_file_location: Some(canon_default.to_string_lossy().into_owned()),
        ..Config::default()
    };
    let mut default_loc_editor = Editor::default();
    crate::open_launch_targets(
        &mut default_loc_editor,
        &empty_args,
        &new_file_with_dir_cfg,
        &state,
        None,
    );
    assert_eq!(default_loc_editor.root(), Some(canon_default.as_path()));
    assert_eq!(default_loc_editor.documents.len(), 1);
    assert!(default_loc_editor.documents[0].path.is_none());

    // 6. Legacy restore_folder: false falls back to NewFile.
    let legacy_cfg = Config {
        restore_folder: Some(false),
        ..Config::default()
    };
    let mut legacy_editor = Editor::default();
    crate::open_launch_targets(&mut legacy_editor, &empty_args, &legacy_cfg, &state, None);
    assert!(legacy_editor.workspace.is_none());
    assert_eq!(legacy_editor.documents.len(), 1);
    assert!(legacy_editor.documents[0].path.is_none());

    // 7. Explicit CLI target overrides NewFile startup behavior.
    let cli_args = crate::cli::parse([canon_note.clone().into_os_string()]).unwrap();
    let mut cli_editor = Editor::default();
    crate::open_launch_targets(&mut cli_editor, &cli_args, &new_file_cfg, &state, None);
    assert_eq!(cli_editor.root(), Some(canon_ws.as_path()));
    assert!(
        cli_editor
            .documents
            .iter()
            .any(|doc| doc.path.as_deref() == Some(canon_note.as_path()))
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn draft_sidebar_open_memory_persists_across_launches() {
    use plinth_config::{Config, StartupBehavior};

    let dir = search_folder("draft-sidebar-memory");
    let mut app = blank_app(false);
    let empty_args = crate::cli::Args::default();
    let new_file_cfg = Config {
        startup_behavior: Some(StartupBehavior::NewFile),
        ..Config::default()
    };
    crate::open_launch_targets(
        &mut app.editor,
        &empty_args,
        &new_file_cfg,
        &app.state,
        None,
    );
    app.restore_sidebar_for_window();
    assert!(!app.panels.sidebar.visible);
    assert_eq!(app.state.draft_sidebar_open, None);

    // Toggling sidebar in folderless draft mode records `draft_sidebar_open = Some(true)`.
    app.toggle_sidebar();
    assert!(app.panels.sidebar.visible);
    assert_eq!(app.state.draft_sidebar_open, Some(true));

    // Subsequent draft launch restores the open sidebar.
    let mut relaunched_open = blank_app(false);
    relaunched_open.state = app.state.clone();
    crate::open_launch_targets(
        &mut relaunched_open.editor,
        &empty_args,
        &new_file_cfg,
        &relaunched_open.state,
        None,
    );
    relaunched_open.restore_sidebar_for_window();
    assert!(relaunched_open.panels.sidebar.visible);

    // Closing the sidebar persists `draft_sidebar_open = Some(false)`, overriding auto-outline.
    relaunched_open.toggle_sidebar();
    assert!(!relaunched_open.panels.sidebar.visible);
    assert_eq!(relaunched_open.state.draft_sidebar_open, Some(false));

    let mut relaunched_closed = blank_app(false);
    relaunched_closed.state = relaunched_open.state.clone();
    relaunched_closed.state.sidebar_outline = true;
    crate::open_launch_targets(
        &mut relaunched_closed.editor,
        &empty_args,
        &new_file_cfg,
        &relaunched_closed.state,
        None,
    );
    relaunched_closed.restore_sidebar_for_window();
    assert!(!relaunched_closed.panels.sidebar.visible);

    // Verify picker default_file_location helper and Pick::DefaultFileLocation callback.
    assert_eq!(relaunched_closed.default_file_location_dir(), None);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let canon_dir = plinth_config::files::canonicalize(&dir).unwrap();
        relaunched_closed.on_picked(crate::app::Pick::DefaultFileLocation, Some(dir.clone()));
        assert_eq!(
            relaunched_closed.config.default_file_location.as_deref(),
            Some(canon_dir.to_string_lossy().as_ref())
        );
        assert_eq!(
            relaunched_closed.default_file_location_dir(),
            Some(canon_dir)
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folderless_session_persists_and_restores_standalone_files_at_launch() {
    use plinth_config::{Config, State};
    use plinth_editor::Editor;

    let base = search_folder("folderless-session-restore");
    std::fs::create_dir_all(&base).unwrap();
    let note = base.join("standalone.md");
    std::fs::write(&note, "# Standalone\n").unwrap();
    let canon_note = plinth_config::files::canonicalize(&note).unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&canon_note);
    app.save_session();

    let saved = app.state.clone();
    let serialized = State::parse(&saved.to_json());
    assert!(serialized.last.is_none());
    assert!(serialized.folderless_session.is_some());

    let mut editor = Editor::default();
    let (problems, _) = crate::open_launch_targets(
        &mut editor,
        &crate::cli::Args::default(),
        &Config::default(),
        &serialized,
        None,
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert!(editor.root().is_none());
    assert_eq!(
        editor.documents.first().and_then(|d| d.path.as_deref()),
        Some(canon_note.as_path())
    );

    let _ = std::fs::remove_dir_all(&base);
}
