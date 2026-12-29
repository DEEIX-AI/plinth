//! 窗口：状态、句柄、前后台、显示和隐藏。

use super::*;

/// 当文件名以 `.md` 或 `.markdown`（忽略大小写）结尾且前方仍有主体名称时去掉扩展名。
pub(crate) fn strip_markdown_ext(name: &str) -> &str {
    let bytes = name.as_bytes();
    for ext in [".markdown", ".md"] {
        if bytes.len() > ext.len()
            && bytes[bytes.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
        {
            return &name[..bytes.len() - ext.len()];
        }
    }
    name
}

impl App {
    /// 是否为光标所在位置最上层的窗口。
    ///
    /// 只在 macOS 上查询，见 [`under_cursor`](crate::macos::under_cursor)；其他系统只把鼠标移动
    /// 发给光标下最上层的窗口，恒为是。
    pub(crate) fn under_cursor(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(window) = &self.window.handle {
            let log = &self.frame.frame_log;
            return log.time_query(|| crate::macos::under_cursor(window));
        }
        true
    }

    /// macOS 上 winit 在按下和松开前先派发事件坐标。系统查询的是此刻的全局指针，
    /// 可能与事件不一致。被遮挡时清除悬停，但点击仍需使用事件坐标。
    pub(in crate::app) fn window_cursor_moved(&mut self, x: f32, y: f32, under_cursor: bool) {
        if !under_cursor {
            self.pointer.mouse = (x, y);
            if self.settings.standalone {
                match self.pointer.drag {
                    Drag::Settings(SettingsDrag::SidebarTransparency { track, .. }) => {
                        self.drag_sidebar_transparency(track, x);
                    }
                    Drag::Settings(SettingsDrag::Slider { setting, track, .. }) => {
                        self.drag_setting_slider(setting, track, x);
                    }
                    _ => {}
                }
            }
            self.cursor_left();
            return;
        }
        self.frame.frame_log.pointer_moved();
        self.pointer.cursor_inside = true;
        self.on_mouse_move(x, y);
    }

    /// 是否认为光标位于窗口内：收到过鼠标移动，且此后没有按光标离开处理。
    pub(crate) fn cursor_inside(&self) -> bool {
        self.pointer.cursor_inside
    }

    /// 处理光标离开窗口：清除悬停状态，并解除标签宽度的锁定。
    pub(crate) fn cursor_left(&mut self) {
        let prev_header_tools = self.closed_header_tools_present();
        let prev_terminal_hover = self.terminal_button_present();
        if self.markdown_layout_guides() {
            self.request_redraw();
        }
        self.pointer.cursor_inside = false;
        self.pointer.header_hit = None;
        self.pointer.hover_tools = None;
        self.preview.markdown.image_hover = None;
        self.pointer.cursor_icon_dirty = true;
        if self.settings.open {
            self.settings.hover = None;
            self.preview_colorway(None);
            self.dismiss_hover_preview();
            self.settings.preview_hover = Default::default();
        }
        self.clear_outline_hover();
        if self.tabs.width_lock.take().is_some() {
            self.request_redraw();
        }
        if self.settings.open
            || self.overlays.alert.is_some()
            || self.overlays.form_dialog.is_some()
        {
            self.request_overlay_redraw();
        }
        self.set_hover(Hover::None);
        self.overlays.tooltip.warm_until = None;
        if self.closed_header_tools_present() != prev_header_tools
            || self.terminal_button_present() != prev_terminal_hover
        {
            self.track_modules();
            self.relayout();
            self.request_redraw();
        }
    }

    /// 处理双击顶栏空白处。
    ///
    /// macOS 上执行系统偏好中的标题栏双击动作（缩放或最小化），其他平台切换最大化。
    pub(in crate::app) fn title_bar_double_click(&self) {
        let Some(window) = &self.window.handle else {
            return;
        };

        #[cfg(target_os = "macos")]
        crate::macos::title_bar_double_click(window);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            self.toggle_maximized();
        }
    }

    /// 告诉渲染器窗口是否在前台（有焦点且没有被完全遮住）：转入后台时马上把空闲的呈现缓冲
    /// 标成可清除。
    ///
    /// 测量模式下窗口不激活、完全透明，系统把它当作在后台；仍按前台处理，测得的内存与平时
    /// 使用时可比。
    pub(super) fn update_foreground(&mut self, foreground: bool) {
        if let Some(renderer) = &mut self.frame.renderer {
            renderer.set_foreground(foreground || self.frame.bench.silent());
        }
    }

    /// 设置窗口标题（程序坞和「窗口」菜单中显示的名字）。
    ///
    /// `AppKit` 修改标题时会重排标题栏并把那三个控制按钮恢复到默认位置，因此随后重新摆放
    /// 一次。
    pub(in crate::app) fn set_window_title(&self, title: &str) {
        if let Some(window) = &self.window.handle {
            window.set_title(title);
        }
        self.place_traffic_lights();
    }

    /// 点击程序坞图标重新显示关掉的窗口（`ShellEvent::Reopen`）：关掉时开着目录的，重新打开该目录，
    /// 标签和未保存的内容都恢复；目录已不存在或开在别的窗口里时只显示开始页。
    pub(in crate::app) fn reopen_window(&mut self) {
        let folder = self.window.reopen_folder.take();
        if let Some(folder) = folder
            && self.editor.root().is_none()
            && plinth_backend::fs::is_dir(&folder)
        {
            self.switch_folder(&folder);
            self.panels.sidebar.motion = None;
        }
        self.show_window();
    }

    /// 隐藏窗口（macOS 上关闭窗口时）：应用留在程序坞中，点击图标时由 [`App::show_window`]
    /// 重新显示。
    pub(in crate::app) fn hide_window(&mut self) {
        if let Some(window) = &self.window.handle {
            window.set_visible(false);
        }
        self.window.hidden = true;
        self.panels.sidebar.motion = None;
        self.tabs.known = None;
        self.tabs.opening.clear();
        // 最后一个窗口可能留在程序坞等待重开，隐藏时就释放屏幕监听和刷新线程。
        #[cfg(target_os = "macos")]
        {
            self.frame.display_link = None;
        }
        self.update_foreground(false);
        self.set_occluded(true);
    }

    /// 外部再次打开已经恢复的标签时应回到原文档，保留尚未落盘的内容。
    pub(crate) fn open_document(&self, canonical: &Path) -> Option<&plinth_editor::Document> {
        self.editor
            .documents
            .iter()
            .find(|doc| doc.path.as_deref() == Some(canonical))
    }

    /// 打开 `targets` 里的文件（目录跳过：已经是本窗口的目录），`文件:行:列` 跳到该位置，再把
    /// 窗口切到前台。
    pub(crate) fn open_files(&mut self, targets: &[crate::cli::Target]) {
        if !self.window.standalone_doc
            && !targets.iter().any(|t| self.is_folder(&t.path))
            && let Some(first_file) = targets.first().map(|t| t.path.as_path())
        {
            let canon = plinth_config::files::canonicalize(first_file)
                .unwrap_or_else(|_| first_file.to_path_buf());
            if self
                .editor
                .root()
                .is_none_or(|root| !canon.starts_with(root))
                && self.open_document(&canon).is_none()
                && let Some(ws_root) = self.state.recorded_workspace_for(first_file)
                && self.writing_workspace()
                && self
                    .link
                    .shared
                    .window_with(&ws_root, self.link.key)
                    .is_none()
                && self.switch_folder_for(&ws_root, targets)
            {
                self.raise();
                return;
            }
        }
        let mut opened_file = false;
        for target in targets {
            if self.is_folder(&target.path) {
                continue;
            }
            opened_file = true;
            // 从窗口外打开的文件总在新标签里打开，不替换正在看的文件。
            let new_tab = self.writing_workspace();
            if target.line.is_none() {
                self.open_external_file(&target.path, new_tab);
            } else {
                self.open_file_with(
                    &target.path,
                    crate::app::workspace::OpenTabOptions::force_new_tab(new_tab),
                );
            }
            self.note_opened_file(&target.path);
            if let Some(line) = target.line {
                self.jump_to_with_pulse(line, target.col.unwrap_or(0), 0);
            }
        }
        if self.state.sidebar_outline {
            self.restore_sidebar_view();
        }
        if !opened_file && self.editor.workspace.is_none() && self.panels.sidebar.visible {
            self.set_sidebar(false);
        }
        self.raise();
    }

    /// 窗口是否完全看不见（见 `occluded`）；看得见时，或者测量时（窗口透明，系统当它看不见）
    /// 为假。
    pub(in crate::app) fn unseen(&self) -> bool {
        self.window.occluded && !self.frame.bench.silent()
    }

    /// 窗口变得完全看不见或又看得见（`WindowEvent::Occluded`）。
    pub(super) fn set_occluded(&mut self, occluded: bool) {
        self.window.occluded = occluded;
        let unseen = self.unseen();
        if unseen {
            // 遮挡时 redraw 会提前返回，等不到 schedule_frame 停掉刷新回调。
            self.frame.next_frame = None;
            #[cfg(any(target_os = "macos", windows))]
            if let Some(link) = &mut self.frame.display_link {
                link.set_running(false);
            }
            self.preview.markdown.images.clear_recent();
            #[cfg(target_os = "macos")]
            if let Some(window) = &self.window.handle {
                self.window.vibrancy.set_visible(window, false);
            }
        }
        if let Some(renderer) = &mut self.frame.renderer {
            #[cfg(target_os = "macos")]
            if unseen {
                renderer.set_window_opaque(true);
            }
            renderer.set_occluded(unseen);
        }
        if !occluded {
            self.request_redraw();
        }
    }

    /// 本窗口的字体和字形缓存，给之后新开的窗口共用；还没有渲染器时为 `None`。
    pub(crate) fn shared_glyphs(&self) -> Option<plinth_render::SharedGlyphs> {
        if self.theme.active.fonts != plinth_theme::ThemeFonts::default() {
            return None;
        }
        self.frame.renderer.as_ref().map(Renderer::shared_glyphs)
    }

    /// 把窗口切到前台：关着的重新显示，最小化的还原。
    ///
    /// Wayland 上应用不能自行切到前台，有激活令牌（见 [`App::set_activation`]）时凭令牌请合成器
    /// 切换；其他情况请系统切换。
    pub(crate) fn raise(&mut self) {
        self.show_window();
        if let Some(window) = &self.window.handle {
            window.set_minimized(false);
            #[cfg(all(unix, not(target_os = "macos")))]
            let activated = (self.opening.activation.take())
                .is_some_and(|token| crate::wayland::activate(window, token));
            #[cfg(not(all(unix, not(target_os = "macos"))))]
            let activated = false;
            if !activated {
                window.focus_window();
            }
        }
        self.request_redraw();
    }

    /// 当前窗口是否运行在 Wayland 后端上。
    pub(crate) fn is_wayland_window(&self) -> bool {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            self.window
                .handle
                .as_ref()
                .is_some_and(|window| crate::wayland::is_wayland(window))
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            false
        }
    }

    /// 在 Wayland 上从当前窗口请求激活令牌，用于随后把另一个窗口切到前台。
    #[cfg(all(unix, not(target_os = "macos")))]
    pub(crate) fn request_wayland_activation_token(
        &self,
    ) -> Option<winit::event_loop::AsyncRequestSerial> {
        use winit::platform::startup_notify::WindowExtStartupNotify;
        let window = self
            .window
            .handle
            .as_ref()
            .filter(|window| crate::wayland::is_wayland(window))?;
        window.request_activation_token().ok()
    }

    /// 释放系统窗口句柄与渲染表面，但保留 `App` 内部界面状态（用于 Wayland 下重建设置窗口并置顶）。
    pub(crate) fn detach_window(&mut self) {
        if self.opening.glyphs_from.is_none() {
            self.opening.glyphs_from = self.shared_glyphs();
        }
        #[cfg(any(target_os = "macos", windows))]
        {
            self.frame.display_link = None;
        }
        self.window.handle = None;
        self.frame.renderer = None;
        self.window.focused = false;
        self.window.hidden = false;
        self.window.occluded = false;
        self.ime.allowed = None;
        self.ime.last_area = None;
        self.settings.snapshots.invalidate_scroll();
    }

    /// 记下新启动的 plinth 交来的激活令牌 `token`（见 [`crate::instance::launch_token`]），在下一次
    /// 建系统窗口或切到前台时使用一次。不使用 X11、Wayland 的平台上忽略。
    pub(crate) fn set_activation(&mut self, token: Option<String>) {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            self.opening.activation = token.map(winit::window::ActivationToken::from_raw);
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let _ = token;
    }

    /// 整体界面布局预设（默认为清透文档 `Document`）。
    pub(crate) fn effective_layout_preset(&self) -> plinth_config::LayoutPreset {
        self.config.ui_layout_preset.unwrap_or_default()
    }

    /// 顶栏标签页显示模式；传统测试模式恒为 `Always`，其余写作者模式默认只在多标签或分屏时展开标签栏。
    pub(crate) fn effective_tab_bar_mode(&self) -> plinth_config::TabBarMode {
        #[cfg(test)]
        if self.panels.sidebar.legacy_chrome {
            return plinth_config::TabBarMode::Always;
        }
        if let Some(mode) = self.config.ui_tab_bar_mode {
            return mode;
        }
        if self.config.ui_persistent_tabs == Some(true)
            || self.effective_layout_preset() == plinth_config::LayoutPreset::Workbench
        {
            return plinth_config::TabBarMode::Always;
        }
        plinth_config::TabBarMode::MultiOnly
    }

    /// 写作工作区多标签的绘制样式（连体 / 胶囊 / 卡片内），默认连体。
    pub(crate) fn effective_tab_style(&self) -> plinth_config::TabStyle {
        self.config
            .ui_tab_style
            .unwrap_or_else(|| match self.theme.active.layout.tab_style {
                Some(plinth_theme::ThemeTabStyle::Joined) => plinth_config::TabStyle::Joined,
                Some(plinth_theme::ThemeTabStyle::Pill) => plinth_config::TabStyle::Pill,
                None if self.theme.active.layout.tabs_inside == Some(true) => {
                    plinth_config::TabStyle::Pill
                }
                None => plinth_config::TabStyle::default(),
            })
    }

    /// 仅在 macOS 采用用户的文件图标选择；其余平台固定使用 Plinth 内置图标（或已启用的图标包）。
    pub(crate) fn effective_file_icons(&self) -> plinth_config::FileIcons {
        if cfg!(target_os = "macos") {
            self.config.ui_file_icons.unwrap_or_default()
        } else {
            plinth_config::FileIcons::Plinth
        }
    }

    /// 界面图标风格（智能 / 线性 / 填充），默认智能。
    pub(crate) fn effective_icon_style(&self) -> plinth_config::IconStyle {
        self.config.ui_icon_style.unwrap_or_default()
    }

    /// 当前是否展示完整标签条（否则在单文档模式下展示路径面包屑）。
    ///
    /// 写作工作区收起侧栏且仅余单个未固定文档时，即使设为「始终显示」也收敛为单行极简顶栏。
    pub(crate) fn tab_strip_shown(&self) -> bool {
        if self.editor.tabs().is_empty() {
            return false;
        }
        let multi_needed = self.editor.tab_count() > 1
            || self.editor.panes.is_split()
            || self.editor.tabs().iter().any(|d| d.is_pinned());
        match self.effective_tab_bar_mode() {
            plinth_config::TabBarMode::Always => {
                if self.writing_workspace() && !self.sidebar_open() {
                    multi_needed
                } else {
                    true
                }
            }
            plinth_config::TabBarMode::MultiOnly => multi_needed,
        }
    }

    /// 是否在写作工作区的侧栏、面包屑与标签中隐藏 `.md` / `.markdown` 扩展名。
    pub(crate) fn hide_markdown_ext(&self) -> bool {
        #[cfg(test)]
        if self.panels.sidebar.legacy_chrome {
            return false;
        }
        if !self.writing_workspace() {
            return false;
        }
        self.config.ui_hide_markdown_extension != Some(false)
    }

    /// 按当前扩展名显示配置返回展示用文档标题。
    pub(crate) fn note_display_name<'a>(&self, name: &'a str) -> &'a str {
        if self.hide_markdown_ext() {
            strip_markdown_ext(name)
        } else {
            name
        }
    }

    /// 侧栏文件树右键菜单风格：笔记优先或传统文件树。
    pub(crate) fn effective_tree_menu_style(&self) -> plinth_config::TreeMenuStyle {
        #[cfg(test)]
        if self.panels.sidebar.legacy_chrome {
            return plinth_config::TreeMenuStyle::FileExplorer;
        }
        self.config
            .ui_tree_menu_style
            .unwrap_or(plinth_config::TreeMenuStyle::NoteFirst)
    }

    /// 写作工作区侧栏双击文件时的打开位置（默认为独立窗口）。
    pub(crate) fn effective_tree_double_click(&self) -> plinth_config::TreeDoubleClick {
        self.config.ui_tree_double_click.unwrap_or_default()
    }

    /// 当前生效的状态栏显示模式（隐藏 / 底部通栏 / 悬浮胶囊）。
    pub(crate) fn status_bar_mode(&self) -> plinth_config::StatusBarMode {
        #[cfg(test)]
        if self.panels.sidebar.legacy_chrome && self.config.status_bar_mode.is_none() {
            return if self.config.status_bar != Some(false) {
                plinth_config::StatusBarMode::Bar
            } else {
                plinth_config::StatusBarMode::Hidden
            };
        }
        if let Some(mode) = self.config.status_bar_mode {
            return mode;
        }
        if let Some(on) = self.config.status_bar {
            return if on {
                if self.palette.window_frame == plinth_theme::WindowFrame::Classic {
                    plinth_config::StatusBarMode::Bar
                } else {
                    plinth_config::StatusBarMode::Floating
                }
            } else {
                plinth_config::StatusBarMode::Hidden
            };
        }
        if self.palette.window_frame == plinth_theme::WindowFrame::Classic {
            return plinth_config::StatusBarMode::Bar;
        }
        if matches!(
            self.effective_layout_preset(),
            plinth_config::LayoutPreset::Workbench
        ) {
            plinth_config::StatusBarMode::Floating
        } else {
            plinth_config::StatusBarMode::Hidden
        }
    }

    /// 是否显示底部状态栏（`Bar` 或 `Floating` 任一非隐藏模式）。
    pub(crate) fn status_bar_shown(&self) -> bool {
        self.status_bar_mode() != plinth_config::StatusBarMode::Hidden
    }

    /// 配置是否允许显示左上角主菜单按钮（`ui.menuButton`，默认显示）。
    pub(crate) fn app_menu_button_shown(&self) -> bool {
        self.config.ui_menu_button != Some(false)
    }

    /// macOS 上是否对右键菜单和单选下拉框使用系统原生 `NSMenu`（`ui.nativeMenus`，默认开启）。
    pub(crate) fn native_menus_enabled(&self) -> bool {
        cfg!(target_os = "macos") && self.config.ui_native_menus != Some(false)
    }

    /// 返回从本窗口打开的新窗口的位置（外框左上角，物理像素）和本窗口的缩放比例：比本窗口往
    /// 右下错开，形成层叠。
    ///
    /// 本窗口最小化时按最小化之前正常显示的位置（`WindowState::frame`）错开：最小化期间系统报告的位置
    /// 不在屏幕上，Windows 上为 (-32000, -32000)。本窗口隐藏，或最小化且没有记下正常显示的位置时
    /// 返回 `None`，新窗口改用上次关闭窗口时记下的位置。
    pub(crate) fn cascade_from(&self) -> Option<((f64, f64), f64)> {
        let window = self.window.handle.as_ref()?;
        if self.window.hidden {
            return None;
        }
        let (at, scale) = if window.is_minimized() == Some(true) {
            let frame = self.window.frame?;
            (frame.position?, frame.scale)
        } else {
            let at = window.outer_position().ok()?;
            ((f64::from(at.x), f64::from(at.y)), window.scale_factor())
        };
        Some((super::placement::cascaded(at, scale), scale))
    }

    /// 返回窗口当前在屏幕物理像素坐标系下的外框矩形与标签栏矩形。
    pub(crate) fn window_bounds(&self) -> Option<crate::plinth::WindowBounds> {
        let key = self.link.key?;
        if self.window.hidden || self.settings.standalone {
            return None;
        }
        let scale = self
            .window
            .handle
            .as_ref()
            .map(|w| w.scale_factor())
            .or_else(|| {
                self.frame
                    .renderer
                    .as_ref()
                    .map(|r| f64::from(r.scale_factor()))
            })
            .unwrap_or(1.0);
        let (ox, oy, ow, oh) = if let Some(window) = &self.window.handle {
            if window.is_minimized() == Some(true) {
                return None;
            }
            let pos = window.outer_position().ok()?;
            let size = window.outer_size();
            (
                f64::from(pos.x),
                f64::from(pos.y),
                f64::from(size.width),
                f64::from(size.height),
            )
        } else {
            #[cfg(test)]
            if let Some((ox, oy)) = self.window.test_origin {
                (
                    ox,
                    oy,
                    f64::from(self.layout.window.w) * scale,
                    f64::from(self.layout.window.h) * scale,
                )
            } else {
                return None;
            }
            #[cfg(not(test))]
            return None;
        };
        let t = self.layout.tabs;
        let tabs = (
            ox + f64::from(t.x) * scale,
            oy + f64::from(t.y) * scale,
            f64::from(t.w) * scale,
            f64::from(t.h) * scale,
        );
        Some(crate::plinth::WindowBounds {
            key,
            outer: (ox, oy, ow, oh),
            tabs,
            scale,
        })
    }

    /// 把窗口内逻辑坐标 `(x, y)` 换算成屏幕物理像素坐标。
    pub(crate) fn screen_point(&self, (x, y): (f32, f32)) -> Option<(f64, f64)> {
        let bounds = self.window_bounds()?;
        Some((
            bounds.outer.0 + f64::from(x) * bounds.scale,
            bounds.outer.1 + f64::from(y) * bounds.scale,
        ))
    }

    /// 窗口建不起来（系统窗口或渲染器）：还有别的窗口时只放弃这一个（标成关掉，应用层去掉它），
    /// 否则结束。
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn give_up_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.settings.standalone || self.link.shared.others() {
            self.window.handle = None;
            self.window.hidden = true;
        } else {
            event_loop.exit();
        }
    }

    /// 窗口是否处于全屏；隐藏的窗口不算。
    pub(crate) fn is_fullscreen(&self) -> bool {
        let window = self.window.handle.as_ref().filter(|_| !self.window.hidden);
        window.is_some_and(|window| window.fullscreen().is_some())
    }

    /// 让窗口进入全屏；macOS 上窗口独占一个桌面空间。
    pub(crate) fn enter_fullscreen(&self) {
        if let Some(window) = &self.window.handle {
            window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
    }

    /// 切换无边框全屏状态（非 macOS 桌面端菜单与全屏命令共用）。
    pub(in crate::app) fn toggle_fullscreen(&mut self) {
        let next = (!self.is_fullscreen()).then_some(winit::window::Fullscreen::Borderless(None));
        if let Some(window) = &self.window.handle {
            window.set_fullscreen(next);
        }
        self.sync_window_corners();
        self.relayout();
        self.request_redraw();
    }

    /// 重新显示隐藏的窗口，并让它成为前台窗口；窗口没有隐藏时不做任何事。
    ///
    /// 先在隐藏的窗口上画好一帧（开始页）再显示，不会先显示关闭前的画面。
    pub(in crate::app) fn show_window(&mut self) {
        if !self.window.hidden {
            return;
        }
        self.window.hidden = false;
        self.window.reopen_folder = None;
        // macOS 可复用最后一个已关闭的窗口。回到开始页时不再沿用上篇文档的独立模式。
        if self.is_start_home() {
            self.leave_standalone_doc();
        }
        if self.editor.root().is_none()
            && self.editor.documents.is_empty()
            && self.config.effective_startup_behavior()
                == plinth_config::StartupBehavior::RestoreFilesAndFolders
            && let Some(session) = self.state.folderless_session.clone()
        {
            let restored = crate::app::restore_tabs_with(
                &mut self.editor,
                Some(&session),
                self.backup.root.as_deref(),
                true,
            );
            self.adopt_restored(restored);
            self.load_active_in_background();
        }
        self.restore_hidden_frame();
        #[cfg(target_os = "macos")]
        self.refresh_display_link();
        // 关着时系统当它看不见；显示之前先画好一帧，不等 `Occluded(false)`。
        self.set_occluded(false);
        self.relayout();
        self.request_redraw();
        self.redraw();
        if let Some(window) = &self.window.handle {
            window.set_visible(true);
            window.focus_window();
        }
    }

    /// 创建、重开、换屏时用同一次查询同步刷新回调和绘制失败后的重试间隔。
    #[cfg(target_os = "macos")]
    pub(super) fn refresh_display_link(&mut self) {
        let Some(window) = &self.window.handle else {
            return;
        };
        let rate = refresh_rate(window);
        self.frame.frame_interval = timer_interval(rate);
        if let Some(link) = &mut self.frame.display_link {
            link.refresh_display(window, rate);
        } else {
            self.frame.display_link = crate::macos::DisplayLink::new(window, rate);
        }
    }

    /// 把窗口左上角的三个控制按钮放进顶栏并垂直居中（见 `crate::macos::TrafficLights`），
    /// 并按它们的实际位置调整右侧按钮的布局。
    ///
    /// 切换窗口外观、修改标题或改变窗口大小后 `AppKit` 会把它们恢复到默认位置，因此需要再次
    /// 摆放。
    pub(super) fn place_traffic_lights(&self) {
        #[cfg(target_os = "macos")]
        if let (Some(window), Some(lights)) = (&self.window.handle, &self.link.traffic_lights)
            && let Some(end) = lights.place()
            && crate::layout::set_traffic_lights_end(end as f32)
        {
            // 每次重绘都会重新计算布局。
            window.request_redraw();
        }
    }
}

