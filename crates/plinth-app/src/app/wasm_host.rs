//! `wasm32` 浏览器宿主桥接：围绕离屏 [`Renderer`] 与 [`App`] 提供像素导出和输入转发。

use std::path::Path;

use plinth_config::{Config, ThemeChoice};
use plinth_editor::{DocumentId, Editor, PreviewKind, PreviewMode};
use plinth_i18n::{Locale, LocaleChoice};
use plinth_render::Renderer;
use web_time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase};
use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};
use winit::window::CursorIcon;

use super::App;
use super::input::keyboard::KeyPress;
use super::scroll::ScrollTarget;
use crate::bench::Bench;

mod theme_builder;

/// 运行于浏览器 Canvas 上的无窗口 [`App`] 实例。
pub struct WebApp {
    app: App,
    rgba: Vec<u8>,
    last_active_doc: Option<DocumentId>,
}

/// 转发给 [`WebApp::key_down`] 的键盘按下事件描述。
#[derive(Debug, Clone, Copy)]
pub struct WebKeyDown<'a> {
    /// 浏览器 `KeyboardEvent.key`。
    pub key: &'a str,
    /// 浏览器 `KeyboardEvent.code`。
    pub code: &'a str,
    /// 按键产生的文本；无文本输入时为空串。
    pub text: &'a str,
    /// Shift 键是否按下。
    pub shift: bool,
    /// Control 键是否按下。
    pub ctrl: bool,
    /// Alt 键是否按下。
    pub alt: bool,
    /// Meta 键是否按下。
    pub meta: bool,
    /// 是否为长按自动重复事件。
    pub repeat: bool,
}

impl WebApp {
    /// 按给定尺寸、缩放倍率、明暗主题与工作区/初始文档路径初始化 [`WebApp`]。
    ///
    /// # Errors
    ///
    /// 当 `plinth-render` 无法加载已注册字体或初始化离屏渲染器时返回错误说明。
    pub fn new(
        width: u32,
        height: u32,
        scale: f64,
        dark: bool,
        locale: &str,
        workspace_root: &str,
        initial_file: &str,
    ) -> Result<Self, String> {
        let locale = parse_locale(locale);
        plinth_i18n::set_locale(locale);
        crate::keymap::install(&Default::default());

        let mut config = Config::default();
        config.theme = Some(if dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        });
        config.language = Some(LocaleChoice::Fixed(locale));
        config.ui_animations = Some(true);

        let editor = Editor::default();
        let mut app = App::new(editor, None, Bench::from_env(), config);
        app.select_theme(dark);
        app.window.focused = true;

        let w = width.max(320) as f32;
        let h = height.max(240) as f32;
        let s = (scale as f32).clamp(1.0, 4.0);
        let mut renderer = Renderer::offscreen(w, h, s, app.palette.frame_bg, None, None)?;
        renderer.set_foreground(true);
        app.frame.renderer = Some(renderer);
        app.measure_fonts();

        if !workspace_root.is_empty() {
            app.open_path(Path::new(workspace_root));
        }
        if !initial_file.is_empty() {
            app.open_path(Path::new(initial_file));
            if let Some(doc) = app.editor.active_mut()
                && doc.preview_kind() == Some(PreviewKind::Markdown)
            {
                doc.set_preview_mode(PreviewMode::Preview);
            }
        }
        let initial_doc_id = app.editor.active().map(|d| d.id);
        app.relayout();
        app.request_redraw();
        app.redraw();

