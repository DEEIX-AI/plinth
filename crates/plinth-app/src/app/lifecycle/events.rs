//! 事件循环：处理窗口事件和后台送回的事件，并安排下一次唤醒。

use plinth_i18n::t;

#[cfg(not(target_arch = "wasm32"))]
use super::placement::{
    DEFAULT_HEIGHT, DEFAULT_WIDTH, MIN_HEIGHT, MIN_WIDTH, place, screens, window_position,
};
use super::*;

impl ApplicationHandler<UserEvent> for App {
    /// 在事件循环结束前保存会话状态；关闭窗口、`⌘Q`、程序坞中的「退出」都经由此处。
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.prepare_exit();
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = event_loop;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.window.handle.is_some() {
                return;
            }

            let settings = self.settings.standalone;
            let standalone_doc = self.window.standalone_doc;
            let (default_w, default_h) = if standalone_doc {
                (900.0, 880.0)
            } else {
                (DEFAULT_WIDTH, DEFAULT_HEIGHT)
            };
            let frame = self.opening_window_frame(default_w, default_h);
            let title = if settings {
                plinth_i18n::t!("settings-title")
            } else if standalone_doc {
                self.editor
                    .active()
                    .and_then(|d| d.path.as_deref()?.file_name()?.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(crate::layout::PRODUCT_NAME)
            } else {
                self.editor
                    .workspace
                    .as_ref()
                    .map_or(crate::layout::PRODUCT_NAME, |w| w.name.as_str())
            };
            let placed =
                frame.map(|frame| place(&frame, &screens(event_loop.available_monitors())));
            let (width, height) = if settings {
                (
                    f64::from(crate::theme::SETTINGS_WINDOW_W),
                    f64::from(crate::theme::SETTINGS_WINDOW_H),
                )
            } else {
                placed.map_or((default_w, default_h), |p| (p.width, p.height))
            };
            let min = if settings {
                (620.0, 410.0)
            } else {
                (MIN_WIDTH, MIN_HEIGHT)
            };
            let mut attributes = Window::default_attributes()
                .with_title(title)
                .with_inner_size(LogicalSize::new(width, height))
                .with_min_inner_size(LogicalSize::new(min.0, min.1))
                .with_theme(forced_theme(&self.theme_choice))
                .with_visible(false);
            let settings_owner = self.opening.settings_owner.take();
            // 先在来源窗口所在的显示器上创建，原生边框与缩放比例确定后再按实际外框居中。
            if let Some(owner) = &settings_owner
                && owner.is_minimized() != Some(true)
                && let Ok(at) = owner.outer_position()
            {
                let (at, scale) = owner
                    .current_monitor()
                    .map_or((at, owner.scale_factor()), |m| {
                        (m.position(), m.scale_factor())
                    });
                attributes = attributes
                    .with_position(window_position((f64::from(at.x), f64::from(at.y)), scale));
            }
            if let (Some(frame), Some(placed)) = (frame, placed) {
                attributes = attributes.with_maximized(frame.maximized);
                if let Some(at) = placed.position {
                    attributes = attributes.with_position(window_position(at, frame.scale));
                }
            }

            // 由应用绘制标题栏时不使用系统的边框和标题栏（见 `App::sync_title_bar`）。
            self.sync_title_bar();
            attributes = attributes.with_decorations(!self.window.controls);
            // Windows 上去除系统边框的窗口默认没有阴影，与其他窗口重叠时无法区分边界。
            #[cfg(windows)]
            {
                use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
                attributes = attributes.with_undecorated_shadow(true);
                // 图标由构建脚本嵌入可执行文件；窗口类没有默认图标，需要在此处指定。
                if let Ok(icon) = winit::window::Icon::from_resource(1, None) {
                    attributes = attributes
                        .with_window_icon(Some(icon.clone()))
                        .with_taskbar_icon(Some(icon));
                }
            }
            // Wayland 的 app_id 和 X11 的 WM_CLASS 取自窗口名称，需与桌面项 `plinth.desktop` 一致：
            // 任务栏、停靠栏据此找到图标并归组，窗口规则据此匹配。未设置时 Wayland 不上报 app_id。
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                use winit::platform::startup_notify::WindowAttributesExtStartupNotify;
                use winit::platform::wayland::{
                    ActiveEventLoopExtWayland, WindowAttributesExtWayland,
                };
                attributes = attributes.with_name("plinth", "plinth");
                // Wayland 下只有窗口声明支持透明且走 `Argb8888` 缓冲时，合成器才不会截断透明外圆角。
                if event_loop.is_wayland() && self.window.controls {
                    attributes = attributes.with_transparent(true);
                }
                // 激活令牌：Wayland 上新窗口凭该令牌切换到前台，X11 上凭该令牌结束启动通知。
                if let Some(token) = self.opening.activation.take() {
                    attributes = attributes.with_activation_token(token);
                }
            }
            #[cfg(target_os = "macos")]
            {
                use winit::platform::macos::WindowAttributesExtMacOS;
                attributes = attributes
                    .with_titlebar_transparent(true)
                    .with_title_hidden(true)
                    .with_fullsize_content_view(true);
            }

            #[cfg(target_os = "macos")]
            let bench_display = if self.frame.bench.silent() {
                let Some(monitor) = crate::bench::display::select(event_loop) else {
                    println!("PLINTH bench_display=unavailable");
                    event_loop.exit();
                    return;
                };
                let position = crate::bench::display::center(&monitor, width, height);
                attributes = attributes.with_position(position);
                Some((monitor, position))
            } else {
                None
            };
            self.frame.bench.startup_checkpoint("window_start");
            let window = match event_loop.create_window(attributes) {
                Ok(window) => Arc::new(window),
                Err(e) => {
                    eprintln!("plinth: 无法创建窗口：{e}");
                    self.give_up_window(event_loop);
                    return;
                }
            };