/// 返回窗口所在显示器相邻两帧的间隔。
///
/// 查询不到刷新率，或刷新率低于 30 Hz 时按 60 Hz 计算。
pub(in crate::app) fn frame_interval(window: &Window) -> Duration {
    timer_interval(refresh_rate(window))
}

fn refresh_rate(window: &Window) -> Option<u32> {
    window
        .current_monitor()
        .and_then(|m| m.refresh_rate_millihertz())
}

fn timer_interval(rate: Option<u32>) -> Duration {
    let millihertz = rate.filter(|&mhz| mhz >= 30_000).unwrap_or(60_000);
    Duration::from_micros(1_000_000_000 / u64::from(millihertz))
}

#[test]
fn scroll_pacing_timer_tracks_display_and_keeps_the_unknown_rate_fallback() {
    for (rate, micros) in [
        (Some(144_000), 6944),
        (Some(120_000), 8333),
        (Some(59_940), 16683),
        (Some(48_000), 20833),
        (Some(0), 16666),
        (None, 16666),
    ] {
        assert_eq!(timer_interval(rate), Duration::from_micros(micros));
    }
}

/// 系统窗口及其状态：窗口句柄、是否有焦点、是否隐藏、是否由应用绘制窗口按钮、保存的位置。
pub struct WindowState {
    pub(in crate::app) handle: Option<Arc<Window>>,
    /// 由系统辅助功能显示选项通知更新，保留用户原有的毛玻璃偏好。
    #[cfg(target_os = "macos")]
    pub(in crate::app) reduce_transparency: bool,
    /// 窗口当前挂载的原生材质，供整帧复用。
    #[cfg(target_os = "macos")]
    pub(in crate::app) vibrancy: crate::macos::SidebarVibrancy,
    pub(in crate::app) always_on_top: bool,
    /// 外部文件使用普通编辑界面，窗口位置和工作区现场分开保存。
    pub(crate) standalone_doc: bool,
    /// 是否由应用绘制标题栏和窗口按钮（见 `lifecycle::title_bar`）。
    pub(crate) controls: bool,
    /// 非 macOS 桌面端是否显示左上角主菜单按钮并响应单按 `Alt` 呼出。
    pub(crate) app_menu: bool,
    pub(crate) focused: bool,
    /// 是否收到过真实的窗口焦点变化事件（无头快照测试未显式切换焦点时保持活跃配色）。
    pub(in crate::app) focus_observed: bool,
    /// 窗口是否已关闭（隐藏）而应用仍在运行。
    ///
    /// macOS 上关闭窗口不退出应用，点击程序坞中的图标时重新显示窗口。
    pub(crate) hidden: bool,
    /// 窗口正常显示（未最大化、全屏或最小化）时的大小和位置，关闭时记录。
    ///
    /// 最小化期间不更新；从最小化的窗口打开新窗口时按该位置错开（见 `App::cascade_from`）。
    pub(crate) frame: Option<plinth_config::WindowFrame>,
    /// 下一次记录 `frame` 的时刻（见 `App::window_frame_tick`）；没有待记录的变化时为 `None`。
    pub(in crate::app) frame_due: Option<Instant>,
    /// 窗口四角的圆角半径（系统逻辑像素，顺序为左上、右上、右下、左下）。
    pub(in crate::app) corner_radii: [f32; 4],
    /// 窗口是否完全不可见（被遮挡、最小化或位于其他桌面）；不可见时不绘制，窗口画面标记为可清除。
    pub(in crate::app) occluded: bool,
    /// 测试中显式设置的窗口左上角物理屏幕坐标。
    #[cfg(test)]
    pub(crate) test_origin: Option<(f64, f64)>,
    /// macOS 上关掉（隐藏）窗口时开着的目录：点击程序坞图标重新显示窗口时重新打开它，退出时
    /// 记为下次启动打开的目录；窗口以其他方式显示或打开了别的目录后清除。
    pub(in crate::app) reopen_folder: Option<PathBuf>,
}