        Ok(Self {
            app,
            rgba: Vec::new(),
            last_active_doc: initial_doc_id,
        })
    }

    fn sync_new_markdown_preview(&mut self) {
        let current = self.app.editor.active().map(|d| d.id);
        if current == self.last_active_doc {
            return;
        }
        self.last_active_doc = current;
        if let Some(doc) = self.app.editor.active()
            && doc.reading.is_none()
            && doc.preview_kind() == Some(PreviewKind::Markdown)
            && doc.preview_mode() != PreviewMode::Preview
        {
            self.app.set_preview_mode(PreviewMode::Preview);
        }
    }

    /// 调整画布逻辑尺寸与设备像素比，并触发重新排版与重绘。
    pub fn resize(&mut self, width: u32, height: u32, scale: f64) {
        let w = width.max(320) as f32;
        let h = height.max(240) as f32;
        let s = (scale as f32).clamp(1.0, 4.0);
        if let Some(renderer) = &mut self.app.frame.renderer {
            renderer.resize_offscreen(w, h, s);
        }
        self.app.relayout();
        self.app.clamp_scroll();
        self.app.request_redraw();
    }

    /// 立即绘制当前帧并返回 RGBA8 像素切片（长度 = `pixel_width * pixel_height * 4`）。
    pub fn paint_rgba(&mut self) -> &[u8] {
        self.sync_new_markdown_preview();
        self.app.redraw();
        if let Some(renderer) = &self.app.frame.renderer
            && let Some(image) = renderer.image()
        {
            image.write_rgba(&mut self.rgba);
        }
        &self.rgba
    }

    /// 仅在画面存在脏区（或尚未生成帧缓冲）时重绘并更新内部 RGBA8 缓冲。
    pub fn render_if_dirty(&mut self) -> bool {
        self.sync_new_markdown_preview();
        if !self.app.frame.dirty && !self.rgba.is_empty() {
            return false;
        }
        self.app.redraw();
        if let Some(renderer) = &self.app.frame.renderer
            && let Some(image) = renderer.image()
        {
            image.write_rgba(&mut self.rgba);
        }
        true
    }

    /// 返回内部 RGBA8 像素缓冲在 Wasm 线性内存中的只读起始指针。
    pub fn rgba_ptr(&self) -> *const u8 {
        self.rgba.as_ptr()
    }

    /// 返回内部 RGBA8 像素缓冲的字节长度。
    pub fn rgba_len(&self) -> usize {
        self.rgba.len()
    }

    /// 返回当前离屏缓冲的物理像素宽度。
    pub fn pixel_width(&self) -> u32 {
        self.app
            .frame
            .renderer
            .as_ref()
            .and_then(|r| r.image())
            .map_or(0, |img| img.width)
    }

    /// 返回当前离屏缓冲的物理像素高度。
    pub fn pixel_height(&self) -> u32 {
        self.app
            .frame
            .renderer
            .as_ref()
            .and_then(|r| r.image())
            .map_or(0, |img| img.height)
    }

    /// 转发指针移动事件（逻辑像素坐标）。
    pub fn pointer_move(&mut self, x: f64, y: f64) {
        self.app.pointer.cursor_inside = true;
        self.app.on_mouse_move(x as f32, y as f32);
    }

    /// 通知应用指针已离开画布区域。
    pub fn pointer_leave(&mut self) {
        self.app.cursor_left();
    }

    /// 转发鼠标按下事件（`button`: `0` 左键、`1` 中键、`2` 右键）。
    pub fn pointer_down(&mut self, button: u8, x: f64, y: f64) {
        self.app.pointer.cursor_inside = true;
        self.app.on_mouse_move(x as f32, y as f32);
        self.app.on_mouse_down(map_button(button));
    }

    /// 转发鼠标松开事件（`button`: `0` 左键、`1` 中键、`2` 右键）。
    pub fn pointer_up(&mut self, button: u8, x: f64, y: f64) {
        self.app.pointer.cursor_inside = true;
        self.app.on_mouse_move(x as f32, y as f32);
        self.app.on_mouse_up(map_button(button));
    }

    /// 转发滚轮/触控板滚动增量（物理像素），返回内部视图是否实际消费了本次滚动。
    pub fn wheel(&mut self, dx: f64, dy: f64) -> bool {
        wheel_with_consumed(
            &mut self.app,
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(dx, dy)),
            TouchPhase::Moved,
        )
    }

    /// 转发键盘按下事件。
    pub fn key_down(&mut self, event: WebKeyDown<'_>) {
        let WebKeyDown {
            key,
            code,
            text,
            shift,
            ctrl,
            alt,
            meta,
            repeat,
        } = event;
        let mut mods = ModifiersState::empty();
        mods.set(ModifiersState::SHIFT, shift);
        // 在 macOS 浏览器中用户习惯按 `⌘` 触发复制/查找等快捷操作；映射到 Ctrl 以对齐默认键位表。
        mods.set(ModifiersState::CONTROL, ctrl || meta);
        mods.set(ModifiersState::ALT, alt);
        mods.set(ModifiersState::SUPER, meta);
        self.app.pointer.modifiers = mods;

        let logical_key = map_logical_key(key);
        let physical_key = map_physical_key(code);
        let location = map_location(code);
        let base = if key.chars().count() == 1 {
            key.to_lowercase()
        } else {
            String::new()
        };
        let text = (!text.is_empty()).then_some(text.to_owned());
        let press = KeyPress {
            state: ElementState::Pressed,
            logical_key,
            physical_key,
            location,
            text,
            repeat,
        };
        self.app.on_key_press(&press, &base, None);
    }

    /// 转发输入法提交文本。
    pub fn ime_commit(&mut self, text: &str) {
        if !text.is_empty() {
            self.app.on_ime(Ime::Commit(text.to_owned()));
        }
    }

    /// 转发输入法组字预览文本。
    pub fn ime_preedit(&mut self, text: &str) {
        self.app.on_ime(Ime::Preedit(text.to_owned(), None));
    }

    /// 注入来自浏览器的剪贴板文本并触发应用粘贴。
    pub fn paste_text(&mut self, text: &str) {
        crate::app::editor::clipboard::set_wasm_clipboard(text.to_owned());
        self.app.paste();
    }

    /// 推进定时状态与动画，返回下一次建议唤醒的毫秒数（`0` 表示立即重绘，`-1` 表示空闲）。
    pub fn tick(&mut self) -> i32 {
        if self.app.frame.next_frame.take().is_some() {
            self.app.request_redraw();
        }
        let wake = self.app.tick();
        if self.app.frame.dirty {
            return 0;
        }
        match wake {
            Some(at) => at
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(i32::MAX as u128) as i32,
            None => -1,
        }
    }

    /// 是否存在尚未绘制到像素缓冲区的脏状态。
    pub fn needs_redraw(&self) -> bool {
        self.app.frame.dirty || self.app.frame.next_frame.is_some()
    }

    /// 关闭设置浮层。
    pub fn close_settings(&mut self) {
        self.app.close_settings();
    }

    /// 切换深色或浅色外观。
    pub fn set_dark(&mut self, dark: bool) {
        self.app.apply_theme(if dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        });
    }

    /// 切换界面语言（`"zh-CN"` 或 `"en-US"`）。
    pub fn set_locale(&mut self, locale: &str) {
        let locale = parse_locale(locale);
        plinth_i18n::set_locale(locale);
        self.app.config.language = Some(LocaleChoice::Fixed(locale));
        self.app.relayout();
        self.app.request_redraw();
    }

    /// 取出应用最近一次写入系统剪贴板的文本，供浏览器宿主写入 `navigator.clipboard`。
    pub fn take_clipboard(&mut self) -> Option<String> {
        crate::app::editor::clipboard::take_wasm_clipboard()
    }

    /// 取出一条待由浏览器宿主打开的外部链接。
    pub fn take_open_url(&mut self) -> Option<String> {
        crate::system::take_open_url()
    }

    /// 返回当前悬停状态对应的 CSS 光标名称。
    pub fn cursor_css(&self) -> &'static str {
        match self.app.pointer.cursor_icon {
            CursorIcon::Pointer => "pointer",
            CursorIcon::Text => "text",
            CursorIcon::EwResize => "ew-resize",
            CursorIcon::NsResize => "ns-resize",
            CursorIcon::NeswResize => "nesw-resize",
            CursorIcon::NwseResize => "nwse-resize",
            CursorIcon::Grab => "grab",
            CursorIcon::Grabbing => "grabbing",
            CursorIcon::ColResize => "col-resize",
            CursorIcon::RowResize => "row-resize",
            CursorIcon::NotAllowed | CursorIcon::NoDrop => "not-allowed",
            CursorIcon::Copy => "copy",
            CursorIcon::Crosshair => "crosshair",
            CursorIcon::ZoomIn => "zoom-in",
            CursorIcon::ZoomOut => "zoom-out",
            _ => "default",
        }
    }
}