            self.frame.bench.startup_checkpoint("window_ready");

            #[cfg(target_os = "macos")]
            if let Some((monitor, position)) = &bench_display {
                crate::bench::display::align(&window, monitor, *position);
            }

            if let Some(owner) = settings_owner {
                super::placement::center_settings(&window, &owner);
            }

            #[cfg(target_os = "macos")]
            {
                crate::macos::keep_title_bar_drags(&window);
                if settings {
                    crate::macos::hide_titlebar_separator(&window);
                }
                crate::macos::capture_inserted_text(&window);
                crate::macos::capture_left_click_count(&window);
                self.link.display_options = self.link.proxy.clone().and_then(|proxy| {
                    crate::macos::WindowObserver::display_options(move || {
                        let _ = proxy.send_event(UserEvent::AccessibilityDisplayChanged);
                    })
                });
                self.window.reduce_transparency = crate::macos::reduce_transparency();
                self.window.vibrancy = Default::default();
            }

            // 窗口初始即为最大化时无法测量还原后的大小，先使用记录的大小。
            self.window.frame = frame;

            // 测量时窗口透明且鼠标点击穿透，必须在显示之前设置，保证没有任何一帧可见。
            #[cfg(target_os = "macos")]
            if self.frame.bench.silent() {
                crate::macos::make_invisible(&window);
            }

            // 没有固定主题时读取系统当前的外观，此后系统切换外观时会收到 `ThemeChanged`。
            let dark = match forced_theme(&self.theme_choice) {
                Some(theme) => theme == Theme::Dark,
                None => window.theme() != Some(Theme::Light),
            };
            self.select_theme(dark);

            let [
                mono,
                ui,
                body,
                terminal,
                heading,
                emphasis,
                body_cjk,
                heading_cjk,
                mono_cjk,
                math,
                ui_latin,
                ui_cjk,
            ] = self.font_specs();

            // 配置中的字体找不到或无法绘制时仍使用默认字体启动，并提示用户；否则手动修改配置时写错
            // 字体名，用户只能看到设置未生效而不知道原因。仅在配置了字体时才解析字体。
            // 列表中的字体逐个检查，提示第一个不可用的；终端字体与编辑区字体相同时不重复提示。
            let missing: Vec<String> = [
                ("ui.latinFont", &self.config.ui_latin_font, true),
                ("ui.cjkFont", &self.config.ui_cjk_font, true),
                ("editor.latinFont", &self.config.editor_latin_font, true),
                ("editor.cjkFont", &self.config.editor_cjk_font, true),
                ("markdown.latinFont", &self.config.markdown_latin_font, true),
                ("markdown.cjkFont", &self.config.markdown_cjk_font, true),
                ("editor.font", &self.config.editor_font, true),
                ("ui.font", &self.config.ui_font, true),
                ("markdown.bodyFont", &self.config.markdown_body_font, true),
                (
                    "markdown.headingFont",
                    &self.config.markdown_heading_font,
                    true,
                ),
                (
                    "terminal.font",
                    &self.config.terminal_font,
                    !terminal.is_empty(),
                ),
            ]
            .into_iter()
            .filter(|&(_, _, own)| own)
            .filter_map(|(key, value, _)| {
                let (_, name, _) = unusable_font(value)?;
                Some(plinth_i18n::t!(
                    "workspace-font-missing-item",
                    key = key,
                    name = name
                ))
            })
            .collect();

            // 同一进程中新开的窗口复用来源窗口的字体和字形缓存，两者配置相同，无需重新加载。
            #[cfg(not(target_arch = "wasm32"))]
            let renderer = match self.opening.glyphs_from.take() {
                Some(glyphs) if self.active_theme.fonts == plinth_theme::ThemeFonts::default() => {
                    Renderer::with_glyphs(window.clone(), self.palette.frame_bg, glyphs)
                }
                _ => Renderer::new(
                    window.clone(),
                    self.palette.frame_bg,
                    plinth_render::FontSet {
                        mono: &mono,
                        ui: &ui,
                        body: &body,
                        terminal: &terminal,
                        heading: &heading,
                        emphasis: &emphasis,
                        body_cjk: &body_cjk,
                        heading_cjk: &heading_cjk,
                        mono_cjk: &mono_cjk,
                        math: &math,
                        ui_latin: &ui_latin,
                        ui_cjk: &ui_cjk,
                    },
                    self.font_weight(),
                ),
            };
            #[cfg(target_arch = "wasm32")]
            let renderer: Result<Renderer, std::io::Error> =
                Err(std::io::Error::from(std::io::ErrorKind::Unsupported));
            let renderer = match renderer {
                Ok(renderer) => renderer,
                Err(e) => {
                    eprintln!("plinth: 无法初始化渲染：{e}");
                    self.give_up_window(event_loop);
                    return;
                }
            };