impl App {
    /// 窗口当前是否按活跃前台渲染（真实窗口及显式切换过焦点的测试按 `window.focused` 判断）。
    pub(crate) fn window_active(&self) -> bool {
        if self.window.handle.is_some() || self.window.focus_observed {
            self.window.focused
        } else {
            true
        }
    }

    /// 更新窗口焦点状态并标记已观察到真实焦点事件；失焦时立即熄灭光标。
    pub(in crate::app) fn set_window_focused(&mut self, focused: bool) {
        self.window.focus_observed = true;
        self.window.focused = focused;
        if !focused {
            self.blink.visible = false;
        }
    }
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            handle: None,
            #[cfg(target_os = "macos")]
            reduce_transparency: false,
            #[cfg(target_os = "macos")]
            vibrancy: Default::default(),
            always_on_top: false,
            standalone_doc: false,
            controls: false,
            app_menu: false,
            focused: true,
            focus_observed: false,
            hidden: false,
            frame: None,
            frame_due: None,
            corner_radii: [0.0; 4],
            occluded: false,
            #[cfg(test)]
            test_origin: None,
            reopen_folder: None,
        }
    }
}

#[cfg(test)]
#[test]
fn occlusion_cancels_frame_retry_and_revealing_requests_a_fresh_frame() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.retry_frame(web_time::Instant::now());
    assert!(app.frame.next_frame.is_some());
    app.set_occluded(true);
    assert!(app.frame.next_frame.is_none());
    app.frame.dirty = false;
    app.set_occluded(false);
    assert!(app.frame.dirty);
}