fn parse_locale(locale: &str) -> Locale {
    if locale.starts_with("zh") {
        Locale::ZhCn
    } else {
        Locale::EnUs
    }
}

fn map_button(button: u8) -> MouseButton {
    match button {
        1 => MouseButton::Middle,
        2 => MouseButton::Right,
        _ => MouseButton::Left,
    }
}

fn map_logical_key(key: &str) -> Key {
    match key {
        "Enter" => Key::Named(NamedKey::Enter),
        "Tab" => Key::Named(NamedKey::Tab),
        " " => Key::Named(NamedKey::Space),
        "Backspace" => Key::Named(NamedKey::Backspace),
        "Delete" => Key::Named(NamedKey::Delete),
        "Escape" => Key::Named(NamedKey::Escape),
        "ArrowUp" => Key::Named(NamedKey::ArrowUp),
        "ArrowDown" => Key::Named(NamedKey::ArrowDown),
        "ArrowLeft" => Key::Named(NamedKey::ArrowLeft),
        "ArrowRight" => Key::Named(NamedKey::ArrowRight),
        "Home" => Key::Named(NamedKey::Home),
        "End" => Key::Named(NamedKey::End),
        "PageUp" => Key::Named(NamedKey::PageUp),
        "PageDown" => Key::Named(NamedKey::PageDown),
        "Shift" => Key::Named(NamedKey::Shift),
        "Control" => Key::Named(NamedKey::Control),
        "Alt" => Key::Named(NamedKey::Alt),
        "Meta" => Key::Named(NamedKey::Super),
        _ => Key::Character(key.into()),
    }
}