            self.frame.renderer = Some(renderer);
            // sync_zoom 会按实际缩放测量字体，在此之前无需重复测量。
            self.window.handle = Some(window.clone());
            self.sync_window_corners();
            #[cfg(windows)]
            {
                self.touch.window_input = crate::windows::WindowInput::new(&window);
            }
            self.note_window_frame();
            // 先启用以覆盖首帧暂缓的情形。后续只在输入焦点实际改变时同步。
            window.set_ime_allowed(true);
            self.ime.allowed = Some(true);
            #[cfg(target_os = "macos")]
            if !settings {
                let proxy = self.link.proxy.clone();
                self.link.traffic_lights = crate::macos::TrafficLights::new(
                    &window,
                    // 这三个按钮在卡片顶部的顶栏里垂直居中：顶栏上方有 `ISLAND_MARGIN` 的留白，
                    // 按钮按高度为留白两倍加顶栏高度的区域居中。
                    f64::from(2.0 * crate::theme::ISLAND_MARGIN + crate::theme::TOP_BAR),
                    f64::from(crate::theme::TRAFFIC_LIGHT_LEFT),
                    move || {
                        if let Some(proxy) = &proxy {
                            let _ = proxy.send_event(UserEvent::TrafficLightsMoved);
                        }
                    },
                );
            }
            self.sync_zoom();
            self.place_traffic_lights();
            if !settings {
                // 在窗口显示后询问：提示框依附于窗口。
                #[cfg(target_os = "macos")]
                if let Some(proxy) = &self.link.proxy {
                    let _ = proxy.send_event(UserEvent::OfferMoveToApplications);
                }
                self.install_system_hooks();
                // 启动时恢复的目录在事件循环创建之前打开，此时才能开始监视、恢复终端和侧栏。
                self.watch_folder();
                self.restore_terminal_for_window();
                self.restore_sidebar_for_window();
            }

            if self.editor.active.is_none()
                && self.editor.workspace.is_some()
                && self.panels.sidebar.visible
            {
                self.focus = Focus::Tree;
            }

            self.announce_readonly();

            if !missing.is_empty() {
                let fonts = missing.join(plinth_i18n::t!("workspace-list-separator"));
                let message = match crate::keymap::shortcut(crate::keymap::Action::Settings) {
                    Some(key) => {
                        plinth_i18n::t!("workspace-font-missing-key", fonts = fonts, key = key)
                    }
                    None => plinth_i18n::t!("workspace-font-missing", fonts = fonts),
                };
                eprintln!("plinth: {message}");
                self.notify(NoticeKind::Warning, message);
            }

            self.relayout();
            // 快速搜索可在设置窗口创建前指定选项。用实际字体和窗口高度重新定位后再绘制首帧。
            if settings && self.settings.keyboard {
                self.settings_scroll_setting_into_view(self.settings.selected);
            }
            self.ensure_caret_visible();

            // 先在尚未显示的窗口上绘制第一帧，再显示窗口，避免出现一帧白屏。
            self.redraw();
            #[cfg(windows)]
            self.sync_window_input();

            #[cfg(target_os = "macos")]
            if let Some((display, position)) = bench_display {
                // 测量时窗口显示但不抢占焦点（窗口已设为透明）。
                crate::macos::show_without_focus(&window);
                crate::bench::display::align(&window, &display, position);
                if !crate::bench::display::report(&window, &display) {
                    println!("PLINTH bench_display=misplaced");
                    event_loop.exit();
                    return;
                }
            } else {
                window.set_visible(true);
            }
            #[cfg(not(target_os = "macos"))]
            window.set_visible(true);
            if std::mem::take(&mut self.opening.fullscreen) {
                self.enter_fullscreen();
            }

            // 显示链接绑定窗口所在的屏幕，因此在窗口显示之后才创建。
            #[cfg(target_os = "macos")]
            self.refresh_display_link();
            #[cfg(windows)]
            {
                let redraw = window.clone();
                self.frame.display_link = crate::windows::DisplayLink::new(
                    super::window::frame_interval(&window),
                    move || {
                        redraw.request_redraw();
                    },
                );
            }

