//! `winit` 事件循环分发（`ApplicationHandler` 实现）。

use super::*;

impl Plinth {
    /// Finder 在首次 resumed 前交来启动文件。先收齐目标再决定是否恢复会话，
    /// 避免提前创建上次的窗口、取得其备份锁，并把本次请求当作第二个窗口。
    #[cfg(target_os = "macos")]
    pub(crate) fn start_macos(
        &mut self,
        mut args: crate::cli::Args,
        silent: bool,
        file_open: plinth_config::ExternalFileOpen,
        open: impl FnOnce(&mut Self, crate::cli::Args) + 'static,
    ) {
        use std::sync::Mutex;
        let Some(proxy) = self.proxy.clone().filter(|_| !silent) else {
            open(self, args);
            return;
        };
        let defer = args.targets.is_empty() && !args.one_off();
        let pending = Arc::new(Mutex::new(defer.then(Vec::new)));
        let startup = Arc::clone(&pending);
        crate::macos::on_open_files(move |targets| {
            if let Some(files) = startup.lock().unwrap().as_mut() {
                files.extend(targets);
                return;
            }
            let _ = proxy.send_event(Envelope::Process(ProcessEvent::Opened(targets)));
        });
        if !defer {
            open(self, args);
            return;
        }
        self.initial_window = Some(Box::new(move |plinth| {
            args.targets = pending.lock().unwrap().take().unwrap_or_default();
            // 独立窗口模式下，首篇使用启动窗口，其余仍按普通打开事件各自分配窗口。
            if file_open == plinth_config::ExternalFileOpen::Standalone
                && args.targets.len() > 1
                && args
                    .targets
                    .iter()
                    .all(|t| !plinth_backend::fs::is_dir(&t.path))
                && let Some(proxy) = &plinth.proxy
            {
                let _ = proxy.send_event(Envelope::Process(ProcessEvent::Opened(
                    args.targets.split_off(1),
                )));
            }
            open(plinth, args);
        }));
    }