fn map_physical_key(code: &str) -> PhysicalKey {
    let key_code = match code {
        "KeyA" => KeyCode::KeyA,
        "KeyB" => KeyCode::KeyB,
        "KeyC" => KeyCode::KeyC,
        "KeyD" => KeyCode::KeyD,
        "KeyE" => KeyCode::KeyE,
        "KeyF" => KeyCode::KeyF,
        "KeyG" => KeyCode::KeyG,
        "KeyH" => KeyCode::KeyH,
        "KeyI" => KeyCode::KeyI,
        "KeyJ" => KeyCode::KeyJ,
        "KeyK" => KeyCode::KeyK,
        "KeyL" => KeyCode::KeyL,
        "KeyM" => KeyCode::KeyM,
        "KeyN" => KeyCode::KeyN,
        "KeyO" => KeyCode::KeyO,
        "KeyP" => KeyCode::KeyP,
        "KeyQ" => KeyCode::KeyQ,
        "KeyR" => KeyCode::KeyR,
        "KeyS" => KeyCode::KeyS,
        "KeyT" => KeyCode::KeyT,
        "KeyU" => KeyCode::KeyU,
        "KeyV" => KeyCode::KeyV,
        "KeyW" => KeyCode::KeyW,
        "KeyX" => KeyCode::KeyX,
        "KeyY" => KeyCode::KeyY,
        "KeyZ" => KeyCode::KeyZ,
        "Digit0" => KeyCode::Digit0,
        "Digit1" => KeyCode::Digit1,
        "Digit2" => KeyCode::Digit2,
        "Digit3" => KeyCode::Digit3,
        "Digit4" => KeyCode::Digit4,
        "Digit5" => KeyCode::Digit5,
        "Digit6" => KeyCode::Digit6,
        "Digit7" => KeyCode::Digit7,
        "Digit8" => KeyCode::Digit8,
        "Digit9" => KeyCode::Digit9,
        "Comma" => KeyCode::Comma,
        "Period" => KeyCode::Period,
        "Slash" => KeyCode::Slash,
        "Minus" => KeyCode::Minus,
        "Equal" => KeyCode::Equal,
        "BracketLeft" => KeyCode::BracketLeft,
        "BracketRight" => KeyCode::BracketRight,
        "Enter" => KeyCode::Enter,
        "Space" => KeyCode::Space,
        "Tab" => KeyCode::Tab,
        "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Escape" => KeyCode::Escape,
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowDown" => KeyCode::ArrowDown,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        _ => return PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Unidentified),
    };
    PhysicalKey::Code(key_code)
}

fn map_location(code: &str) -> KeyLocation {
    if code.ends_with("Left") {
        KeyLocation::Left
    } else if code.ends_with("Right") {
        KeyLocation::Right
    } else if code.starts_with("Numpad") {
        KeyLocation::Numpad
    } else {
        KeyLocation::Standard
    }
}

