//! [`State`] 的测试：多进程读改写、容错读入、徽章颜色、现场与工具选择的记录。

use super::*;

#[test]
fn several_windows_keep_each_others_changes() {
    let dir = std::env::temp_dir().join(format!("plinth-state-merge-{}", std::process::id()));
    let path = dir.join("state.json");
    let (x, y) = (Path::new("/p/x"), Path::new("/p/y"));

    // 模拟两个进程先后读改写同一个文件：第一个记下 X 的现场与书签，第二个打开 Y。
    let (_, ok) = State::update(&path, |s| s.remember(x));
    ok.unwrap();
    let (_, ok) = State::update(&path, |s| {
        s.set_session(Session {
            folder: x.to_path_buf(),
            bookmarks: vec![(x.join("a.rs"), vec![3])],
            ..Session::default()
        });
    });
    ok.unwrap();
    let (_, ok) = State::update(&path, |s| {
        s.remember(y);
        s.last = Some(y.to_path_buf());
    });
    ok.unwrap();

    // 每次写入前重新读取，因此两次修改都保留在文件中。
    let state = State::load_from(&path);
    assert_eq!(state.recent, [y, x]);
    assert_eq!(state.session_for(x).unwrap().bookmarks.len(), 1);
    assert_eq!(state.last.as_deref(), Some(y));
    let _ = std::fs::remove_dir_all(&dir);
}