            window.request_redraw();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        self.handle_event(event);
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        #[cfg(target_os = "macos")]
        if self
            .frame
            .display_link
            .as_ref()
            .is_some_and(|link| link.needs_refresh(&event))
        {
            self.refresh_display_link();
        }
        match event {
            WindowEvent::CloseRequested if self.settings.standalone => self.close_settings(),
            WindowEvent::CloseRequested => self.request_close_window(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Moved(_) => {
                // 窗口移动后，此前的按下不再参与顶栏双击的判定。触摸拖动窗口时系统接管输入，
                // 抬手事件可能不再送达，因此在此结束触摸。
                self.pointer.title_click = None;
                self.cancel_touch();
                self.window_frame_changed();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.cancel_touch();
                self.window_frame_changed();
                let rescaled = self.frame.renderer.as_mut().is_some_and(|renderer| {
                    let before = renderer.scale_factor();
                    renderer.resize();
                    renderer.scale_factor() != before
                });
                if rescaled {
                    self.measure_fonts();
                }

                // 先摆放窗口控制按钮，并同步窗口圆角，布局按本次状态计算。
                self.place_traffic_lights();
                self.sync_window_corners();
                self.relayout();
                self.clamp_scroll();
                // 拖动边缘或双击标题栏缩放时，窗口大小每改变一帧，winit 同步发出该事件，新的窗口
                // 大小随这一帧的 Core Animation 事务提交。在此同步绘制，新画面在同一事务中提交，
                // 与窗口大小同时显示。若只标记待重绘，绘制会推迟到之后的事件循环，其间显示上一帧
                // 的画面（固定在左上角），画面与窗口大小不一致。
                self.request_redraw();
                self.redraw();
            }
            // 配置中固定了主题时不跟随系统外观。
            WindowEvent::ThemeChanged(theme) => {
                if self.theme_choice == ThemeChoice::Auto {
                    self.set_theme(theme);
                }
            }
            WindowEvent::Focused(focused) => {
                self.window.focused = focused;
                self.update_foreground(focused);
                // 离开窗口时停止录制按键，菜单项的快捷键随之恢复，不影响别的窗口和应用。
                if !focused {
                    if self.settings.open {
                        self.preview_colorway(None);
                        self.settings.hover = None;
                    }
                    self.taps.clear();
                    self.cancel_elastic();
                    self.cancel_touch();
                    self.set_recording(false);
                }

                if focused {
                    self.check_disk();
                    self.reset_blink();
                    self.terminal_window_focused();
                    // 其他 plinth 窗口可能修改了最近列表，重新读取后开始页和项目菜单显示最新内容。
                    if let Some(path) = &self.store.state_path {
                        self.state = State::load_from(path);
                    }
                    self.sync_cursor_on_focus();
                } else {
                    self.pointer.cursor_icon_dirty = true;
                    if self.config.legacy_focus_save() {
                        let ids: Vec<DocumentId> =
                            self.editor.documents.iter().map(|d| d.id).collect();
                        self.auto_save(&ids);
                    }
                    self.hand_tree_drag_out();
                    self.drop_drags();
                }

                self.request_redraw();
            }
            // 窗口被完全遮挡、最小化或移到其他桌面时同样视为后台，恢复时按焦点状态处理。
            // 完全不可见时不绘制，并将呈现缓冲标记为可清除（打开多个窗口时只有可见窗口占用缓冲）；
            // 重新可见时立即重绘一帧。测量时窗口透明，系统将其视为不可见，此时仍然绘制。
            WindowEvent::Occluded(occluded) => {
                if occluded {
                    self.cancel_touch();
                }
                self.update_foreground(!occluded && self.window.focused);
                self.set_occluded(occluded);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                if self.pointer.modifiers.alt_key() != modifiers.state().alt_key()
                    && self.markdown_layout_guides()
                {
                    self.request_redraw();
                }
                self.pointer.modifiers = modifiers.state();
                let pressed = winit::keyboard::ModifiersKeyState::Pressed;
                self.pointer.option_side = (
                    modifiers.lalt_state() == pressed,
                    modifiers.ralt_state() == pressed,
                );
                if self.terminal.open {
                    self.update_terminal_link();
                }
                // 拖动文件树项或外部文件拖入窗口时，修饰键变化立即更新落点、动作与提示。
                if self.tree_dragging().is_some() {
                    let (x, y) = self.pointer.mouse;
                    self.drag_tree_item(x, y);
                }
                if self.file_hover().is_some() {
                    self.update_file_hover();
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                // 以输入法在按键时直接提交的文字（如拼音输入法下的中文标点）代替按键本身的字符。
                #[cfg(target_os = "macos")]
                let event = crate::macos::with_inserted_text(event);
                self.track_editor_input(|app| app.on_key(&event));
            }
            WindowEvent::Ime(ime) => self.track_editor_input(|app| app.on_ime(ime)),
            WindowEvent::Touch(touch) => self.on_touch(touch),
            // 有接触点时指针位置由接触点决定；由触摸提升的鼠标事件不得再次触发点击或改变拖动目标。
            WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
                if self.touch_blocks_mouse() => {}
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .frame
                    .renderer
                    .as_ref()
                    .map_or(1.0, Renderer::scale_factor);
                self.window_cursor_moved(
                    position.x as f32 / scale,
                    position.y as f32 / scale,
                    self.under_cursor(),
                );
            }
            WindowEvent::CursorEntered { .. } => {
                self.pointer.cursor_icon_dirty = true;
            }
            WindowEvent::CursorLeft { .. } => self.cursor_left(),
            #[cfg(target_os = "macos")]
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: winit::event::MouseButton::Left,
                ..
            } => self.on_mouse_down_with_click_count(
                winit::event::MouseButton::Left,
                crate::macos::take_left_click_count(),
            ),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => self.on_mouse_down(button),
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button,
                ..
            } => self.on_mouse_up(button),
            WindowEvent::MouseWheel { delta, phase, .. } => self.on_wheel_event(delta, phase),
            WindowEvent::PinchGesture { delta, .. } => {
                if !self.json_pinch(delta as f32) {
                    self.diagram_view_pinch(delta as f32);
                    self.pdf_pinch(delta as f32);
                    self.picture_pinch(delta as f32);
                }
            }
            WindowEvent::HoveredFile(path) if !self.settings.standalone => self.hover_file(&path),
            WindowEvent::HoveredFileCancelled if !self.settings.standalone => {
                self.end_file_hover();
            }
            WindowEvent::DroppedFile(path) if !self.settings.standalone => self.drop_file(&path),
            _ => {}
        }
    }
}