/// 在不改动桌面端核心滚动逻辑的前提下，转发滚轮事件并返回内部视图是否消费了滚动。
fn wheel_with_consumed(app: &mut App, delta: MouseScrollDelta, phase: TouchPhase) -> bool {
    let (x, y) = app.pointer.mouse;
    if let Some(pane) = app.background_pane_at(x, y) {
        let before = app.with_pane(pane, |p| WheelSnapshot::capture(p, (x, y)));
        app.on_wheel_event(delta, phase);
        let after = app.with_pane(pane, |p| WheelSnapshot::capture(p, (x, y)));
        return before.changed(&after);
    }
    let before = WheelSnapshot::capture(app, (x, y));
    app.on_wheel_event(delta, phase);
    let after = WheelSnapshot::capture(app, (x, y));
    before.changed(&after)
}

#[derive(Debug, Clone, PartialEq)]
struct WheelSnapshot {
    target: ScrollTarget,
    pane: Option<f32>,
    editor: Option<(f64, f32)>,
    base: (f32, f64),
    table: Option<(f32, f32, f32, f64)>,
    json: ((f32, f32), f32),
    pdf: (f32, f32, f32, f32),
    settings: (f32, f32, f32, f32),
    picker: (f32, f32, f32),
    popup: f32,
    suggest: f32,
    diagram: Option<(f32, f32)>,
    picture: Option<(f32, f32, f32, f32)>,
    terminal: (f64, f32),
    line_heights: (f32, f32),
    terminal_active_alt: bool,
}

impl WheelSnapshot {
    fn capture(app: &App, (x, y): (f32, f32)) -> Self {
        let target = app.scroll_target_at(x, y);
        Self {
            target,
            pane: app.pane_scroll(target),
            editor: app.editor.active().map(|d| (d.scroll_line, d.scroll_x)),
            base: app.preview.base.active_scroll(),
            table: app
                .editor
                .active()
                .and_then(|d| d.table.as_deref())
                .map(|t| (t.tab_scroll, t.card_scroll, t.scroll.0, t.scroll.1)),
            json: (app.preview.json.pan, app.preview.json.zoom),
            pdf: (
                app.preview.pdf.scroll,
                app.preview.pdf.scroll_x,
                app.preview.pdf.strip_scroll,
                app.preview.pdf.zoom,
            ),
            settings: (
                app.settings.scroll,
                app.settings.font_subpage().map_or(0.0, |s| s.chain_scroll),
                app.settings.font_subpage().map_or(0.0, |s| s.panel_scroll),
                app.settings
                    .theme_studio()
                    .map_or(0.0, |s| s.source_editor.view.scroll),
            ),
            picker: (
                app.overlays.picker.scroll,
                app.overlays.picker.folder_scroll,
                app.overlays.picker.input.view.scroll,
            ),
            popup: app
                .popup()
                .map_or(0.0, |p| p.levels.iter().map(|l| l.scroll).sum()),
            suggest: app.preview.markdown.suggest.scroll,
            diagram: app.preview.markdown.diagram.as_ref().map(|d| d.pan),
            picture: app
                .shown_picture()
                .and_then(|(p, area)| app.preview.picture_view.settled(p, area))
                .map(|r| (r.x, r.y, r.w, r.h)),
            terminal: (
                app.terminal.tab().map_or(0.0, |t| t.scroll_position().0),
                app.terminal.strip.scroll,
            ),
            line_heights: (app.editor_line_height(), app.fonts.terminal_line_height),
            terminal_active_alt: matches!(target, ScrollTarget::Terminal)
                && app.terminal.tab().is_some_and(|t| {
                    t.modes.has(plinth_pty::protocol::Modes::ALT_SCREEN)
                        || (!app.pointer.modifiers.shift_key()
                            && t.ended.is_none()
                            && plinth_pty::input::wants_mouse(t.modes))
                }),
        }
    }