fn sample() -> State {
    let mut state = State {
        recent: vec![PathBuf::from("/a/项目"), PathBuf::from("/b")],
        recent_files: vec![
            PathBuf::from("/a/项目/main.rs"),
            PathBuf::from("/c/笔记.md"),
        ],
        readonly_files: [PathBuf::from("/a/项目/main.rs")].into(),
        recent_note_edits: vec![PathBuf::from("/b/摘录.md"), PathBuf::from("/c/笔记.md")],
        note_favorites: vec![PathBuf::from("/c/笔记.md"), PathBuf::from("/b/摘录.md")],
        home_tab_order: vec!["favorites".into(), "recent".into(), "documents".into()],
        note_property_schema: BTreeMap::from([("/b".into(), Json::Object(BTreeMap::new()))]),
        notebook_workspaces: Vec::new(),
        pinned_folders: vec![std::env::temp_dir().join("项目")],
        folderless_session: None,
        sessions: vec![
            Session {
                folder: PathBuf::from("/a/项目"),
                tabs: vec![
                    Tab::File(PathBuf::from("/a/项目/main.rs")),
                    Tab::Untitled("untitled-1f".into()),
                    Tab::File(PathBuf::from("/a/项目/lib.rs")),
                ],
                active: Some(2),
                bookmarks: vec![(PathBuf::from("/a/项目/main.rs"), vec![0, 41])],
                outline: vec![(
                    PathBuf::from("/a/项目/README.md"),
                    vec!["安装".into(), "用法\u{1f}配置".into()],
                )],
                folds: vec![(PathBuf::from("/a/项目/README.md"), vec![(0, 12), (3, 7)])],
                pdf_places: vec![(PathBuf::from("/a/项目/手册.pdf"), (12, 0.375))],
                book_places: vec![(PathBuf::from("/a/项目/小说.epub"), (340, 0.5))],
                terminal: Some(TerminalSession {
                    tabs: vec![PathBuf::from("/a/项目"), PathBuf::from("/a/项目/src")],
                    names: vec![String::new(), "服务".into()],
                    shells: vec![String::new(), "/bin/bash".into()],
                    active: 1,
                    open: true,
                    height: 320.0,
                    width: 0.0,
                    maximized: true,
                }),
                folders: vec![PathBuf::from("/tmp/extra"), PathBuf::from("/tmp/另一个")],
                name: Some("后端组".into()),
                readonly: vec![PathBuf::from("/a/项目/main.rs")],
                readonly_drafts: vec![1],
                sidebar: Default::default(),
                readonly_all: true,
                encodings: vec![(PathBuf::from("/a/项目/main.rs"), "GB18030".into())],
                text_scrolls: Vec::new(),
                markdown_views: Default::default(),
                sidebar_hidden: true,
                right_sidebar_open: true,
                manual_sort: true,
                manual_orders: vec![(
                    PathBuf::from("/a/项目"),
                    vec!["lib.rs".into(), "main.rs".into()],
                )],
                expanded_folders: vec![PathBuf::from("/a/项目")],
                pinned_notes: vec![PathBuf::from("/a/项目/README.md")],
                pinned_tabs: vec![0, 2],
                window: Some(WindowFrame {
                    position: Some((0.0, 25.0)),
                    width: 1440.0,
                    height: 875.0,
                    scale: 2.0,
                    maximized: true,
                }),
                panes: Some(SessionPanes {
                    tree: PaneNode::Split {
                        column: false,
                        share: 0.25,
                        first: Box::new(PaneNode::Pane(0)),
                        second: Box::new(PaneNode::Pane(1)),
                    },
                    panes: vec![
                        SessionPane {
                            tabs: vec![0],
                            active: Some(0),
                        },
                        SessionPane {
                            tabs: vec![1, 0],
                            active: None,
                        },
                    ],
                    focused: 1,
                }),
            },
            Session {
                folder: PathBuf::from("/b"),
                tabs: vec![Tab::File(PathBuf::from("/b/x"))],
                active: None,
                bookmarks: Vec::new(),
                outline: Vec::new(),
                folds: Vec::new(),
                pdf_places: Vec::new(),
                book_places: Vec::new(),
                terminal: None,
                folders: Vec::new(),
                name: None,
                readonly: Vec::new(),
                encodings: Vec::new(),
                text_scrolls: Vec::new(),
                markdown_views: Default::default(),
                readonly_drafts: vec![],
                sidebar: Default::default(),
                readonly_all: false,
                sidebar_hidden: false,
                right_sidebar_open: false,
                manual_sort: false,
                manual_orders: Vec::new(),
                expanded_folders: Vec::new(),
                pinned_notes: Vec::new(),
                pinned_tabs: Vec::new(),
                window: None,
                panes: None,
            },
        ],
        last: Some(PathBuf::from("/a/项目")),
        others: vec![PathBuf::from("/b")],
        commit_tree: true,
        commit_sort: "status".into(),
        commit_all_repositories: Some(true),
        log_branches: Some(false),
        log_columns: Some(vec!["date".into(), "hash".into()]),
        commit_messages: vec!["修复登录\n\n说明".into(), "first".into()],
        commit_check_todo: true,
        commit_reformat: true,
        sign_off_repos: vec![PathBuf::from("/a/项目")],
        pdf_thumbnails_hidden: true,
        markdown_toc_pinned: true,
        markdown_folded_headings: BTreeMap::from([(
            PathBuf::from("/a/项目/README.md"),
            vec!["h2:0:安装".into()],
        )]),
        sidebar_outline: true,
        draft_sidebar_open: Some(false),
        stay_outside_applications: true,
        panel_width: Some(360.0),
        right_panel_width: Some(312.0),
        quick_search_preview: true,
        preview_modes: [
            ("markdown".into(), "preview".into()),
            ("svg".into(), "split".into()),
            ("json".into(), "preview".into()),
        ]
        .into(),
        version: Some("0.1.626".into()),
        setup_pending: true,
        window: Some(WindowFrame {
            position: Some((-1280.0, 40.0)),
            width: 900.5,
            height: 600.0,
            scale: 2.0,
            maximized: true,
        }),
        standalone_window: Some(WindowFrame {
            position: Some((120.0, 58.0)),
            width: 710.0,
            height: 632.0,
            scale: 1.25,
            maximized: false,
        }),
        badges: Vec::new(),
        tool_choices: vec![(PathBuf::from("/a/项目"), true)],
        trusted_repos: vec![(PathBuf::from("/a/项目"), u64::MAX - 1)],
    };
    state.assign_badges();
    state
}