impl App {
    /// 处理送回事件循环的事件 `event`。
    ///
    /// 提示框由窗口自行绘制时，选中按钮的事件同样直接交给此处。
    pub(in crate::app) fn handle_event(&mut self, event: UserEvent) {
        match event {
            UserEvent::Picked(kind, path) => self.on_picked(kind, path),
            #[cfg(all(unix, not(target_os = "macos")))]
            UserEvent::PickFailed(kind, error) => self.pick_failed(kind, error.as_deref()),
            UserEvent::Searched => self.poll_global(),
            UserEvent::FilesChanged => self.files_changed(),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ThemeFilesChanged => self.reload_themes(),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ConfigFileChanged => self.reload_external_config(),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ExtensionFilesChanged => self.reload_extensions(),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ThemeSource(source) => match source {
                ThemeInstallSource::Catalog => {
                    self.open_catalog_category(crate::app::CatalogView::Themes);
                }
                ThemeInstallSource::LocalFile => {
                    self.pick(crate::app::Pick::InstallTheme);
                }
            },
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginSource(target, index) => self.plugin_source(target, index),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ExtensionCatalog(result) => self.finish_catalog(result),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginPrepared(result) => self.review_plugin_change(result),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginApproved(change) => self.apply_plugin_change(*change),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginFinished(result) => self.finish_plugin_change(result),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::LanguageInstalled(result) => self.finish_language_install(result),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginGrant(id, hash) => self.set_plugin_grant(&id, Some(&hash)),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginDecision { number, decision } => {
                self.plugin_decision(number, decision.confirmed());
            }
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginChoice(n, i) => self.plugin_choice(n, i),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PluginOutput(n) => self.plugin_output(n),
            #[cfg(target_os = "macos")]
            UserEvent::CloudRows => self.finished(UserEvent::CloudRows),
            done @ (UserEvent::Reread
            | UserEvent::TreeScanned
            | UserEvent::NotebookSearchScanned
            | UserEvent::QuickBodySearched
            | UserEvent::QuickPassageLocated
            | UserEvent::NotebookQueryDone
            | UserEvent::NoteLinksScanned
            | UserEvent::BaseScanned
            | UserEvent::BaseCoverDecoded
            | UserEvent::SpellScanned
            | UserEvent::PasteImagesLocalized
            | UserEvent::Saved
            | UserEvent::Loaded
            | UserEvent::Counted
            | UserEvent::BackedUp
            | UserEvent::Replaced
            | UserEvent::Wrapped) => self.finished(done),
            UserEvent::Rediffed => self.poll_rediffs(),
            UserEvent::ReloadFiles(files) => self.reload_files(files),
            UserEvent::CopiedImage(pixels) => self.finish_copy_image(pixels),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::CopiedFolderPrompt(prompt) => self.finish_folder_prompt(prompt),
            UserEvent::Outline => self.poll_outline(),
            UserEvent::ReplaceAllConfirmed(plan) => self.replace_all_confirmed(&plan),
            UserEvent::TerminalClose { id, scope, ask } => {
                if ask.suppress_future() {
                    self.config.terminal_confirm_close = Some(false);
                    self.save_config();
                }
                self.confirmed_terminal_close(id, scope == TerminalCloseScope::WholeTab);
            }
            UserEvent::TerminalRestart(id) => self.confirmed_terminal_restart(id),
            UserEvent::PythonEnvironment { venv, choice } => {
                self.answered_python_environment(venv, choice == PythonEnvChoice::Load);
            }
            #[cfg(target_os = "macos")]
            UserEvent::QuickLookReport(request, report) => self.quick_look_report(request, &report),
            #[cfg(target_os = "macos")]
            UserEvent::QuickLookChoice(request, choice) => self.quick_look_choice(request, choice),
            UserEvent::ShellCommandDone(done) => self.shell_command_done(done),
            UserEvent::TerminalShells(shells) => {
                self.terminal.shells = shells;
                self.request_redraw();
            }
            UserEvent::TerminalPaste(id, text) => self.confirmed_terminal_paste(id, text),
            UserEvent::TerminalQuit { decision, ask } => {
                self.terminal_quit_confirmed(decision.confirmed(), ask.suppress_future());
            }
            UserEvent::CloseConfirmed { decision, ask } => {
                self.close_confirmed(decision.confirmed(), ask.suppress_future());
            }
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ReplaceTheme(path) => self.replace_theme_file(&path),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::RemoveTheme(index, expected) => self.remove_custom_theme(index, &expected),
            UserEvent::FolderDropAsk(path, into) => self.ask_folder_drop(&path, into),
            UserEvent::FolderDropped {
                path,
                into,
                action,
                ask,
            } => {
                self.folder_drop_chosen(
                    &path,
                    into,
                    action == DroppedFolderAction::AttachRoot,
                    ask.suppress_future(),
                );
            }
            UserEvent::Indexed => self.picker_indexed(),
            UserEvent::QuitRequested => self.ask_quit(),
            UserEvent::SaveChoice(choice) => self.answer_save_prompt(choice),
            UserEvent::Overwrite(confirmation, choice) => {
                let id = confirmation.id;
                if self
                    .editor
                    .document(id)
                    .is_some_and(|doc| confirmation.matches(doc))
                {
                    self.answer_overwrite(id, choice);
                } else if matches!(choice, OverwriteChoice::Overwrite) {
                    self.notify(NoticeKind::Warning, t!("editor-disk-conflict-review-again"));
                }
            }
            UserEvent::RecreateDeleted(confirmation) => {
                if self
                    .editor
                    .document(confirmation.id)
                    .is_some_and(|doc| doc.is_deleted_on_disk() && confirmation.matches(doc))
                {
                    self.recreate_deleted(confirmation.id);
                }
            }
            UserEvent::FolderItem(path) => self.open_path(&path),
            UserEvent::NewWindow => self.new_window(None),
            // 应用层在将事件分发给窗口之前已处理。
            UserEvent::Launched(_, answer) => {
                let _ = answer.send(false);
            }
            UserEvent::Opened(_)
            | UserEvent::UpdateFound(_)
            | UserEvent::UpdateTick
            | UserEvent::UpdateState(_) => {}
            UserEvent::Move { paths, dir, ask } => {
                self.confirm_move(&paths, &dir, ask.suppress_future());
            }
            UserEvent::OpenFolderIn { path, open_in, ask } => {
                self.open_folder_in(&path, open_in == OpenIn::NewWindow, ask.suppress_future());
            }
            UserEvent::Pasted(done, failure, copying) => {
                self.copy_finished(&copying);
                self.pasted_into_tree(done, failure);
            }
            UserEvent::Copied(copies, failures, copying) => {
                self.copy_finished(&copying);
                self.copied_into_tree(copies, failures);
            }
            UserEvent::Reopen => self.reopen_window(),
            #[cfg(target_os = "macos")]
            UserEvent::OfferMoveToApplications => self.offer_move_to_applications(),
            #[cfg(target_os = "macos")]
            UserEvent::MoveToApplications { decision, ask } => {
                self.answer_move_to_applications(decision.confirmed(), ask.suppress_future());
            }
            // 只有 macOS 发出这两个事件。
            #[cfg(not(target_os = "macos"))]
            UserEvent::OfferMoveToApplications | UserEvent::MoveToApplications { .. } => {}
            UserEvent::TrafficLightsMoved => {
                self.place_traffic_lights();
                self.relayout();
                self.request_redraw();
            }
            #[cfg(target_os = "macos")]
            UserEvent::AccessibilityDisplayChanged => {
                self.window.reduce_transparency = crate::macos::reduce_transparency();
                self.request_redraw();
            }
            UserEvent::OpenSettings => self.open_settings(),
            #[cfg(target_os = "macos")]
            UserEvent::CheckForUpdates => self.check_updates_from_menu(),
            #[cfg(target_os = "macos")]
            UserEvent::DesktopMenuAction(action) => self.run_desktop_menu_action(action),
            // 编号为所弹出菜单中的序号，按记录的菜单查找对应的命令。
            UserEvent::MenuCommand(tag) => {
                let command = self.overlays.context_menu.as_ref().and_then(|menu| {
                    input::context_menu::MenuEntry::command_at(&menu.entries, tag)
                });
                if let Some(command) = command {
                    self.run_menu_command(command);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::RecoveryScanned(result) => self.preview_recovery(*result),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ConfirmRecoveryCleanup(plan) => self.clean_recovery(plan),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::RecoveryCleaned(report) => self.finish_recovery(report),
            UserEvent::ConfirmUpdateChannel(channel) => self.apply_update_channel(channel),
            UserEvent::ManualUpdatePrompt(version) => {
                self.show_action_confirm(
                    &t!("settings-update-manual-rollback-title", version = version),
                    t!("settings-update-manual-rollback-detail"),
                    t!("settings-update-manual-rollback-btn"),
                    |ok| ok.then_some(UserEvent::OpenUpdateReleases),
                );
            }
            UserEvent::OpenUpdateReleases => {
                if let Err(e) = crate::system::open_url(crate::release_notes::RELEASES) {
                    self.flash(t!(
                        "preview-markdown-link-open-failed",
                        error = e.to_string()
                    ));
                }
            }
            #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
            UserEvent::ConfirmExportPdf(pick) => self.pick(pick),
            UserEvent::DeletePlanReady(result) => self.delete_plan_ready(result),
            UserEvent::Delete { plan, ask } => {
                self.confirm_delete(plan, ask.suppress_future());
            }
            UserEvent::ApplyLinkRewrites(plan) => self.apply_link_rewrites(*plan),
            UserEvent::DropFileChoice { path, action, ask } => {
                self.finish_drop_file_choice(
                    &path,
                    action == DroppedFileAction::InsertLink,
                    ask.suppress_future(),
                );
            }
            UserEvent::StdinRead => self.poll_stdin(),
            UserEvent::ReopenEncoding(id, encoding) => self.reopen_with_encoding(id, encoding),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::SyncDone(outcome) => self.finish_sync_workspace(*outcome),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::FontTransfer(_) => {}
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ImportDone(outcome) => self.finish_import_done(*outcome),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::ExportDone(outcome) => self.finish_export_done(*outcome),
            #[cfg(not(target_arch = "wasm32"))]
            UserEvent::PrintDone(outcome) => self.finish_print_done(*outcome),
            UserEvent::TrashDone(outcome) => self.finish_delete_entries(*outcome),
            UserEvent::ImageReady => self.poll_images(),
            UserEvent::Terminal => self.poll_terminal(),
        }
    }

    /// 在事件循环空闲之前处理到期的提示、光标闪烁、动画和后台轮询。
    ///
    /// 返回本窗口下一次唤醒的时刻；无需唤醒时返回 `None`。应用层取各窗口中最早的时刻（见
    /// [`crate::plinth`]）。窗口何时退出由应用层决定，本窗口只设置 `Closing::quit_requested`。
    pub(crate) fn tick(&mut self) -> Option<Instant> {
        self.advance_save_all();
        let now = Instant::now();
        self.track_navigation();

        if self.status.until.is_some_and(|t| now >= t) {
            self.status.message = None;
            self.status.until = None;
            self.request_redraw();
        }

        if self.notice.until.is_some_and(|t| now >= t) {
            // 到期后原地淡出；淡出期间按钮不可点击。
            let (message, action) = self.clear_notice();
            let label = action.map(|a| a.label());
            self.notice.leaving = match (message, self.clock(POPUP_OUT)) {
                (Some(message), Some(clock)) => Some(NoticeGhost {
                    kind: self.notice.kind,
                    message,
                    label,
                    clock,
                }),
                _ => None,
            };
            self.request_redraw();
        }

        if self
            .preview
            .markdown
            .copied_code
            .is_some_and(|(_, until)| now >= until)
        {
            self.preview.markdown.copied_code = None;
            self.request_redraw();
        }

        let mut wake = [
            self.status.until,
            self.notice.until,
            self.preview.markdown.copied_code.map(|(_, until)| until),
            self.touch_tick(now),
            self.resize_wrap_tick(now),
        ]
        .into_iter()
        .flatten()
        .min();

        let resize = self.terminal_resize_tick(now);
        earliest(&mut wake, resize);
        let find = self.terminal_find_wake(now);
        earliest(&mut wake, find);
        let pdf_tools = self.pdf_tools_tick(now);
        earliest(&mut wake, pdf_tools);
        // 当前标签正在读取且保留上一帧未绘制时，到期仍未读取完成则绘制「正在读取」。
        if self.disk.loads.held {
            match self.holding_frame(now) {
                Some(until) => earliest(&mut wake, Some(until)),
                None => {
                    self.disk.loads.held = false;
                    self.request_redraw();
                }
            }
        }
        earliest(&mut wake, self.reading_tick(now));
        earliest(&mut wake, self.cloud_rows_tick(now));
        earliest(&mut wake, self.cloud_badge_tick(now));
        earliest(&mut wake, self.terminal_settle_tick(now));
        earliest(&mut wake, self.quick_body_tick(now));
        earliest(&mut wake, self.auto_save_tick(now));
        earliest(&mut wake, self.saved_notice_tick(now));
        earliest(&mut wake, self.status_fade_tick(now));
        let copying = self.copy_tick(now);
        earliest(&mut wake, copying);

        let tooltip_at = self
            .overlays
            .tooltip
            .since
            .map(|since| since + TOOLTIP_DELAY);

        if self.pointer.hover.has_tooltip() && !self.overlays.tooltip.shown {
            let show = tooltip_at.is_none_or(|at| now >= at);

            if show {
                self.overlays.tooltip.shown = true;
                self.request_redraw();
            } else {
                earliest(&mut wake, tooltip_at);
            }
        }
        earliest(&mut wake, self.hover_tools_tick(now));
        earliest(&mut wake, self.block_handle_hover_tick(now));

        // 后台线程唤醒界面的事件经过节流，被丢弃的最后一批结果要等到下一个有匹配的文件或搜索
        // 结束才会送达。因此搜索进行中按 `GLOBAL_POLL` 的间隔主动收取结果，
        // 避免列表长时间停留在不完整的状态。
        if self.panels.global.engine.is_running() {
            self.poll_global();
            earliest(&mut wake, Some(now + GLOBAL_POLL));
        }

        // 全局搜索的条件变化后，延迟 `SEARCH_DELAY` 到达 `global.due` 再开始搜索，合并连续的输入。
        if let Some(due) = self.panels.global.due {
            if now >= due {
                self.run_global_search();
            } else {
                earliest(&mut wake, Some(due));
            }
        }

        // 光标闪烁的定时唤醒需要同时满足：窗口有焦点、窗口可见（被完全遮挡时不绘制）、焦点位于
        // 可输入位置、当前文档可以编辑文字（或光标在差异里）、没有进行中的输入法组字；图片预览和
        // 无法打开的文件不显示光标。离上次输入超过 `BLINK_STOP` 后光标停在亮着的状态。
        let typing = self.takes_text();

        let blinking = now.duration_since(self.blink.epoch) < BLINK_STOP;

        let popup_composing = self.popup().is_some_and(|p| !p.preedit.is_empty());
        if !self.window.focused {
            // 窗口没有焦点时不显示光标（终端的光标改为绘制空心框），
            // 也不停留在失焦前所处的闪烁相位。
            if self.blink.visible {
                self.blink.visible = false;
                self.sync_blink_redraw();
            }
        } else if !self.unseen()
            && typing
            && blinking
            && self.ime.preedit.is_empty()
            && !popup_composing
        {
            let phase = now.duration_since(self.blink.epoch).as_millis() / BLINK.as_millis();
            let visible = phase.is_multiple_of(2);

            if visible != self.blink.visible {
                self.blink.visible = visible;
                self.sync_blink_redraw();
            }

            earliest(
                &mut wake,
                Some(self.blink.epoch + BLINK * (phase as u32 + 1)),
            );
        } else if !self.blink.visible {
            self.blink.visible = true;
            self.sync_blink_redraw();
        }

        earliest(&mut wake, self.tree_drag_tick(now));

        earliest(&mut wake, self.file_hover_tick(now));

        earliest(&mut wake, self.window_frame_tick(now));

        earliest(&mut wake, self.backup_tick(now));

        earliest(&mut wake, self.tab_drag_tick(now));

        earliest(&mut wake, self.changes_tick(now));

        earliest(&mut wake, self.sync_outline(now));
        earliest(&mut wake, self.outline_hover_tick(now));

        // 停止绘制后处理空闲的呈现缓冲（每块与窗口大小相同）：
        // 标记为可清除或释放，无需等到下一次绘制。
        if let Some(renderer) = &mut self.frame.renderer
            && let Some(at) = renderer.purgeable_at()
        {
            if now >= at {
                renderer.make_idle_purgeable();
                // 合成器可能还在读上一帧。即使之后没有重绘，也要唤醒重试。
                earliest(&mut wake, renderer.purgeable_at());
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        earliest(&mut wake, self.scrollbar_tick(now));

        earliest(&mut wake, self.settings_scroll_tick(now));
        earliest(&mut wake, self.writing_preview_tick(now));

        earliest(&mut wake, self.bench_wheel_tick(now));

        if let Some(monitor) = self.frame.monitor.as_mut() {
            let (expired, deadline) = monitor.idle_tick(now);
            earliest(&mut wake, deadline);
            if expired && let Some(rect) = self.performance_bounds() {
                self.request_damage_redraw(rect);
            }
        }

        earliest(&mut wake, self.markdown_image_tick(now));

        if let Some(at) = self.frame.next_frame {
            if now >= at {
                self.frame.next_frame = None;
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        #[cfg(any(target_os = "macos", windows))]
        if self.frame.dirty
            && (self.scroll_input_live() || self.scroll.wheel.glide.is_some())
            && self
                .frame
                .display_link
                .as_ref()
                .is_some_and(|l| l.is_running())
        {
            self.frame.dirty = false;
        }

        if self.frame.dirty
            && !self.unseen()
            && let Some(window) = &self.window.handle
        {
            window.request_redraw();
        }

        wake
    }

    /// 记录键盘或输入法提交引起的实际文档编辑，排除快捷键切换标签、移动光标和组字等待。
    pub(in crate::app) fn track_editor_input(&mut self, dispatch: impl FnOnce(&mut Self)) {
        let before = self.frame.monitor.as_ref().and_then(|_| {
            self.editor
                .active()
                .map(|doc| (doc.id, doc.revision, Instant::now()))
        });
        dispatch(self);
        if let Some((id, revision, start)) = before
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.id == id && doc.revision != revision)
            && let Some(monitor) = self.frame.monitor.as_mut()
        {
            monitor.edited(start);
        }
    }

    /// 在事件循环结束前收尾：等待后台保存完成，补写同意退出后的修改，记录会话状态。
    pub(crate) fn prepare_exit(&mut self) {
        // 等待后台保存的大文件写完，避免留下写入不完整的临时文件。
        self.wait_for_saves();
        // 等待后台写入完成，只接受已确认的快照。
        self.collect_backups(true);
        // 同意退出后不再定时写备份，但其他窗口仍在询问期间本窗口的文档可能再被修改，因此按当前
        // 内容再写一次备份，使下次启动恢复最新内容。未经询问直接退出时（未保存的内容均已有
        // 备份，或系统注销、关机）同样按当前内容写一次，不丢失最近的修改。
        if self.backup_pending() || !self.closing.quit_requested {
            self.back_up_for_quit();
        }
        if self.link.shared.restart_after_update.get() && self.closing.quit_requested {
            self.quit_backups();
        }
        self.remember_window();
        self.save_session();
    }

    /// 退出前是否需要询问用户：开了关闭前确认，存在退出时不会写入备份的未保存文档
    /// （[`App::kept_on_quit`]），或终端中有程序在运行（[`App::terminal_busy`]）。
    ///
    /// macOS 上为假时 `⌘Q`、注销和关机直接退出，退出前在 [`App::prepare_exit`] 中写入备份；为真时
    /// 取消本次退出，回到事件循环询问，注销和关机也随之中断。
    pub(crate) fn asks_before_quit(&self) -> bool {
        self.config.confirm_close == Some(true)
            || self.terminal_busy()
            || (self.editor.documents.iter()).any(|d| d.is_dirty() && !self.kept_on_quit(d))
    }

    /// 只在静止画面上复用上一帧的光标位置。输入、滚动或布局变化已有自己的绘制请求。
    fn blink_damage(&mut self, editor: bool) -> Option<Rect> {
        if self.frame.dirty
            || self.motion.caret_glide.is_some()
            || !self.ime.field_preedit.is_empty()
        {
            return None;
        }
        let cursor = self.ime.cursor?;
        let damage = if editor {
            let doc = self.editor.active()?;
            if !doc.extra_selections().is_empty() {
                return None;
            }
            let clip = match doc.tab_surface() {
                plinth_editor::TabSurface::Text => self.layout.text,
                plinth_editor::TabSurface::MarkdownPreview
                    if self.markdown_live() && self.live_caret_shown() =>
                {
                    self.layout.editor
                }
                _ => return None,
            };
            cursor.inset(-2.0, -2.0).intersect(clip)
        } else {
            let field_open = match self.focus {
                Focus::Search | Focus::Replace => {
                    self.layout.search.h > 0.0
                        && self.bars.goto_input.is_none()
                        && self.overlays.form_dialog.is_none()
                }
                Focus::Prompt => {
                    self.bars.goto_input.is_some()
                        && self.panels.name_input.is_none()
                        && self.overlays.form_dialog.is_none()
                }
                Focus::Dialog => {
                    self.overlays.form_dialog.is_some() && self.motion.dialog_card.motion.is_none()
                }
                _ => false,
            };
            if !field_open
                || !self.caret_unobscured()
                || self.focused_field()?.view.wheeled.is_some()
            {
                return None;
            }
            // 空输入框的插入线位于候选框锚点左侧 3 个逻辑像素，另留抗锯齿边缘。
            cursor.inset(-4.0, -2.0).intersect(self.layout.window)
        };
        (damage.w > 0.0 && damage.h > 0.0).then_some(damage)
    }

    /// 主编辑区优先切换硬件光标层，软件光标在静止时只刷新插入线周围。
    pub(in crate::app) fn sync_blink_redraw(&mut self) {
        let editor = self.hardware_caret_eligible();
        if editor
            && let Some(renderer) = &mut self.frame.renderer
            && renderer.has_hardware_carets()
        {
            renderer.set_hardware_caret_visible(self.blink.visible);
            return;
        }
        if let Some(damage) = self.blink_damage(editor) {
            self.request_damage_redraw(damage);
            return;
        }
        if (self.focus == Focus::Dialog && self.overlays.form_dialog.is_some())
            || (self.focus == Focus::Picker && self.picker_backdrop_eligible())
            || self.popup().is_some()
        {
            self.request_overlay_redraw();
        } else {
            self.request_redraw();
        }
    }
}

/// 将 `at` 并入下一次唤醒的时间，取两者中较早的一个；`at` 为 `None` 时不变。
fn earliest(wake: &mut Option<Instant>, at: Option<Instant>) {
    *wake = (*wake).into_iter().chain(at).min();
}
