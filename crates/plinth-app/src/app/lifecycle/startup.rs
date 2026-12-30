//! 启动：建立应用状态，连接系统菜单与退出拦截。

use super::*;

fn initial_panels(panel_visible: bool) -> crate::app::workspace::Panels {
    crate::app::workspace::Panels {
        tree: Default::default(),
        sidebar: workspace::Sidebar {
            visible: panel_visible,
            ..Default::default()
        },
        file_hover: None,
        file_hover_paths: Vec::new(),
        file_hover_payload: None,
        file_hover_origin: workspace::drop_plan::DropOrigin::External,
        file_hover_pos: None,
        drop_plan: None,
        drop_dock_since: None,
        drop_dock_settled: false,
        pending_drops: Vec::new(),
        pending_drop_point: None,
        project_image_folder: None,
        project_search_exclude: Vec::new(),
        project_markdown: Default::default(),
        name_input: None,
        global: GlobalSearch::default(),
        outline: OutlineState::default(),
        right_sidebar: Default::default(),
    }
}

fn initial_frame_state(bench: Bench) -> crate::app::lifecycle::FrameState {
    crate::app::lifecycle::FrameState {
        #[cfg(target_os = "macos")]
        system_icons: crate::app::file_icons::SystemIcons::new(),
        renderer: None,
        body_supports_light: std::cell::Cell::new(false),
        next_frame: None,
        resize_wrap: None,
        #[cfg(test)]
        resize_wrap_now: None,
        #[cfg(any(target_os = "macos", windows))]
        display_link: None,
        frame_interval: Duration::from_micros(16_667),
        bench,
        frame_log: crate::frame_log::FrameLog::from_env(),
        monitor: None,
        panel_cache: Default::default(),
        presented: 0,
        dirty: true,
        damage: crate::app::lifecycle::FrameDamage::Full,
        scroll_snapshot: None,
        backdrop: crate::ui::SurfaceCache::default(),
        #[cfg(not(target_arch = "wasm32"))]
        backdrop_image: None,
    }
}