    fn changed(&self, other: &Self) -> bool {
        if self.terminal_active_alt || other.terminal_active_alt {
            return true;
        }
        let ne32 = |a: f32, b: f32| (a - b).abs() > 1e-4;
        let ne64 = |a: f64, b: f64| (a - b).abs() > 1e-6;
        let pane_changed = match (self.pane, other.pane) {
            (Some(a), Some(b)) => ne32(a, b),
            _ => self.pane != other.pane,
        };
        let editor_changed = match (self.editor, other.editor) {
            (Some((al, ax)), Some((bl, bx))) => ne64(al, bl) || ne32(ax, bx),
            _ => self.editor != other.editor,
        };
        let table_changed = match (self.table, other.table) {
            (Some(a), Some(b)) => {
                ne32(a.0, b.0) || ne32(a.1, b.1) || ne32(a.2, b.2) || ne64(a.3, b.3)
            }
            _ => self.table != other.table,
        };
        let diagram_changed = match (self.diagram, other.diagram) {
            (Some(a), Some(b)) => ne32(a.0, b.0) || ne32(a.1, b.1),
            _ => self.diagram != other.diagram,
        };
        let picture_changed = match (self.picture, other.picture) {
            (Some(a), Some(b)) => {
                ne32(a.0, b.0) || ne32(a.1, b.1) || ne32(a.2, b.2) || ne32(a.3, b.3)
            }
            _ => self.picture != other.picture,
        };
        pane_changed
            || editor_changed
            || ne32(self.base.0, other.base.0)
            || ne64(self.base.1, other.base.1)
            || table_changed
            || ne32(self.json.0.0, other.json.0.0)
            || ne32(self.json.0.1, other.json.0.1)
            || ne32(self.json.1, other.json.1)
            || ne32(self.pdf.0, other.pdf.0)
            || ne32(self.pdf.1, other.pdf.1)
            || ne32(self.pdf.2, other.pdf.2)
            || ne32(self.pdf.3, other.pdf.3)
            || ne32(self.settings.0, other.settings.0)
            || ne32(self.settings.1, other.settings.1)
            || ne32(self.settings.2, other.settings.2)
            || ne32(self.settings.3, other.settings.3)
            || ne32(self.picker.0, other.picker.0)
            || ne32(self.picker.1, other.picker.1)
            || ne32(self.picker.2, other.picker.2)
            || ne32(self.popup, other.popup)
            || ne32(self.suggest, other.suggest)
            || diagram_changed
            || picture_changed
            || ne64(self.terminal.0, other.terminal.0)
            || ne32(self.terminal.1, other.terminal.1)
            || ne32(self.line_heights.0, other.line_heights.0)
            || ne32(self.line_heights.1, other.line_heights.1)
    }
}

// The canvas host exposes no upload actions, pending work, or transport.
// Shared menu and settings handlers use the same capability checks as the desktop host.
impl App {
    pub(super) fn local_upload_target(&self) -> Option<std::ops::Range<usize>> {
        None
    }
    pub(super) fn has_image_upload_result(&self) -> bool {
        false
    }
    pub(super) fn upload_clicked_image(&mut self) {}
    pub(super) fn upload_document_images(&mut self) {}
    pub(super) fn show_last_image_upload(&mut self) {}
    pub(super) fn cancel_image_upload(&mut self) {}
    pub(super) fn retry_insert_upload(&mut self) {}
    pub(super) fn upload_tick(&mut self, _: Instant) -> Option<Instant> {
        None
    }
    pub(crate) fn upload_notice_rect(&self) -> Option<plinth_render::Rect> {
        None
    }
    pub(super) fn check_image_upload_permission(&mut self) {}
}

impl App {
    pub(crate) fn host_summary(&self) -> (super::image_hosts::Provider, bool, bool) {
        Default::default()
    }
    pub(crate) fn host_value(&self, _: super::image_hosts::Field) -> String {
        String::new()
    }
    pub(super) fn host_menu(&self) -> (usize, usize) {
        (0, 0)
    }
    pub(super) fn host_label(&self, index: usize) -> String {
        super::image_hosts::Provider::ALL
            .get(index)
            .map_or(String::new(), |p| p.title().into())
    }
    pub(super) fn choose_host(&mut self, _: usize) {}
    pub(super) fn set_host_value(
        &mut self,
        _: super::image_hosts::Field,
        _: &str,
    ) -> Result<(), &'static str> {
        Ok(())
    }
    pub(super) fn set_host_auto(&mut self, _: bool) {}
    pub(super) fn inserted_images(&mut self, _: super::editor::paste::InsertedImages<'_>) {}
}

impl App {
    pub(crate) fn host_port(&self) -> Option<u16> {
        None
    }
    pub(super) fn save_host_port(&mut self, _: Option<u16>) -> Result<(), &'static str> {
        Ok(())
    }
    pub(super) fn reload_image_hosts(&mut self) {}
}