    /// Only the initiating window gets a dialog. Sharing the status must not replay it.
    pub(crate) fn apply_update_state(&mut self, mut state: UpdateState) {
        if self.shared.restart_after_update.get() && *self.shared.update_state.borrow() != state {
            self.cancel_quit();
        }
        // 只有已验证的包能直接重启。在同一轮事件中同步版本和操作，避免菜单短暂显示旧动作。
        if let UpdateState::Ready(version) = &state {
            *self.shared.update.borrow_mut() = Some(version.clone());
        } else if matches!(*self.shared.update_state.borrow(), UpdateState::Ready(_)) {
            *self.shared.update.borrow_mut() = None;
        }
        if let UpdateState::Failed { reason, requester } = &mut state
            && let Some(key) = requester.take()
            && let Some(app) = self.by_key(key)
            && !app.window.hidden
        {
            app.show_update_failure(reason.as_ref());
        }
        #[cfg(windows)]
        if let UpdateState::InstallFailed(error) = &state
            && let Some(slot) = self.windows.first_mut()
        {
            slot.app.show_install_failure(error.message());
        }
        *self.shared.update_state.borrow_mut() = state;
        for slot in self.windows.iter_mut().chain(&mut self.settings) {
            slot.app.request_redraw();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Plinth {
    pub(crate) fn handle_font_transfer(&mut self, change: crate::font_library::Change) {
        let imported = match &change {
            crate::font_library::Change::Imported(result) => {
                Some(result.as_ref().map(Vec::len).map_err(|e| *e))
            }
            _ => None,
        };
        let changed = self.shared.font_library.borrow_mut().update(change);
        // 一次下载只写一次配置。设置窗口已关闭时，由文档窗口接收完成事件。
        if let Some(owner) = self.settings.as_mut().or_else(|| self.windows.first_mut()) {
            owner.app.finish_quick_fonts();
        }
        for slot in self.windows.iter_mut().chain(&mut self.settings) {
            slot.app.font_library_changed(changed, imported);
        }
    }

    fn check_for_updates_tick(&self) {
        #[cfg(windows)]
        if matches!(
            *self.shared.update_state.borrow(),
            UpdateState::InstallFailed(_)
        ) {
            return;
        }
        let on = self
            .windows
            .first()
            .is_some_and(|slot| slot.app.config.update_auto_check != Some(false));
        #[cfg(target_os = "macos")]
        if on {
            crate::macos::check_for_updates(None);
        }
        #[cfg(not(target_os = "macos"))]
        if on {
            crate::updates::check(None);
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Plinth {
    fn check_for_updates_tick(&self) {}
}

impl ApplicationHandler<Envelope> for Plinth {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        if let Some(open) = self.initial_window.take() {
            open(self);
        }
        for slot in self.windows.iter_mut().chain(&mut self.settings) {
            slot.app.resumed(event_loop);
        }
        self.after_event(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, envelope: Envelope) {
        match envelope {
            Envelope::Process(process) => match process {
                #[cfg(target_os = "linux")]
                ProcessEvent::AppearanceChanged => {
                    for slot in self.windows.iter_mut().chain(&mut self.settings) {
                        slot.app.refresh_portal_theme();
                    }
                }
                ProcessEvent::Launched(launch, answer) => self.launched(event_loop, launch, answer),
                ProcessEvent::Opened(targets) => self.opened(event_loop, &targets),
                #[cfg(not(target_arch = "wasm32"))]
                ProcessEvent::FontTransfer(change) => self.handle_font_transfer(change),
                ProcessEvent::UpdateFound(version) => {
                    *self.shared.update.borrow_mut() = version;
                    for slot in self.windows.iter_mut().chain(&mut self.settings) {
                        slot.app.request_redraw();
                    }
                }
                ProcessEvent::UpdateState(state) => self.apply_update_state(state),
                // 设置是各窗口同步的，看哪个窗口都一样。
                ProcessEvent::UpdateTick => self.check_for_updates_tick(),
            },
            Envelope::Window { to, event } => match event {
                // A panel click can arrive after focus has moved to another window.
                #[cfg(target_os = "linux")]
                UserEvent::Shell(crate::app::ShellEvent::PlasmaMenu(ref menu))
                    if menu.is_click() && self.menu_window.map(Recipient::Window) != Some(to) => {}
                #[cfg(target_os = "macos")]
                UserEvent::Shell(crate::app::ShellEvent::QuitRequested)
                    if self.sparkle_deadline().is_some() =>
                {
                    if self.restart_approved() {
                        event_loop.exit();
                    }
                    return;
                }
                #[cfg(target_os = "macos")]
                UserEvent::Update(crate::app::UpdateEvent::ManualPrompt(version)) => {
                    if let Some(app) = self.desktop_menu_window().and_then(|key| self.by_key(key)) {
                        if app.window.hidden {
                            app.user_event(event_loop, crate::app::ShellEvent::Reopen.into());
                        }
                        app.user_event(
                            event_loop,
                            UserEvent::Update(crate::app::UpdateEvent::ManualPrompt(version)),
                        );
                    } else {
                        let _ = crate::system::open_url(crate::release_notes::RELEASES);
                    }
                }
                #[cfg(target_os = "macos")]
                event @ (UserEvent::Shell(crate::app::ShellEvent::DesktopMenuAction(_))
                | UserEvent::Update(crate::app::UpdateEvent::CheckForUpdates)) => {
                    if let Some(app) = self.desktop_menu_window().and_then(|key| self.by_key(key)) {
                        if app.window.hidden
                            && !matches!(
                                event,
                                UserEvent::Shell(crate::app::ShellEvent::DesktopMenuAction(
                                    crate::keymap::Action::NewWindow
                                ))
                            )
                        {
                            app.user_event(event_loop, crate::app::ShellEvent::Reopen.into());
                        }
                        app.user_event(event_loop, event);
                    }
                }
                event => {
                    // 发出事件的窗口已经关掉了：后台任务的结果没有窗口接收，直接丢弃。
                    let to = if matches!(
                        event,
                        UserEvent::Shell(crate::app::ShellEvent::MenuCommand(_))
                    ) && to == Recipient::Active
                    {
                        self.menu_window
                            .map_or(Recipient::Active, Recipient::Window)
                    } else {
                        to
                    };
                    if let Some(app) = self.recipient(to) {
                        app.user_event(event_loop, event);
                    }
                }
            },
        }
        self.after_event(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(key) = self.key_of(id) else {
            return;
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        if let WindowEvent::ActivationTokenDone { serial, token } = &event
            && let Some(index) = self
                .pending_activations
                .iter()
                .position(|(pending, _)| pending == serial)
        {
            let (_, target) = self.pending_activations.remove(index);
            match target {
                ActivationTarget::Settings(from, target) => {
                    self.open_or_raise_settings(
                        event_loop,
                        from,
                        target,
                        Some(token.clone().into_raw()),
                    );
                }
                ActivationTarget::Window(target_key) => {
                    if let Some(app) = self.by_key(target_key) {
                        app.set_activation(Some(token.clone().into_raw()));
                        app.raise();
                    }
                    self.active = Some(target_key);
                }
            }
            self.after_event(event_loop);
            return;
        }
        // 右键菜单可以在没有焦点的窗口上弹出，菜单项选中的结果交给当前窗口：按下鼠标的窗口
        // 也算当前窗口，菜单的结果才回到弹出它的那个窗口。
        if matches!(
            event,
            WindowEvent::Focused(true)
                | WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                }
        ) {
            self.menu_window = Some(key);
            if self.settings.as_ref().is_none_or(|slot| slot.key != key) {
                self.active = Some(key);
            }
        }
        // 光标同一时刻只位于一个窗口上：某个窗口在光标处位于最上层并收到移动时，其余仍认为光标
        // 在内的窗口按光标离开处理。被遮挡的窗口不一定再收到移动或离开事件。
        if matches!(event, WindowEvent::CursorMoved { .. })
            && self.by_key(key).is_some_and(|app| app.under_cursor())
        {
            for slot in self.windows.iter_mut().chain(&mut self.settings) {
                if slot.key != key && slot.app.cursor_inside() {
                    slot.app.cursor_left();
                }
            }
        }
        if let Some(app) = self.by_key(key) {
            let redraw = matches!(event, WindowEvent::RedrawRequested);
            if matches!(
                event,
                WindowEvent::KeyboardInput {
                    is_synthetic: false,
                    ..
                } | WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                } | WindowEvent::MouseWheel { .. }
                    | WindowEvent::Touch(_)
            ) {
                crate::usage::activity();
            }
            app.window_event(event_loop, id, event);
            if redraw {
                crate::usage::first_frame();
            }
        }
        self.after_event(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        {
            let key = self.desktop_menu_window();
            let app = self
                .windows
                .iter()
                .chain(&self.settings)
                .find(|slot| Some(slot.key) == key);
            let context = app.map(|slot| {
                (
                    slot.app.key_context(),
                    slot.app.focus.is_field() || slot.app.has_popup_search_field(),
                )
            });
            crate::macos::refresh_desktop_menu(context, |action| {
                let mut state =
                    app.map_or_else(Default::default, |slot| slot.app.desktop_menu_state(action));
                if action == crate::keymap::Action::NewWindow && self.template.is_none() {
                    state.enabled = false;
                }
                state
            });
        }
        #[cfg(target_os = "macos")]
        if self
            .sparkle_deadline()
            .is_some_and(|at| Instant::now() >= at)
        {
            self.restart_failed();
        }
        let wake = self.next_wake();
        #[cfg(target_os = "macos")]
        let wake = wake.into_iter().chain(self.sparkle_deadline()).min();
        let ask = self.shared.restart_after_update.get()
            || self.windows.iter().any(|slot| slot.app.asks_before_quit());
        self.shared.ask_on_quit.store(ask, Ordering::Relaxed);
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(mut settings) = self.settings.take() {
            settings.app.close_settings();
        }
        // 当前窗口最后记现场：下次启动打开的是它的目录（`State::last`）。
        let active = self.active_key();
        self.windows.sort_by_key(|slot| Some(slot.key) == active);
        for slot in &mut self.windows {
            slot.app.exiting(event_loop);
        }
        self.remember_windows();
    }
}