impl App {
    /// 创建应用状态：窗口、渲染器和字体度量在窗口创建后才会填入。
    ///
    /// `proxy` 为事件循环的代理，测试中传 `None`。
    pub fn new(
        mut editor: Editor,
        proxy: Option<crate::plinth::WindowProxy>,
        bench: Bench,
        config: Config,
    ) -> Self {
        // 启动时打开的目录在界面创建之前读入，此处补充设置文件树的显示方式与新建文件行尾。
        editor.default_line_ending = config
            .default_line_ending
            .map(plinth_config::DefaultEol::to_line_ending);
        let compact = config.compact_folders != Some(false);
        let vis = config.files_visibility.unwrap_or_default();
        let excludes: &[String] = match vis {
            plinth_config::FileTreeVisibility::All => &[],
            _ => &config.files_exclude,
        };
        let rules = if vis == plinth_config::FileTreeVisibility::All {
            plinth_editor::VisibilityRules::default()
        } else {
            plinth_editor::VisibilityRules {
                respect_gitignore: config.files_respect_gitignore == Some(true),
                supported_only: vis == plinth_config::FileTreeVisibility::SupportedOnly,
                whitelist_mode: config.files_filter_mode.unwrap_or_default()
                    == plinth_config::FileFilterMode::Whitelist,
                show_notes: config.files_show_notes != Some(false),
                show_attachments: config.files_show_attachments != Some(false),
                show_config: config.files_show_config != Some(false),
                show_code: config.files_show_code != Some(false),
                custom_extensions: config.files_custom_formats.clone(),
                ..Default::default()
            }
            .normalize()
        };
        if let Some(ws) = &mut editor.workspace {
            ws.set_compact(compact);
            ws.set_visibility_rules(rules);
            ws.set_excludes(excludes);
        }
        // 启动时恢复的标签同样计入最近打开的文件，当前标签排在最前。
        let recent_files = {
            let active = editor.active().and_then(|d| d.path.clone());
            let mut files: Vec<PathBuf> = editor
                .documents
                .iter()
                .rev()
                .filter_map(|d| d.path.clone())
                .collect();
            if let Some(active) = active {
                files.retain(|p| *p != active);
                files.insert(0, active);
            }
            files
        };
        let fonts = ViewFonts::of(&config);
        // 实际度量值（逻辑像素）要在创建窗口、加载字体之后才能得到，此前使用占位值。
        let placeholder = Metrics {
            ascent: 12.0,
            descent: 3.0,
            cell: 8.0,
            x_height: 6.5,
            cap_height: 9.0,
        };
        let panel_visible = editor.workspace.is_some();
        // 主题以配置为准；配置中没有时参考环境变量 `PLINTH_THEME`（见 `forced_theme`）。
        let theme_choice = config.theme.unwrap_or(ThemeChoice::Auto);

        let mut app = Self {
            editor,
            terminal: terminal::TerminalPanel::default(),
            store: crate::app::settings::Store {
                saved_config: config.clone(),
                config_path: None,
                state_path: None,
                config_rev: 0,
                #[cfg(not(target_arch = "wasm32"))]
                config_watcher: None,
            },
            config,
            registries: crate::app::settings::Registries {
                #[cfg(any(test, target_arch = "wasm32"))]
                export_presets: plinth_config::ExportPresets::defaults(),
                #[cfg(not(any(test, target_arch = "wasm32")))]
                export_presets: plinth_config::ExportPresets::load(),
                #[cfg(feature = "experimental-modules")]
                sync_profiles: if cfg!(any(test, target_arch = "wasm32")) {
                    plinth_config::sync::SyncProfiles::defaults()
                } else {
                    plinth_config::sync::SyncProfiles::load()
                },
                #[cfg(any(test, target_arch = "wasm32"))]
                workspaces: plinth_config::WorkspaceRegistry::default(),
                #[cfg(not(any(test, target_arch = "wasm32")))]
                workspaces: plinth_config::WorkspaceRegistry::load(),
            },
            state: State::default(),
            backup: backup::BackupState::default(),
            opened_terminal: None,
            one_off: Default::default(),
            palette: Palette::for_dark(true).clone(),
            theme: crate::app::lifecycle::appearance::ThemeState {
                choice: theme_choice,
                active: std::sync::Arc::clone(&plinth_theme::builtin_themes()[0]),
                preview: None,
                preview_rev: 0,
                rev: 0,
                registry: crate::theme::registry::ThemeRegistry::new(proxy.as_ref()),
            },
            extensions: crate::extensions::ExtensionRegistry::default(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_runs: Default::default(),
            fonts,
            font_rev: 0,
            font_external_locale: plinth_i18n::external_locale(),
            metrics: crate::app::lifecycle::TextMetrics {
                ui: placeholder,
                mono: placeholder,
                cell: placeholder.cell,
                terminal: placeholder,
                terminal_cell: placeholder.cell,
            },
            focus: Focus::Editor,
            pointer: crate::app::input::Pointer {
                hover: Hover::None,
                modifiers: ModifiersState::empty(),
                option_side: (false, false),
                mouse: (0.0, 0.0),
                drag: Drag::None,
                last_click: None,
                title_click: None,
                header_hit: None,
                hover_tools: None,
                close_pressed: None,
                control_pressed: None,
                armed_press: None,
                cursor_icon: CursorIcon::Default,
                cursor_icon_dirty: false,
                drag_scrolled_at: None,
                drag_scroll_restore: None,
                cursor_inside: false,
                modality: crate::ui::InputModality::Mouse,
            },
            touch: Default::default(),
            window: Default::default(),
            blink: Default::default(),
            ime: Default::default(),
            layout: Layout::default(),
            tabs: TabBar::default(),
            panes: Default::default(),
            note_links: Default::default(),
            diff: Default::default(),
            status: Default::default(),
            caches: crate::app::editor::EditorCaches {
                sticky_cache: None,
                wraps: Arc::default(),
                line_tokens: Default::default(),
                minimap_rows: Default::default(),
                max_scroll_x: None,
                line_widths: ((plinth_editor::DocumentId(0), 0, 0), Default::default()),
                ruler_cache: None,
                highlight_pending: false,
                brace_cache: None,
                source_preview: Default::default(),
            },
            preview: crate::app::preview::PreviewState {
                picture_cache: None,
                picture_view: Default::default(),
                images: preview::images::ImageJobs::default(),
                tables: preview::tables::TableJobs::default(),
                table_layout: Default::default(),
                split: preview::images::SplitPreview::default(),
                json: Default::default(),
                base: preview::base::BaseView::default(),
                markdown: preview::markdown::MarkdownPreview::default(),
                pdf: preview::pdf::PdfPreview::default(),
                split_share: None,
            },
            motion: crate::app::animation::Motions {
                setup_intro: None,
                tool_fold: ToolFold::default(),
                bar_card: Default::default(),
                dialog_card: Default::default(),
                alert_card: Default::default(),
                module_fx: Default::default(),
                fold_motion: None,
                diff_fold: None,
                jump_pulse: None,
                caret_glide: None,
                picker_pill: Default::default(),
                popup_pill: Default::default(),
                sidebar_pill: Default::default(),
                gutter_hover_fade: None,
                gutter_hover_line: None,
                source_hover_fence: None,
                source_copied_fence: None,
                source_hover_pos: None,
                focus_hover_line: None,
            },
            setup: None,
            release_notes: Default::default(),
            key_path: Default::default(),
            panels: initial_panels(panel_visible),
            scroll: crate::app::scroll::ScrollState {
                bars: Scrollbars::default(),
                glide: None,
                pane_glides: Vec::new(),
                next_glide_id: 1,
                in_scroll_frame: false,
                mid_frame_glides: Vec::new(),
                fling: None,
                wheel: Default::default(),
                carry_x: 0.0,
                keyed: false,
            },
            jumps: crate::app::editor::Jumps {
                navigation: Default::default(),
            },
            overlays: crate::app::input::Overlays {
                form_dialog: None,
                alert: None,
                picker: Default::default(),
                context_menu: None,
                menu_button: None,
                tooltip: Default::default(),
            },
            text_content_w: 0.0,
            preview_tab: None,
            clipboard: Default::default(),
            bars: crate::app::editor::InputBars {
                search: Search::default(),
                find: Default::default(),
                goto_input: None,
                prompt_kind: PromptKind::GoTo,
            },
            word_highlights: Vec::new(),
            source_spell: Default::default(),
            #[cfg(test)]
            last_print_pdf: None,
            hits: Default::default(),
            disk: crate::app::workspace::DiskState {
                watcher: None,
                extra_watchers: Vec::new(),
                #[cfg(not(target_arch = "wasm32"))]
                single_watch: None,
                solo: false,
                open_alone: None,
                changes_due: None,
                rereads: Default::default(),
                saves: Default::default(),
                loads: Default::default(),
                save_all: None,
                save_all_drafts: Default::default(),
            },
            history: crate::app::workspace::History::new(recent_files),
            pending_chord: None,
            taps: Default::default(),
            settings: SettingsState::default(),
            trash: crate::system::move_to_trash,
            closing: Default::default(),
            ask_on_quit: Arc::new(AtomicBool::new(false)),
            deleted_told: HashSet::new(),
            auto_save_watch: Default::default(),
            notice: Default::default(),
            frame: initial_frame_state(bench),
            link: crate::app::lifecycle::AppLink {
                proxy,
                #[cfg(target_os = "macos")]
                traffic_lights: None,
                #[cfg(target_os = "macos")]
                display_options: None,
                #[cfg(any(target_os = "macos", windows))]
                drag_target: None,
                key: None,
                shared: Default::default(),
            },
            opening: crate::app::lifecycle::Opening {
                settings_owner: None,
                cascade: None,
                fullscreen: false,
                glyphs_from: None,
                #[cfg(all(unix, not(target_os = "macos")))]
                activation: None,
            },
            tasks: Default::default(),
        };
        app.refresh_project_markdown();
        if app.extensions_enabled() {
            app.sync_extensions();
        }
        app
    }

    /// 注册 macOS 的系统回调：菜单栏的「设置…」「更新日志」、右键菜单和目录菜单的选中项、`⌘Q`
    /// 和应用内更新（菜单中的「检查更新」、定时检查）。
    ///
    /// 回调只向事件循环发送一个事件，由事件循环处理。没有需要询问的内容（未保存的修改、终端中
    /// 运行的程序）时，`⌘Q` 的拦截回调返回 `true`，允许退出；否则返回 `false` 取消本次退出，并
    /// 发送 `QuitRequested`，由事件循环询问。
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn install_system_hooks(&mut self) {
        // 其他平台：以 AppImage 运行或由安装包安装时由应用自行更新（`updates.rs`），
        // 结果同样交给应用层。
        self.sync_update_settings();
        #[cfg(not(target_os = "macos"))]
        if let Some(proxy) = self.link.proxy.as_ref() {
            let (found, state, tick) = (proxy.clone(), proxy.clone(), proxy.clone());
            crate::updates::start(
                move |version| {
                    let _ = found.send_process(crate::plinth::ProcessEvent::UpdateFound(version));
                },
                move |update| {
                    let _ = state.send_process(crate::plinth::ProcessEvent::UpdateState(update));
                },
                move || {
                    let _ = tick.send_process(crate::plinth::ProcessEvent::UpdateTick);
                },
            );
        }
        // 系统中的最近目录（程序坞菜单、任务栏跳转列表）独立保存：启动时按当前的最近列表核对
        // 一次，之后随列表变化重写。
        self.sync_system_recents();
        #[cfg(target_os = "macos")]
        // 以下回调属于整个应用（菜单栏、程序坞、`⌘Q`），交由当前窗口处理。
        if let Some(proxy) = self
            .link
            .proxy
            .as_ref()
            .map(crate::plinth::WindowProxy::active)
        {
            let settings = proxy.clone();
            crate::macos::add_settings_menu(move || {
                let _ = settings.send_event(ShellEvent::OpenSettings.into());
            });
            let updates = proxy.clone();
            crate::macos::add_check_updates_menu(move || {
                let _ = updates.send_event(UserEvent::Update(UpdateEvent::CheckForUpdates));
            });
            // 菜单在事件回调中弹出，选中结果不能在该回调内直接处理，因此转成用户事件。
            let menu = proxy.clone();
            crate::macos::on_menu_command(move |tag| {
                let _ = menu.send_event(ShellEvent::MenuCommand(tag).into());
            });
            let folder = proxy.clone();
            crate::macos::on_folder_menu(status::breadcrumb::macos_folder_items, move |path| {
                let _ = folder.send_event(ShellEvent::FolderItem(path).into());
            });

            let windows = proxy.clone();
            crate::macos::add_window_menus(move || {
                let _ = windows.send_event(ShellEvent::NewWindow.into());
            });

            let desktop_menu = proxy.clone();
            crate::macos::install_desktop_menu(move |action| {
                let _ = desktop_menu.send_event(ShellEvent::DesktopMenuAction(action).into());
            });

            let reopen = proxy.clone();
            crate::macos::on_reopen(move || {
                let _ = reopen.send_event(ShellEvent::Reopen.into());
            });

            // 应用内更新：后台检查的结果和定时检查都交给应用层（`Plinth`），各窗口一起提示。
            let found = proxy.clone();
            let state = proxy.clone();
            let tick = proxy.clone();
            let manual = proxy.clone();
            crate::macos::start_updates(
                move |version| {
                    let _ = found.send_process(crate::plinth::ProcessEvent::UpdateFound(version));
                },
                move |update| {
                    let _ = state.send_process(crate::plinth::ProcessEvent::UpdateState(update));
                },
                move || {
                    let _ = tick.send_process(crate::plinth::ProcessEvent::UpdateTick);
                },
                move |version| {
                    let _ =
                        manual.send_event(UserEvent::Update(UpdateEvent::ManualPrompt(version)));
                },
            );

            let ask = Arc::clone(&self.ask_on_quit);
            crate::macos::intercept_quit(move || {
                if !ask.load(Ordering::Relaxed) {
                    return true;
                }

                let _ = proxy.send_event(ShellEvent::QuitRequested.into());
                false
            });
        }
    }
}