#[test]
fn round_trips_through_json() {
    let state = sample();
    assert_eq!(State::parse(&state.to_json()), state);
    assert_eq!(State::parse(&State::default().to_json()), State::default());
    let before = State::parse(r#"{"setupPending": true, "version": "0.1.626"}"#);
    assert_eq!(before.version.as_deref(), Some("0.1.626"));
    assert!(!before.to_json().contains("setupPending"));
    let false_draft = State::parse(r#"{"draftSidebarOpen": false}"#);
    assert_eq!(false_draft.draft_sidebar_open, Some(false));
    assert!(false_draft.to_json().contains("draftSidebarOpen"));
    let true_draft = State::parse(r#"{"draftSidebarOpen": true}"#);
    assert_eq!(true_draft.draft_sidebar_open, Some(true));
    assert_eq!(State::default().draft_sidebar_open, None);
}

#[test]
fn bad_input_means_no_history() {
    for text in [
        "",
        "{",
        "[1, 2]",
        "{\"recent\": 3}",
        "{\"session\": {\"files\": []}}",
        "{\"sessions\": [3, {\"files\": []}]}",
    ] {
        let state = State::parse(text);
        assert!(
            state.recent.is_empty() && state.sessions.is_empty(),
            "{text}"
        );
        assert!(state.last_session().is_none(), "{text}");
    }

    // 无法解析的标签被跳过，其余仍然读取。
    let text = r#"{"session": {"folder": "/a", "files": [3, {"untitled": ""}, {"x": 1}, "", {"untitled": "u"}, "/a/x"]}}"#;
    assert_eq!(
        State::parse(text).last_session().unwrap().tabs,
        [Tab::Untitled("u".into()), Tab::File(PathBuf::from("/a/x"))]
    );

    // 活动标签的下标越界、是小数或负数时忽略，其余仍然读取。
    for active in ["5", "0.5", "-1"] {
        let text = format!(
            "{{\"session\": {{\"folder\": \"/a\", \"files\": [\"/a/x\"], \"active\": {active}}}}}"
        );
        let state = State::parse(&text);
        let session = state.last_session().unwrap();
        assert_eq!(session.tabs.len(), 1);
        assert_eq!(session.active, None, "{active}");
    }
}

#[test]
fn recorded_workspace_for_picks_deepest_existing_workspace() {
    let dir = std::env::temp_dir().join(format!("plinth-recorded-ws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let parent_ws = dir.join("Notes");
    let nested_ws = parent_ws.join("SubVault");
    let recent_ws = dir.join("RecentVault");
    let outside = dir.join("Outside");
    let missing_ws = dir.join("MissingVault");
    for d in [&nested_ws, &recent_ws, &outside] {
        std::fs::create_dir_all(d).unwrap();
    }
    let parent_note = parent_ws.join("top.md");
    let nested_note = nested_ws.join("chapters/one.md");
    let recent_note = recent_ws.join("diary.md");
    let outside_note = outside.join("solo.md");
    let missing_note = missing_ws.join("ghost.md");
    std::fs::create_dir_all(nested_note.parent().unwrap()).unwrap();
    for f in [&parent_note, &nested_note, &recent_note, &outside_note] {
        std::fs::write(f, "# Note\n").unwrap();
    }

    let canon = |p: &Path| crate::files::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let state = State {
        notebook_workspaces: vec![parent_ws.clone(), nested_ws.clone(), missing_ws],
        recent: vec![recent_ws.clone()],
        ..State::default()
    };

    assert_eq!(
        state.recorded_workspace_for(&parent_note),
        Some(canon(&parent_ws))
    );
    assert_eq!(
        state.recorded_workspace_for(&nested_note),
        Some(canon(&nested_ws))
    );
    assert_eq!(
        state.recorded_workspace_for(&recent_note),
        Some(canon(&recent_ws))
    );
    assert_eq!(state.recorded_workspace_for(&outside_note), None);
    assert_eq!(state.recorded_workspace_for(&missing_note), None);
    assert_eq!(state.recorded_workspace_for(&parent_ws), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn right_sidebar_state_round_trips_and_ignores_invalid_values() {
    let text = r#"{
        "rightPanelWidth": -10,
        "sessions": [
            {"folder": "/a", "files": [], "rightSidebarOpen": true},
            {"folder": "/b", "files": [], "rightSidebarOpen": "yes"}
        ]
    }"#;
    let state = State::parse(text);
    assert_eq!(state.right_panel_width, None);
    assert!(
        state
            .session_for(Path::new("/a"))
            .unwrap()
            .right_sidebar_open
    );
    assert!(
        !state
            .session_for(Path::new("/b"))
            .unwrap()
            .right_sidebar_open
    );

    let zero = State::parse(r#"{"rightPanelWidth": 0}"#);
    assert_eq!(zero.right_panel_width, None);
    let valid = State::parse(r#"{"rightPanelWidth": 288}"#);
    assert_eq!(valid.right_panel_width, Some(288.0));
    let json = valid.to_json();
    assert!(json.contains("\"rightPanelWidth\": 288"));
    assert!(!State::default().to_json().contains("rightPanelWidth"));
}

#[test]
fn markdown_folded_headings_round_trip_and_ignore_invalid_entries() {
    let mut state = State::default();
    state.markdown_folded_headings.insert(
        PathBuf::from("/notes/outline.md"),
        vec!["h2:0:Alpha".into(), "h3:1:Sub".into()],
    );
    let parsed = State::parse(&state.to_json());
    assert_eq!(
        parsed
            .markdown_folded_headings
            .get(Path::new("/notes/outline.md")),
        Some(&vec!["h2:0:Alpha".to_owned(), "h3:1:Sub".to_owned()])
    );

    let noisy = r#"{"markdownFoldedHeadings":{"/a.md":["h1:0:Top","",42],"/empty.md":[],"/bad.md":"nope"}}"#;
    let parsed = State::parse(noisy);
    assert_eq!(parsed.markdown_folded_headings.len(), 1);
    assert_eq!(
        parsed.markdown_folded_headings.get(Path::new("/a.md")),
        Some(&vec!["h1:0:Top".to_owned()])
    );
}

#[test]
fn preview_modes_round_trip_all_kinds_and_source_mode() {
    let modes: BTreeMap<String, String> = [
        ("markdown".into(), "preview".into()),
        ("svg".into(), "source".into()),
        ("table".into(), "split".into()),
        ("json".into(), "source".into()),
        ("mermaid".into(), "source".into()),
        ("base".into(), "split".into()),
        ("html".into(), "source".into()),
    ]
    .into();
    let state = State {
        preview_modes: modes.clone(),
        ..State::default()
    };
    assert_eq!(State::parse(&state.to_json()).preview_modes, modes);

    let noisy = r#"{"previewMode":{"svg":"bogus","unknown":"source","mermaid":"source","base":"split","html":"source"}}"#;
    assert_eq!(
        State::parse(noisy).preview_modes,
        [
            ("base".into(), "split".into()),
            ("html".into(), "source".into()),
            ("mermaid".into(), "source".into()),
        ]
        .into()
    );

    let legacy = r#"{"previewMode":"split"}"#;
    assert_eq!(
        State::parse(legacy).preview_modes,
        [
            ("markdown".into(), "split".into()),
            ("svg".into(), "split".into()),
            ("table".into(), "split".into()),
        ]
        .into()
    );
}

#[test]
fn legacy_file_locks_can_be_cleared_outside_the_original_session() {
    let file = PathBuf::from("/a/项目/main.rs");
    let mut old = sample();
    old.readonly_files.clear();
    let mut state = State::parse(&old.to_json());
    assert!(state.readonly_files.contains(&file));
    state.set_file_readonly(file.clone(), false);
    let next = State::parse(&state.to_json());
    assert!(!next.readonly_files.contains(&file));
    assert!(next.sessions[0].readonly.is_empty());
    assert!(next.sessions[0].readonly_all);
}
