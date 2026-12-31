//! 键盘与快捷键。组字及上屏见同级的 composition 模块。
//!
//! 设置浮层打开时只处理浮层自己的按键；否则先匹配键位表中的快捷键，再按焦点分发给编辑区、
//! 各输入框、文件树和搜索结果。

use web_time::Instant;

use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, KeyLocation, NamedKey, PhysicalKey};
#[cfg(not(target_arch = "wasm32"))]
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

use plinth_core::Lines;
use plinth_core::Selection;
use plinth_editor::{Command, EntryKind, segment_name};

use crate::app::{App, Focus, ResultRow};
use crate::field::{Direction, TextField, Unit, Vertical};
use crate::keymap::{self, Action, Context, Lookup, Os, Stroke};
use crate::theme::KEYS_ROW;

/// 文件树键入跳转的重置间隔（毫秒，经验值）。
///
/// 两次键入相隔超过该值时，重新从第一个字符开始匹配。该间隔足以连续键入文件名的前几个字符，
/// 停顿后的新一次查找也不会接在旧字符之后。
const TYPE_RESET: std::time::Duration = std::time::Duration::from_millis(800);

/// 与平台无关的按键描述，供桌面事件循环与 `wasm32` 宿主共用。
#[derive(Clone)]
pub(in crate::app) struct KeyPress {
    pub state: ElementState,
    pub logical_key: Key,
    pub physical_key: PhysicalKey,
    pub location: KeyLocation,
    pub text: Option<String>,
    pub repeat: bool,
}

impl App {
    /// 处理键盘按下事件 `event`。
    ///
    /// 要退出时置 `Closing::quit_requested`，由应用层结束事件循环。
    ///
    /// 处理顺序：取消文件树拖动、关闭「⋯」菜单、设置浮层（模态）、键位表中的快捷键，
    /// 最后按焦点分发。
    pub(in crate::app) fn on_key(&mut self, event: &KeyEvent) {
        #[cfg(not(target_arch = "wasm32"))]
        let base_key = event.key_without_modifiers();
        #[cfg(target_arch = "wasm32")]
        let base_key = event.logical_key.clone();
        let base = match base_key {
            Key::Character(s) => s.to_lowercase(),
            _ => String::new(),
        };
        let press = KeyPress {
            state: event.state,
            logical_key: event.logical_key.clone(),
            physical_key: event.physical_key,
            location: event.location,
            text: event.text.as_deref().map(str::to_owned),
            repeat: event.repeat,
        };
        self.on_key_press(&press, &base, Some(event));
    }

    /// 响应键盘呼出右键菜单快捷键（`ContextMenu` / `Shift+F10` / macOS `⌃↩`）。
    fn open_context_menu_from_keyboard(&mut self) -> bool {
        use crate::app::input::context_menu::MenuTarget;

        if self.settings.open
            || self.overlays.form_dialog.is_some()
            || self.overlays.alert.is_some()
            || self.overlays.picker.open
            || self.overlays.context_menu.is_some()
        {
            return false;
        }
        let (target, at) = match self.focus {
            Focus::Editor => {
                let Some(target) = self.keyboard_editor_menu() else {
                    return false;
                };
                let at = self.ime.cursor.map_or(
                    (self.layout.editor.x + 24.0, self.layout.editor.y + 24.0),
                    |c| (c.x, c.bottom() + 2.0),
                );
                (target, at)
            }
            Focus::Tree => {
                let Some(ws) = self.sidebar_tree() else {
                    return false;
                };
                let (path, at) = if let Some(sel) = ws.selected
                    && let Some(entry) = ws.rows().get(sel)
                {
                    let path = entry.path.clone();
                    let (_, row) = self.tree_row_geometry(sel);
                    (Some(path), (row.x + 24.0, row.bottom() + 2.0))
                } else {
                    (
                        None,
                        (self.layout.sidebar.x + 24.0, self.layout.sidebar.y + 48.0),
                    )
                };
                (MenuTarget::Tree(path), at)
            }
            Focus::Terminal if self.terminal.open => (
                MenuTarget::Terminal(None),
                (self.layout.terminal.x + 24.0, self.layout.terminal.y + 32.0),
            ),
            _ => return false,
        };
        self.open_context_menu(target, at);
        if let Some(popup) = self.popup_mut() {
            popup.opened_on_press = None;
            popup.jump_edge(false);
        }
        true
    }

    /// 按 [`KeyPress`] 与未修饰基础字符 `base` 分发一次键盘事件。
    pub(in crate::app) fn on_key_press(
        &mut self,
        event: &KeyPress,
        base: &str,
        raw_terminal: Option<&KeyEvent>,
    ) {
        let observation = self.trace_key(event, base);
        self.dispatch_key_press(event, base, raw_terminal);
        self.discard_displaced_composition();
        self.trace_result(observation);
    }

    fn dispatch_key_press(
        &mut self,
        event: &KeyPress,
        base: &str,
        raw_terminal: Option<&KeyEvent>,
    ) {
        self.motion.caret_glide = None;
        self.cancel_elastic();
        self.track_tap_key(event.state, &event.logical_key, event.repeat);
        if event.state != ElementState::Pressed {
            return;
        }
        // 部分平台也会给 Tab、回车等附带控制字符。它们没有开始新的文字输入，
        // 不能取消对上一轮候选提交目标的检查。
        if event
            .text
            .as_deref()
            .is_some_and(|s| !s.is_empty() && !s.chars().any(char::is_control))
            && (self.pointer.modifiers - winit::keyboard::ModifiersState::SHIFT).is_empty()
            && self.ime.preedit.is_empty()
            && self.ime.field_preedit.is_empty()
        {
            self.ime.composition = None;
        }
        let m = self.pointer.modifiers;
        let cmd = if cfg!(target_os = "macos") {
            m.super_key()
        } else {
            m.control_key()
        };
        let review_input = self.focus == Focus::Editor
            && match event.logical_key {
                Key::Named(NamedKey::Tab) => {
                    m.is_empty() || m == winit::keyboard::ModifiersState::SHIFT
                }
                Key::Named(NamedKey::Enter) => m.is_empty(),
                _ => false,
            };
        if !review_input && event.logical_key != Key::Named(NamedKey::Shift) {
            self.diff.review_focus = None;
        }
        // 非英文输入法下按住主修饰键时，把空/控制字符/全角或 CJK 标点归一化回键帽字符，
        // 让设置/弹窗/输入框里的 `cmd && base == ...` 分支与键位表保持一致。
        let normalized_base = cmd
            .then(|| keymap::shortcut_base(&event.logical_key, base, event.physical_key, m))
            .flatten()
            .map(|c| c.to_string());
        let base = normalized_base.as_deref().unwrap_or(base);

        self.reset_blink();
        self.request_redraw();
        self.scroll.keyed = true;

        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) && self.cancel_active_drag() {
            return;
        }
        // 输入法组字期间，Esc 优先取消组字，不误关弹窗、菜单或设置页。
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && self.dismiss_composition_on_escape()
        {
            if let Some(popup) = self.popup_mut() {
                popup.preedit.clear();
            }
            self.request_redraw();
            return;
        }

        // 「⋯」菜单打开时，按任意键（单独按修饰键除外）都会先关闭菜单；按的是 `Esc` 时只关闭
        // 菜单，不再继续处理。
        let modifier = matches!(
            event.logical_key,
            Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt | NamedKey::Super)
        );
        if !modifier {
            self.dismiss_tooltip();
            if self.pointer.modality != crate::ui::InputModality::Keyboard {
                self.pointer.modality = crate::ui::InputModality::Keyboard;
                if self.overlays.alert.is_some()
                    || self.overlays.form_dialog.is_some()
                    || self.overlays.picker.open
                {
                    self.request_overlay_redraw();
                }
            }
        }
        let stroke = self.stroke_of(&event.logical_key, base, event.physical_key, event.location);
        if !modifier && self.preview.markdown.toolbar.is_some() {
            let copying = stroke.is_some_and(|stroke| {
                matches!(
                    self.lookup_shortcut(stroke, self.pending_chord),
                    Lookup::Run(actions) if matches!(actions.first(), Some(Action::Copy | Action::MarkdownCopy | Action::MarkdownCopyPlain | Action::MarkdownCopyHtml | Action::MarkdownCopyRich))
                )
            });
            if !copying {
                self.preview.markdown.toolbar = None;
            }
        }
        // 窗口内的提示框、菜单打开时，按键只给它们。
        if self.alert_key(&event.logical_key, cmd) || self.popup_key(event, base, cmd) {
            return;
        }
        // 表单模态对话框优先级高于设置页（例如从工作区设置页弹出的重命名弹窗）。
        if self.overlays.form_dialog.is_some() {
            self.on_key_dialog(event, base, cmd);
            return;
        }
        // 设置浮层是模态的：打开期间只处理它自己的按键，其他快捷键不会传到下层。
        if self.settings.open {
            self.on_key_settings(event, base, cmd);
            return;
        }

        // 全屏查看图时，关闭、缩放等按键先交给查看器处理。
        if self.diagram_view_key(&event.logical_key, base, cmd) {
            return;
        }
        // 同一候选操作可能同时带来平台按键。先交给输入法，避免浮层、补全、
        // 编辑器分别响应一次。保留明确的命令快捷键，例如切换到源码。
        if !cmd && self.markdown_candidate_key(&event.logical_key) {
            return;
        }
        if self.seamless_popover_key(event, base, cmd) {
            return;
        }

        if self.focus == Focus::RightSidebar
            && !cmd
            && !m.alt_key()
            && !m.control_key()
            && self.right_panel_key(&event.logical_key, event.repeat)
        {
            return;
        }

        // 链接地址的补全列表开着时，选择、写入和关掉列表的键先给它。
        if self.suggest_key(&event.logical_key) {
            return;
        }

        // 键盘呼出右键菜单：Windows/Linux 的 ContextMenu / Shift+F10，macOS 15 的 Ctrl+Return。
        let open_ctx_key = matches!(event.logical_key, Key::Named(NamedKey::ContextMenu))
            || (m.shift_key()
                && !cmd
                && !m.alt_key()
                && !m.control_key()
                && matches!(event.logical_key, Key::Named(NamedKey::F10)))
            || (cfg!(target_os = "macos")
                && m.control_key()
                && !cmd
                && !m.alt_key()
                && !m.shift_key()
                && matches!(event.logical_key, Key::Named(NamedKey::Enter)));
        if open_ctx_key && self.open_context_menu_from_keyboard() {
            return;
        }

        // 启用标题级别快捷键时，源码/实时 Markdown 下均支持 ⌘1–⌘6 快速套用对应级标题。
        if self.config.markdown_heading_shortcuts_typora == Some(true)
            && self.focus == Focus::Editor
            && self.active_is_markdown()
            && cmd
            && !m.shift_key()
            && !m.alt_key()
            && let Some(action) = typora_heading_shortcut(base)
        {
            self.run_action(action);
            return;
        }

        // 快捷键都定义在键位表中，先查表；不是快捷键的按键（打字、方向键、回车）再交给
        // 焦点所在的部件。
        if let Some(stroke) = stroke
            && self.on_shortcut(stroke)
        {
            // 快捷键把焦点挪走了：标签上正在改的名字照输入的算。
            if self.focus != Focus::TerminalRename {
                self.finish_terminal_rename(true);
            }
            if self.focus != Focus::BaseCell && self.preview.base.cell_edit.is_some() {
                let _ = self.commit_base_cell();
            }
            if self.focus != Focus::BaseFilterValue {
                self.commit_base_filter_value();
            }
            return;
        }

        if self.focus == Focus::Editor
            && !modifier
            && !self.overlays.picker.open
            && let Some(id) = self.preview.markdown.property_focus.take()
            && event.logical_key == Key::Named(NamedKey::Escape)
            && self.editor.active().is_some_and(|doc| doc.id == id)
            && self.preview.markdown.property_expanded.contains(&id)
        {
            self.set_property_panel_open(false);
            self.preview.markdown.focused = true;
            return;
        }

        if review_input && self.review_key(&event.logical_key, event.repeat) {
            return;
        }

        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && self.panels.right_sidebar.peek
        {
            self.close_right_sidebar_sheet();
            return;
        }
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && self.panels.sidebar.peek
            && !self.sidebar_open()
            && !self.overlays.picker.open
            && !matches!(
                self.focus,
                Focus::Prompt
                    | Focus::Picker
                    | Focus::Search
                    | Focus::Replace
                    | Focus::TerminalFind
                    | Focus::TerminalRename
                    | Focus::BaseCell
                    | Focus::BaseFilterValue
            )
            && !self
                .editor
                .workspace
                .as_ref()
                .is_some_and(|ws| self.focus == Focus::Tree && ws.multi_selected())
        {
            self.close_sidebar_sheet();
            return;
        }

        match self.focus {
            Focus::Editor
                if self.start_page_shown()
                    && !cmd
                    && !self.pointer.modifiers.control_key()
                    && event.text.as_deref().is_some_and(|text| {
                        !text.is_empty() && !text.chars().any(char::is_control)
                    }) =>
            {
                self.open_picker();
                self.on_key_picker(event, base, cmd);
            }
            Focus::Editor => {
                self.with_markdown_key(|app| app.on_key_editor(event, cmd));
            }
            Focus::Search | Focus::Replace => self.on_key_search(event, base, cmd),
            Focus::Prompt => self.on_key_prompt(event, base, cmd),
            Focus::Picker => self.on_key_picker(event, base, cmd),
            // 设置浮层打开时已在上方处理，不会执行到这里。
            Focus::Setting
            | Focus::Settings
            | Focus::ExtensionSearch
            | Focus::KeySearch
            | Focus::SettingsSearch
            | Focus::FontSearch
            | Focus::FontSample
            | Focus::ThemeStudioField
            | Focus::ThemeStudioSource
            | Focus::Dialog => {}
            Focus::Tree => self.on_key_tree(&event.logical_key),
            Focus::GlobalQuery
            | Focus::GlobalReplace
            | Focus::GlobalInclude
            | Focus::GlobalExclude => self.on_key_panel_field(event, base, cmd),
            Focus::Results => self.on_key_results(event),
            Focus::RightSidebar => {}
            Focus::Terminal => {
                if let Some(raw) = raw_terminal {
                    self.on_key_terminal(raw);
                }
            }
            // 这两个输入框使用终端的键位表，Windows、Linux 的 Ctrl+V 不在表中，在此处理。
            Focus::TerminalFind | Focus::TerminalRename if cmd && base == "v" => self.paste(),
            Focus::TerminalFind => self.on_key_terminal_find(event, base, cmd),
            Focus::TerminalRename => self.on_key_terminal_rename(event, base, cmd),
            Focus::BaseSearch | Focus::BaseCell | Focus::BaseFilterValue => {
                self.base_key(event, base, cmd);
            }
        }
    }

    /// 返回当前焦点对应的键位上下文，键位表按它划分适用范围。
    pub(crate) fn key_context(&self) -> Context {
        match self.focus {
            Focus::Editor if self.markdown_keys() => Context::Markdown,
            Focus::Editor => Context::Editor,
            Focus::Search => Context::Find,
            Focus::Replace => Context::Replace,
            Focus::Tree if self.tree_rows_visible() => Context::Tree,
            Focus::Tree => Context::Other,
            // 终端的查找框、标签上改名字的输入框也按终端的键位：`⌘W` 关的是终端标签，`⌘F` 回到
            // 终端的查找，不进入编辑区（编辑用的快捷键见 `run_action`，留给输入框）。
            Focus::Terminal | Focus::TerminalFind | Focus::TerminalRename => Context::Terminal,
            focus if focus.in_panel() => Context::Panel,
            _ => Context::Other,
        }
    }

    /// 将一次按键转换为 [`Stroke`]，参数含义见 [`Stroke::from_event`]。
    ///
    /// 输入法正在组字时，它接管的按键属于组字，不作为快捷键。
    pub(in crate::app) fn stroke_of(
        &self,
        key: &Key,
        base: &str,
        physical: PhysicalKey,
        location: KeyLocation,
    ) -> Option<Stroke> {
        let composing = !self.ime.preedit.is_empty() || !self.ime.field_preedit.is_empty();
        // 输入法组字期间，不抢走输入法经 `Process` 接管的按键；但 macOS 的 `⌘` 组合键
        // 不属于输入法组字，允许继续匹配（例如中文组字期间按 `⌘/` 切换源码模式）。
        if composing && *key == Key::Named(NamedKey::Process) && !self.pointer.modifiers.super_key()
        {
            return None;
        }
        Stroke::from_event(key, base, physical, location, self.pointer.modifiers)
    }

    /// 应用是否在当前的上下文中绑定了按键 `stroke`，含两步组合键的第一步。
    #[cfg(all(test, unix, feature = "experimental-modules"))]
    pub(in crate::app) fn binds(&self, stroke: Stroke) -> bool {
        let lookup = self.lookup_shortcut(stroke, None);
        !matches!(lookup, Lookup::None)
    }

    /// 是否已作为快捷键处理按键 `stroke`。
    ///
    /// 是快捷键则执行并返回 `true`；是两步组合键的第一步则等待第二步，同样返回 `true`。
    /// 不是快捷键时返回 `false`，按键交给焦点所在的部件。
    pub(in crate::app) fn on_shortcut(&mut self, stroke: Stroke) -> bool {
        // 程序开始运行或输入策略改变后，旧的组合键等待不能继续截获程序输入。
        if self.focus == Focus::Terminal
            && self.pending_chord.is_some()
            && (!self.terminal_at_prompt()
                || self.config.terminal_application_priority == Some(true))
        {
            self.pending_chord = None;
            self.status.message = None;
        }

        if let Some(first) = self.pending_chord.take() {
            self.status.message = None;
            if stroke.key == keymap::KeyCode::Escape {
                return true;
            }
            match self.lookup_shortcut(stroke, Some(first)) {
                Lookup::Run(actions)
                    if actions
                        .iter()
                        .any(|&a| self.run_action(self.keyboard_action(a))) => {}
                _ => {
                    let keys =
                        format!("{} {}", first.label(Os::CURRENT), stroke.label(Os::CURRENT));
                    self.flash(plinth_i18n::t!("cmd-chord-unassigned", keys = keys));
                }
            }
            return true;
        }

        match self.lookup_shortcut(stroke, None) {
            Lookup::Run(actions)
                if self.focus == Focus::Terminal
                    && self.run_terminal_shortcut(stroke, &actions) =>
            {
                true
            }
            Lookup::Run(actions) => actions
                .into_iter()
                .any(|a| self.run_action(self.keyboard_action(a))),
            Lookup::Chord => {
                self.pending_chord = Some(stroke);
                let key = stroke.label(Os::CURRENT);
                // 状态栏提示在第二步到来之前一直保留，不自动消失（`StatusState::until` 为 `None`）。
                self.status.message = Some(plinth_i18n::t!("cmd-chord-pending", key = key));
                self.status.until = None;
                self.request_redraw();
                true
            }
            Lookup::None => false,
        }
    }

    /// 返回按键触发 `action` 时实际执行的命令。
    ///
    /// macOS 上没有打开的标签时，「关闭标签页」的快捷键改为关闭窗口：关掉最后一个标签后再按
    /// 一次 `⌘W` 关闭窗口。只对按键生效，在命令面板里选「关闭标签页」不会关闭窗口。
    /// 编辑器核心 · 输入入口：方向键、换行、缩进、删除和键入。
    ///
    /// Markdown 先经 `markdown_key` 处理结构键和屏幕行移动；没被接管的按键才走通用
    /// `Command`。排查同一个键在正文、列表和表格中的差异，从这个分流点往下看。
    pub(in crate::app) fn on_key_editor(&mut self, event: &KeyPress, cmd: bool) {
        if !cmd && !event.repeat && self.setup_key(&event.logical_key) {
            return;
        }
        if self.editor.active.is_none() {
            return;
        }
        if self.editor.active().is_some_and(|d| d.diff.is_some()) {
            if !self.diff_edit_key(event, cmd) {
                self.diff_key(&event.logical_key, cmd);
            }
            return;
        }
        if self.markdown_key(&event.logical_key, cmd)
            || self.table_key(&event.logical_key, cmd)
            || self.pdf_key(&event.logical_key)
        {
            return;
        }

        let shift = self.pointer.modifiers.shift_key();
        // 带 `⌘` / `Ctrl` 但键位表中没有的组合不处理，不会被当作输入或移动。
        let control = cmd || (cfg!(target_os = "macos") && self.pointer.modifiers.control_key());

        // macOS：`⌘←` / `⌘→` 到行首行尾，`⌘↑` / `⌘↓` 到文件首尾，`⌥←` / `⌥→` 按词移动；
        // 其他平台用 `Ctrl←` / `Ctrl→` 按词移动。
        let extend = shift;
        let word = if cfg!(target_os = "macos") {
            self.pointer.modifiers.alt_key()
        } else {
            cmd
        };
        let jump = cfg!(target_os = "macos") && cmd;

        let command = match &event.logical_key {
            Key::Named(NamedKey::ArrowLeft) if jump => Command::LineStart { extend },
            Key::Named(NamedKey::ArrowRight) if jump => Command::LineEnd { extend },
            Key::Named(NamedKey::ArrowUp) if jump => Command::DocStart { extend },
            Key::Named(NamedKey::ArrowDown) if jump => Command::DocEnd { extend },
            Key::Named(NamedKey::ArrowLeft) => Command::MoveLeft { word, extend },
            Key::Named(NamedKey::ArrowRight) => Command::MoveRight { word, extend },
            // 移动行、复制行在键位表中定义；没有匹配的 `⌥↑` / `⌥↓` 组合不处理。
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
                if self.pointer.modifiers.alt_key() =>
            {
                return;
            }
            Key::Named(NamedKey::ArrowUp) => Command::MoveUp { extend },
            Key::Named(NamedKey::ArrowDown) => Command::MoveDown { extend },
            Key::Named(NamedKey::PageUp) => Command::PageUp { extend },
            Key::Named(NamedKey::PageDown) => Command::PageDown { extend },
            Key::Named(NamedKey::Home) if cmd => Command::DocStart { extend },
            Key::Named(NamedKey::End) if cmd => Command::DocEnd { extend },
            Key::Named(NamedKey::Home) => Command::LineStart { extend },
            Key::Named(NamedKey::End) => Command::LineEnd { extend },
            Key::Named(NamedKey::Enter | NamedKey::Tab) if control => return,
            Key::Named(NamedKey::Enter) => Command::Newline,
            Key::Named(NamedKey::Tab)
                if !cmd
                    && !self.pointer.modifiers.alt_key()
                    && self.step_markdown_source_table(!shift) =>
            {
                return;
            }
            Key::Named(NamedKey::Tab) if shift => Command::Outdent,
            Key::Named(NamedKey::Tab) => Command::Indent,
            Key::Named(NamedKey::Backspace) => Command::Backspace { word },
            Key::Named(NamedKey::Delete) => Command::Delete { word },
            Key::Named(NamedKey::Escape) => {
                if self.bars.find.open {
                    self.close_search();
                } else if self.virtual_tail_active() {
                    self.clear_virtual_tail();
                } else if self.caches.source_preview.last_visible
                    && let Some(doc) = self.editor.active()
                {
                    let (line, _) = doc.text().pos_to_line_col(doc.selection.head);
                    self.caches.source_preview.dismissed = Some((doc.id, doc.revision, line));
                    self.caches.source_preview.last_visible = false;
                    self.request_redraw();
                } else if let Some(doc) = self.editor.active_mut() {
                    doc.selection = Selection::point(doc.selection.head);
                }
                return;
            }
            _ => {
                // 普通字符输入；输入法提交的文字由 `Ime::Commit` 处理。
                if !control
                    && let Some(text) = &event.text
                    && !text.chars().any(char::is_control)
                {
                    self.insert_typed_text(text.to_string());
                }
                return;
            }
        };

        let head = self.editor.active().map(|d| (d.selection.head, d.revision));
        self.run(command);
        // 可编辑的 Markdown 预览：只移动了光标时，不停留在预览中不显示的块标记里。
        if let Some((head, revision)) = head
            && self.editor.active().is_some_and(|d| d.revision == revision)
        {
            self.live_settle_caret(head);
        }
    }

    /// 处理查找条（查找、替换输入框）中的按键。
    ///
    /// - 查找输入框中，`↩` 查找下一个，`⇧↩` 查找上一个；替换输入框中，`↩` 替换当前匹配
    ///   （全部替换在键位表中定义）。
    /// - `↑` / `↓`（或 `⌥↑` / `⌥↓`）翻阅历史，翻过最新一条时清空；`⇧↑` / `⇧↓` 选到开头或末尾。
    /// - `Tab` 在两个输入框之间切换。其余按键交给输入框。
    fn on_key_search(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        let shift = self.pointer.modifiers.shift_key();
        let replacing = self.focus == Focus::Replace;

        match &event.logical_key {
            Key::Named(NamedKey::Escape) => self.close_search(),
            Key::Named(NamedKey::Enter) if replacing => self.replace_current(),
            Key::Named(NamedKey::Enter) => self.find_next(shift),
            Key::Named(NamedKey::ArrowUp) if !shift => self.edit_field(|f| f.recall(true)),
            Key::Named(NamedKey::ArrowDown) if !shift => self.edit_field(|f| f.recall(false)),
            Key::Named(NamedKey::Tab) if self.bars.find.replace_open => {
                self.focus = if replacing {
                    Focus::Search
                } else {
                    Focus::Replace
                };
            }
            Key::Named(NamedKey::Tab) => self.focus = Focus::Editor,
            _ => self.on_key_field(event, base, cmd),
        }
    }

    /// 处理侧栏搜索面板四个输入框中的按键。
    fn on_key_panel_field(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        let shift = self.pointer.modifiers.shift_key();

        match &event.logical_key {
            Key::Named(NamedKey::Escape) => self.leave_panel(),
            // 替换输入框中 `↩` 执行替换；其余输入框中 `↩` 跳到下一处，`⇧↩` 跳到上一处。
            Key::Named(NamedKey::Enter) => {
                if let Some(field) = self.focused_field() {
                    field.remember();
                }

                match self.focus {
                    Focus::GlobalReplace => self.replace_from_field(),
                    _ => self.step_from_field(shift),
                }
            }
            Key::Named(NamedKey::ArrowUp) if !shift => self.edit_field(|f| f.recall(true)),
            Key::Named(NamedKey::ArrowDown) if !shift => self.edit_field(|f| f.recall(false)),
            Key::Named(NamedKey::Tab) => self.cycle_panel_focus(shift),
            _ => self.on_key_field(event, base, cmd),
        }
    }

    /// 处理搜索结果列表中的按键。
    ///
    /// `↑` `↓` 移动选中项，`Home` `End` 选中第一行、最后一行，`PageUp` `PageDown` 翻一页，
    /// `←` `→` 折叠或展开文件，回车打开并将焦点移到编辑区，
    /// 空格打开但焦点留在列表，`⌫` 从结果中移除。
    fn on_key_results(&mut self, event: &KeyPress) {
        self.results_key(&event.logical_key);
    }

    /// 执行搜索结果列表中按键 `key` 的操作，见 [`App::on_key_results`]。
    pub(in crate::app) fn results_key(&mut self, key: &Key) {
        let shift = self.pointer.modifiers.shift_key();
        let selected = self.panels.global.selected_row();
        let row = selected.and_then(|i| self.panels.global.rows().get(i).copied());

        match key {
            Key::Named(NamedKey::Escape) => self.focus = Focus::GlobalQuery,
            Key::Named(NamedKey::ArrowUp) => self.step_result(-1, false),
            Key::Named(NamedKey::ArrowDown) => self.step_result(1, false),
            Key::Named(NamedKey::Home) => self.jump_result(0),
            Key::Named(NamedKey::End) => self.jump_result(usize::MAX),
            Key::Named(NamedKey::PageDown) => {
                let page = self.result_page();
                self.jump_result(selected.map_or(0, |i| i.saturating_add(page)));
            }
            Key::Named(NamedKey::PageUp) => {
                let page = self.result_page();
                self.jump_result(selected.map_or(0, |i| i.saturating_sub(page)));
            }
            Key::Named(NamedKey::ArrowLeft) => match row {
                Some(ResultRow::File(f)) => self.set_result_collapsed(f, true),
                // 在匹配或展开提示行上按 `←` 回到该文件标题行。
                Some(ResultRow::Match(f, _) | ResultRow::More(f, _)) => {
                    let path = self.panels.global.engine.results[f].path.clone();
                    self.panels.global.selected = Some((path, None));
                }
                None => {}
            },
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(ResultRow::File(f)) = row {
                    self.set_result_collapsed(f, false);
                }
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => match (row, selected) {
                (Some(ResultRow::File(_) | ResultRow::More(..)), Some(i)) => {
                    self.click_result(i, false)
                }
                (Some(ResultRow::Match(..)), Some(i)) => {
                    // 回车在普通标签中打开并进入编辑区；空格留在结果列表，按预览标签的设置打开。
                    let enter = matches!(key, Key::Named(NamedKey::Enter));
                    self.open_result(i, crate::app::workspace::ResultOpen::from_commit(enter));
                }
                _ => {}
            },
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                if let Some(i) = selected {
                    self.dismiss_row(i);
                }
            }
            Key::Named(NamedKey::Tab) => self.cycle_panel_focus(shift),
            _ => {}
        }

        self.request_redraw();
    }

    /// 处理 `Esc`：在笔记侧栏返回文件树，项目搜索交还编辑区焦点。
    fn leave_panel(&mut self) {
        self.ime.field_preedit.clear();
        if self.notebook_sidebar() {
            self.show_files();
            return;
        }
        self.focus = if self.editor.active.is_some() {
            Focus::Editor
        } else {
            Focus::GlobalQuery
        };
    }

    /// 处理跳转条和文件树「输入名字」行中的按键。
    fn on_key_prompt(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        let name_input = self.panels.name_input.is_some();

        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                if name_input {
                    self.close_name_input();
                } else {
                    self.close_prompt();
                    self.focus = Focus::Editor;
                }
            }
            Key::Named(NamedKey::Enter) => self.submit_prompt(),
            Key::Named(NamedKey::Tab) if name_input => self.finish_name_input(),
            _ => self.on_key_field(event, base, cmd),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn extension_browser_key(&mut self, event: &KeyPress) -> bool {
        use crate::layout::{PluginAction, SettingsPage, SettingsPart};
        let Key::Named(key) = event.logical_key else {
            return false;
        };
        let activate = matches!(key, NamedKey::Enter | NamedKey::Space);
        if !(matches!(key, NamedKey::ArrowDown | NamedKey::ArrowUp)
            || activate && self.focus == Focus::Settings)
            || !matches!(self.focus, Focus::Settings | Focus::ExtensionSearch)
            || self.settings.selected.page() != Some(SettingsPage::Extensions)
            || self.extension_browser().view == crate::app::CatalogView::Preferences
            || self.settings_searching()
            || !self.extensions_enabled()
        {
            return false;
        }
        // An empty or busy list must not activate preferences hidden behind it.
        if self.plugin_transfer_active() || activate && event.repeat {
            return true;
        }
        let layout = self.extensions_layout_in(&self.settings_layout());
        let Some(row) = layout.items.get(layout.selected) else {
            return true;
        };
        let area = layout.scroll_body;
        if activate {
            match row.target {
                SettingsPart::Plugin(PluginAction::SelectRelease(i)) => {
                    self.manage_plugin(PluginAction::Preview(i))
                }
                SettingsPart::Plugin(PluginAction::SelectLocal(i))
                    if key == NamedKey::Space && row.toggle.is_some() =>
                {
                    self.toggle_extension(i)
                }
                SettingsPart::Plugin(PluginAction::SelectLocal(i)) => {
                    let target =
                        crate::app::input::context_menu::DesktopMenuTarget::ExtensionItem(i);
                    let anchor = row.rect.intersect(area);
                    self.open_context_menu(target.into(), (anchor.x, anchor.bottom()));
                }
                SettingsPart::Plugin(PluginAction::SelectBackup(i)) if key == NamedKey::Enter => {
                    self.manage_plugin(PluginAction::Restore(i))
                }
                _ => {}
            }
        } else {
            let next = if key == NamedKey::ArrowDown {
                (layout.selected + 1).min(layout.items.len() - 1)
            } else {
                layout.selected.saturating_sub(1)
            };
            let row = &layout.items[next];
            let shift = (row.rect.y - area.y).min(0.) + (row.rect.bottom() - area.bottom()).max(0.);
            self.settings.scroll = (self.settings.scroll + shift).clamp(0., layout.max_scroll());
            if let SettingsPart::Plugin(action) = row.target {
                self.manage_plugin(action);
            }
            self.request_redraw();
        }
        true
    }

    /// 处理设置浮层打开时的全部按键。
    ///
    /// - 在字体输入框里：`↩` 提交（名字不对时停留在输入框），`Esc` 放弃这次改动（不关闭浮层），
    ///   `Tab` 离开输入框并跳到下一项（名字不对时退回原值），其余交给输入框。
    /// - 写作预览自动播放，`Esc` 返回入口。入口聚焦时，方向键不会改动原设置。
    /// - 不在输入框里：`↑` `↓` 在设置项之间移动，`Tab` / `⇧Tab` 也经过预览入口，`←` `→` 改值，`↩` 或空格激活，
    ///   `Esc`、`⌘,` 或 `⌘W` 关闭浮层。
    fn on_key_settings(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        self.preview_colorway(None);
        let shift = self.pointer.modifiers.shift_key();
        if self.dismiss_hover_preview() && matches!(event.logical_key, Key::Named(NamedKey::Escape))
        {
            return;
        }

        // 修改快捷键时，按键都记作新键。
        if self.settings.key_edit.is_some() {
            let location = event.location;
            if let Some(stroke) =
                self.stroke_of(&event.logical_key, base, event.physical_key, location)
            {
                self.key_edit_stroke(stroke);
            }
            return;
        }
        if self.settings.standalone && cmd && base == "," {
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        if !cmd && self.extension_browser_key(event) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if cmd
            && base == "f"
            && matches!(self.focus, Focus::Settings | Focus::ExtensionSearch)
            && self.settings.selected.page() == Some(crate::layout::SettingsPage::Extensions)
            && !self.settings_searching()
            && self.extensions_enabled()
            && !self.plugin_transfer_active()
        {
            if self.extension_browser().view == crate::app::CatalogView::Preferences {
                self.manage_plugin(crate::layout::PluginAction::Browse(
                    crate::app::CatalogView::Installed,
                ));
            }
            self.settings.scroll = 0.;
            self.focus = Focus::ExtensionSearch;
            self.settings.extension_query.select_all();
            self.reset_blink();
            self.request_redraw();
            return;
        }
        if self.focus == Focus::ExtensionSearch {
            match &event.logical_key {
                Key::Named(NamedKey::Escape)
                    if !self.settings.extension_query.text().is_empty() =>
                {
                    self.settings.extension_query.set_text("");
                    self.settings.extension_detail_scroll = 0.;
                    self.settings.scroll = 0.;
                    self.request_redraw();
                }
                Key::Named(NamedKey::Escape | NamedKey::Enter) => {
                    self.focus = Focus::Settings;
                    self.request_redraw();
                }
                _ if cmd && base == "v" => self.paste(),
                _ => self.on_key_field(event, base, cmd),
            }
            return;
        }
        if self.focus == Focus::KeySearch {
            self.on_key_search_keys(event, base, cmd);
            return;
        }
        if self.focus == Focus::SettingsSearch {
            self.on_key_settings_search(event, base, cmd);
            return;
        }
        if self.focus == Focus::ThemeStudioField {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => self.theme_studio_commit_field(),
                Key::Named(NamedKey::Escape) => self.theme_studio_cancel_field(),
                _ if cmd && base == "v" => self.paste(),
                _ => self.on_key_field(event, base, cmd),
            }
            return;
        }
        if self.focus == Focus::ThemeStudioSource {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.focus = Focus::Settings;
                    self.request_redraw();
                }
                _ if cmd
                    && base == "s"
                    && self.settings.theme_studio().is_some_and(|s| s.source_copy) =>
                {
                    self.theme_studio_save();
                }
                _ if cmd && matches!(base, "s" | "Enter") => {
                    self.theme_studio_apply_source();
                }
                _ if cmd && base == "v" => self.paste(),
                _ => self.on_key_field(event, base, cmd),
            }
            return;
        }
        if self.font_chain_drag().is_some() {
            if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                self.pointer.drag = crate::app::Drag::None;
                self.update_cursor_icon();
                self.request_redraw();
            }
            return;
        }
        if self.settings.font_subpage().is_some_and(|s| s.show_filters) {
            match &event.logical_key {
                Key::Named(NamedKey::Escape | NamedKey::Enter) => self.font_toggle_filters(),
                Key::Named(NamedKey::Tab) => self.font_subpage_focus_search(),
                Key::Named(NamedKey::PageDown) => self.settings_scroll_by(-130.),
                Key::Named(NamedKey::PageUp) => self.settings_scroll_by(130.),
                _ if cmd && base == "f" => self.font_subpage_focus_search(),
                _ => {}
            }
            return;
        }
        if matches!(self.focus, Focus::FontSearch | Focus::FontSample) {
            match &event.logical_key {
                Key::Named(NamedKey::Tab)
                    if self.focus == Focus::FontSearch
                        && self
                            .settings
                            .font_subpage()
                            .is_some_and(|s| s.tab != crate::app::settings::FontTab::Online) =>
                {
                    self.focus = Focus::FontSample;
                    self.reset_blink();
                    self.request_redraw();
                }
                Key::Named(NamedKey::Tab) => self.font_subpage_focus_search(),
                Key::Named(NamedKey::Enter)
                    if self.focus == Focus::FontSearch
                        && (cmd
                            || self
                                .settings
                                .font_subpage()
                                .is_some_and(|s| s.search.text().contains(['/', '\\']))) =>
                {
                    self.font_subpage_submit_custom()
                }
                Key::Named(NamedKey::Enter | NamedKey::Escape) => {
                    self.focus = Focus::Settings;
                    self.request_redraw();
                }
                _ if cmd && base == "f" => self.font_subpage_focus_search(),
                _ if cmd && base == "v" => self.paste(),
                _ => self.on_key_field(event, base, cmd),
            }
            return;
        }
        if cmd && matches!(base, "," | "w") {
            self.close_settings();
            return;
        }

        if self.settings.preview.is_some() {
            match &event.logical_key {
                Key::Named(
                    NamedKey::Escape | NamedKey::Tab | NamedKey::Enter | NamedKey::Space,
                ) => {
                    self.settings.keyboard = true;
                    self.close_writing_preview();
                    if matches!(event.logical_key, Key::Named(NamedKey::Tab)) && !shift {
                        self.settings_move(true);
                    }
                }
                _ if cmd && base == "f" => self.focus_settings_search(),
                _ => {}
            }
            return;
        }

        if self.focus == Focus::Setting {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => self.settings_commit_field(),
                Key::Named(NamedKey::Escape) => self.settings_cancel_field(),
                Key::Named(NamedKey::Tab) => self.settings_move(!shift),
                // 复制、剪切和全选由输入框自己处理；粘贴不在 `on_key_field` 中，
                // 需要单独调用 `paste`。
                _ if cmd && base == "v" => self.paste(),
                _ => self.on_key_field(event, base, cmd),
            }
            return;
        }

        if let Some(studio) = self.settings.theme_studio() {
            let picker_open = studio.color_picker.is_some();
            match &event.logical_key {
                Key::Named(NamedKey::Escape) if picker_open => {
                    self.theme_studio_close_picker();
                }
                Key::Named(NamedKey::Escape) => {
                    self.close_theme_studio();
                }
                Key::Named(NamedKey::ArrowLeft) if self.pointer.modifiers.alt_key() => {
                    self.close_theme_studio();
                }
                Key::Named(NamedKey::ArrowDown) => self.settings_scroll_by(-46.0),
                Key::Named(NamedKey::ArrowUp) => self.settings_scroll_by(46.0),
                Key::Named(NamedKey::PageDown) => {
                    let page = self.settings_scroll_area().0.h * 0.85;
                    self.settings_scroll_by(-page);
                }
                Key::Named(NamedKey::PageUp) => {
                    let page = self.settings_scroll_area().0.h * 0.85;
                    self.settings_scroll_by(page);
                }
                _ => {}
            }
            return;
        }

        if self.settings.font_subpage().is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Tab) => self.font_subpage_focus_search(),
                Key::Named(NamedKey::Escape | NamedKey::Backspace) => {
                    self.close_font_subpage();
                }
                Key::Named(NamedKey::ArrowLeft) if self.pointer.modifiers.alt_key() => {
                    self.close_font_subpage();
                }
                Key::Named(NamedKey::ArrowDown) => self.settings_scroll_by(-46.0),
                Key::Named(NamedKey::ArrowUp) => self.settings_scroll_by(46.0),
                Key::Named(NamedKey::PageDown) => {
                    let page = self.settings_scroll_area().0.h * 0.85;
                    self.settings_scroll_by(-page);
                }
                Key::Named(NamedKey::PageUp) => {
                    let page = self.settings_scroll_area().0.h * 0.85;
                    self.settings_scroll_by(page);
                }
                _ if cmd && base == "f" => self.font_subpage_focus_search(),
                _ => {}
            }
            return;
        }

        if self.settings.selected.has_preview() {
            match &event.logical_key {
                Key::Named(NamedKey::Enter | NamedKey::Space) if self.settings.preview_focus => {
                    self.open_writing_preview(self.settings.selected);
                    return;
                }
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)
                    if self.settings.preview_focus =>
                {
                    return;
                }
                Key::Named(NamedKey::Tab)
                    if self.settings.preview_focus == shift
                        && self.can_preview_setting(self.settings.selected) =>
                {
                    self.settings.preview_focus = !shift;
                    self.settings.keyboard = true;
                    self.settings_scroll_setting_into_view(self.settings.selected);
                    self.request_redraw();
                    return;
                }
                Key::Named(
                    NamedKey::Shift | NamedKey::Control | NamedKey::Super | NamedKey::Alt,
                ) => return,
                _ => self.settings.preview_focus = false,
            }
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) if self.settings_searching() => {
                self.cancel_settings_search();
            }
            Key::Named(NamedKey::Escape) => {
                if !self.close_settings_subpage() {
                    self.close_settings();
                }
            }
            Key::Named(NamedKey::ArrowDown) => self.settings_move(true),
            Key::Named(NamedKey::ArrowUp) => self.settings_move(false),
            Key::Named(NamedKey::Tab) => {
                let previous = self.settings.selected;
                self.settings_move(!shift);
                if shift && self.settings.selected != previous {
                    self.settings.preview_focus = self.can_preview_setting(self.settings.selected);
                }
            }
            Key::Named(NamedKey::ArrowLeft) => self.settings_step(false),
            Key::Named(NamedKey::ArrowRight) => self.settings_step(true),
            Key::Named(NamedKey::Enter) if self.settings_searching() => {
                if self.settings_layout().row(self.settings.selected).is_some() {
                    self.settings_open_result(self.settings.selected);
                }
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => self.settings_activate(),
            _ if cmd && base == "f" => self.focus_settings_search(),
            // 直接打字即开始搜索：焦点移到搜索框，这个字写进去。
            Key::Character(_) if !cmd && !self.pointer.modifiers.control_key() => {
                if self.settings_searching() {
                    self.focus = Focus::SettingsSearch;
                } else {
                    self.focus_settings_search();
                }
                self.on_key_field(event, base, cmd);
            }
            _ => {}
        }
    }

    /// `↓` 和 `Tab` 进入搜索结果，`↩` 跳到选中的设置项，`Esc` 先清空搜索框。
    /// 搜索框为空时关闭设置，其余交给输入框。
    fn on_key_settings_search(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        match &event.logical_key {
            Key::Named(NamedKey::ArrowDown | NamedKey::Tab) => self.settings_enter_results(),
            Key::Named(NamedKey::Enter) if self.settings_searching() => {
                if self.settings_layout().row(self.settings.selected).is_some() {
                    self.settings_open_result(self.settings.selected);
                }
            }
            Key::Named(NamedKey::Escape)
                if self.settings.search.text().is_empty() && self.settings.subpage.is_none() =>
            {
                self.close_settings();
            }
            Key::Named(NamedKey::Escape) => self.cancel_settings_search(),
            _ if cmd && matches!(base, "," | "w") => self.close_settings(),
            _ if cmd && base == "v" => self.paste(),
            _ => self.on_key_field(event, base, cmd),
        }
    }

    /// 处理表单对话框打开时的全部按键。
    ///
    /// `Tab`、`⇧Tab` 在各部件之间移动键盘焦点，`Esc`、`⌘W` 关闭对话框。焦点在名称上时
    /// `↩` 创建，其余按键交给输入框；焦点在其他部件上时，空格和 `↩` 激活该部件。
    fn on_key_dialog(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        if !self.dialog_key(&event.logical_key, base, cmd) {
            self.on_key_field(event, base, cmd);
        }
    }

    /// 处理对话框自身响应的按键（见 [`App::on_key_dialog`]）；按键须交给名称输入框时返回 `false`。
    pub(in crate::app) fn dialog_key(&mut self, key: &Key, base: &str, cmd: bool) -> bool {
        let on_name = self.overlays.form_dialog.as_ref().is_none_or(|d| {
            matches!(
                d.focus,
                crate::layout::DialogPart::Branch
                    | crate::layout::DialogPart::Second
                    | crate::layout::DialogPart::Third
            )
        });
        match key {
            Key::Named(NamedKey::Escape) => self.close_form_dialog(),
            Key::Named(NamedKey::Tab) => self.form_focus_move(self.pointer.modifiers.shift_key()),
            _ if cmd && base == "w" => self.close_form_dialog(),
            Key::Named(NamedKey::Enter) if on_name => self.submit_form_dialog(),
            Key::Named(NamedKey::Enter | NamedKey::Space) if !on_name => self.form_activate(),
            _ if !on_name => {}
            _ if cmd && base == "v" => self.paste(),
            _ => {
                // 名称即将被修改，上一次提交失败的原因不再适用。
                if let Some(dialog) = &mut self.overlays.form_dialog {
                    dialog.error = None;
                }
                return false;
            }
        }
        true
    }

    /// 处理快捷键页搜索框中的按键：先交给 `keys_page_stroke`，未处理的再交给输入框。
    fn on_key_search_keys(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        let stroke = self.stroke_of(&event.logical_key, base, event.physical_key, event.location);
        if let Some(stroke) = stroke
            && self.keys_page_stroke(stroke)
        {
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::ArrowDown) => self.settings_scroll_by(-KEYS_ROW),
            Key::Named(NamedKey::ArrowUp) => self.settings_scroll_by(KEYS_ROW),
            // `⇧Tab` 回到上一项（格式化页的最后一项）；`Tab` 不处理，搜索框已是最后一项。
            Key::Named(NamedKey::Tab) if self.pointer.modifiers.shift_key() => {
                self.settings_move(false)
            }
            Key::Named(NamedKey::Tab) => {}
            _ if cmd && matches!(base, "," | "w") => self.close_settings(),
            _ if cmd && base == "v" => self.paste(),
            _ => self.on_key_field(event, base, cmd),
        }
    }

    /// 是否已处理快捷键页上的一次按键 `stroke`。
    ///
    /// 录制按键时，按键写入搜索框，`Esc` 停止录制；不录制时，`Esc` 先清空搜索框，搜索框为空时
    /// 关闭设置。「录制按键」的快捷键在两种状态下都用于开关录制。
    pub(in crate::app) fn keys_page_stroke(&mut self, stroke: Stroke) -> bool {
        let action = match keymap::lookup(&keymap::current(), stroke, None, Context::Keys) {
            Lookup::Run(actions) => actions.first().copied(),
            _ => None,
        };
        if action == Some(keymap::Action::RecordKeys) {
            self.toggle_recording();
            return true;
        }
        let escape = stroke.key == keymap::KeyCode::Escape && stroke.mods == keymap::Mods::NONE;
        if self.settings.recording {
            if escape {
                self.toggle_recording();
            } else {
                self.record_stroke(stroke);
            }
            return true;
        }
        if !escape {
            return false;
        }
        if self.settings.keys_query.text().is_empty() {
            if !self.close_settings_subpage() {
                self.close_settings();
            }
        } else {
            self.edit_field(|f| {
                f.set_text("");
                true
            });
        }
        true
    }

    /// 处理快速打开面板中的按键。
    ///
    /// `↑` `↓`（macOS 上还有 `⌃P` / `⌃N`）在结果之间移动选中项，`↩` 打开，`Esc` 关闭面板。
    /// 其余按键交给输入框，因为面板的输入部分就是一个普通的单行输入框。
    fn on_key_picker(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        let ctrl = cfg!(target_os = "macos") && self.pointer.modifiers.control_key();

        if event.logical_key == Key::Named(NamedKey::Escape)
            && let Some(popup) = self.overlays.picker.property.as_mut()
        {
            if popup.show_choices() {
                popup.choices_hidden = true;
                self.overlays.picker.hits.clear();
                self.place_property_picker();
            } else {
                self.close_picker();
            }
            return;
        }
        if self.overlays.picker.input.is_multiline() && self.overlays.picker.property.is_some() {
            match event.logical_key {
                Key::Named(NamedKey::Escape) => self.close_picker(),
                Key::Named(NamedKey::Enter) if cmd => self.picker_accept(),
                Key::Named(NamedKey::Enter) => self.edit_field(|f| f.insert("\n")),
                Key::Named(NamedKey::Tab) if !cmd => self.edit_field(|f| f.insert("  ")),
                _ => self.on_key_field(event, base, cmd),
            }
            return;
        }

        if let Some(at) = self.overlays.picker.add_filter_menu.take() {
            use crate::app::workspace::picker::{ModifiedFilter, SearchGroup};
            let count = 4; // 0: doc, 1: attachment, 2: 7d, 3: 30d
            match event.logical_key {
                Key::Named(NamedKey::Escape) => {}
                Key::Named(NamedKey::ArrowDown) => {
                    self.overlays.picker.add_filter_menu = Some((at + 1) % count);
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.overlays.picker.add_filter_menu = Some((at + count - 1) % count);
                }
                Key::Named(NamedKey::Enter) => {
                    let part = match at {
                        0 => crate::app::PickerPart::SearchType(Some(SearchGroup::Documents)),
                        1 => crate::app::PickerPart::SearchType(Some(SearchGroup::Attachments)),
                        2 => crate::app::PickerPart::SetModifiedFilter(Some(ModifiedFilter::Days7)),
                        _ => {
                            crate::app::PickerPart::SetModifiedFilter(Some(ModifiedFilter::Days30))
                        }
                    };
                    self.press_picker_part(part);
                }
                _ => self.on_key_field(event, base, cmd),
            }
            self.request_redraw();
            return;
        }

        if self.overlays.picker.folder_dropdown_open {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.overlays.picker.folder_dropdown_open = false;
                    self.request_redraw();
                    return;
                }
                Key::Named(NamedKey::Enter) => {
                    let sel = self.overlays.picker.folder_selected;
                    self.accept_folder_dropdown_selection(sel);
                    return;
                }
                Key::Named(NamedKey::ArrowDown) => {
                    self.move_folder_dropdown(true);
                    return;
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.move_folder_dropdown(false);
                    return;
                }
                Key::Named(NamedKey::ArrowRight)
                    if self.overlays.picker.folder_query.text().trim().is_empty() =>
                {
                    self.step_folder_dropdown_tree(true);
                    return;
                }
                Key::Named(NamedKey::ArrowLeft)
                    if self.overlays.picker.folder_query.text().trim().is_empty() =>
                {
                    self.step_folder_dropdown_tree(false);
                    return;
                }
                Key::Character(c) if ctrl && c.as_str() == "n" => {
                    self.move_folder_dropdown(true);
                    return;
                }
                Key::Character(c) if ctrl && c.as_str() == "p" => {
                    self.move_folder_dropdown(false);
                    return;
                }
                _ => {}
            }
            self.on_key_field(event, base, cmd);
            return;
        }

        if self.product_search_dialog() {
            if matches!(event.logical_key, Key::Named(NamedKey::Enter)) && cmd {
                self.picker_accept_in_new_tab();
                return;
            }
            if matches!(event.logical_key, Key::Named(NamedKey::Tab))
                && !event.repeat
                && self.pointer.modifiers.is_empty()
                && self.ime.field_preedit.is_empty()
                && self.product_search_shows_preview()
            {
                self.press_picker_part(crate::app::PickerPart::ToggleQuickPreview);
                return;
            }
            if cmd && base.eq_ignore_ascii_case("l") && self.picker_copy_selected_path() {
                return;
            }
        }

        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.close_picker();
                return;
            }
            Key::Named(NamedKey::Enter) => {
                self.picker_accept();
                return;
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.picker_move(true);
                return;
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.picker_move(false);
                return;
            }
            // macOS 上 `⌃N` / `⌃P` 也可以上下选择（Cocoa 文本系统的标准按键绑定）。
            Key::Character(c) if ctrl && c.as_str() == "n" => {
                self.picker_move(true);
                return;
            }
            Key::Character(c) if ctrl && c.as_str() == "p" => {
                self.picker_move(false);
                return;
            }
            _ => {}
        }

        self.on_key_field(event, base, cmd);
    }

    /// 处理输入框通用的按键：移动光标、选择、删除、剪贴板、撤销和键入。
    ///
    /// macOS：`⌥` 按词，`⌘←` / `⌘→` 到开头末尾，`⌘⌫` 删到开头；其他平台 `Ctrl` 按词。
    /// `Shift` 扩展选区。
    ///
    /// `⌘V` 粘贴是全局快捷键，按焦点分派，见 `App::paste`。
    pub(in crate::app) fn on_key_field(&mut self, event: &KeyPress, base: &str, cmd: bool) {
        let shift = self.pointer.modifiers.shift_key();
        let mac = cfg!(target_os = "macos");
        let unit = if mac && cmd {
            Unit::Line
        } else if (mac && self.pointer.modifiers.alt_key()) || (!mac && cmd) {
            Unit::Word
        } else {
            Unit::Char
        };

        if cmd
            && let Some(action) = keymap::field_edit_action(base, shift, keymap::Os::CURRENT)
            && action != keymap::Action::Paste
            && self.run_field_edit_action(action)
        {
            return;
        }

        let movement = |dir: Direction, unit: Unit| {
            move |f: &mut TextField| {
                f.move_caret(unit, dir, shift);
                false
            }
        };
        // 移到文字的开头或末尾。
        let edge = |dir: Direction| {
            move |f: &mut TextField| {
                f.move_to_edge(dir, shift);
                false
            }
        };

        // macOS 的文本输入约定：`⌃A` `⌃E` 到段首、段尾，`⌃F` `⌃B` 前后移动一个字符，`⌃N` `⌃P`
        // 下移、上移一行，`⌃D` `⌃H` 删除后一个、前一个字符，`⌃K` 删除到段尾。
        if mac && !cmd && self.pointer.modifiers.control_key() {
            match base {
                "a" => return self.edit_field(movement(Direction::Backward, Unit::Paragraph)),
                "e" => return self.edit_field(movement(Direction::Forward, Unit::Paragraph)),
                "f" => return self.edit_field(movement(Direction::Forward, Unit::Char)),
                "b" => return self.edit_field(movement(Direction::Backward, Unit::Char)),
                "n" | "p" => {
                    let dir = if base == "n" {
                        Vertical::Down
                    } else {
                        Vertical::Up
                    };
                    return self.edit_field(|f| {
                        f.move_vertical(dir, shift);
                        false
                    });
                }
                "d" => return self.edit_field(|f| f.delete(Unit::Char, true)),
                "h" => return self.edit_field(|f| f.delete(Unit::Char, false)),
                "k" => return self.edit_field(|f| f.delete(Unit::Paragraph, true)),
                _ => {}
            }
        }

        match &event.logical_key {
            Key::Named(NamedKey::ArrowLeft) => self.edit_field(movement(Direction::Backward, unit)),
            Key::Named(NamedKey::ArrowRight) => self.edit_field(movement(Direction::Forward, unit)),
            // `⌘↑` `⌘↓`（macOS）到文字的开头、末尾。
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if mac && cmd => {
                let dir = if *key == NamedKey::ArrowDown {
                    Direction::Forward
                } else {
                    Direction::Backward
                };
                self.edit_field(edge(dir));
            }
            // `↑` `↓`：多行输入框中上移、下移一个显示行，已在第一行、最后一行时到文字的开头、
            // 末尾；单行输入框中直接到开头、末尾。
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) => {
                let down = *key == NamedKey::ArrowDown;
                let vertical = if down { Vertical::Down } else { Vertical::Up };
                let horizontal = if down {
                    Direction::Forward
                } else {
                    Direction::Backward
                };
                self.edit_field(|f| {
                    if f.is_multiline() {
                        f.move_vertical(vertical, shift);
                    } else {
                        f.move_to_edge(horizontal, shift);
                    }
                    false
                });
            }
            // `Home` `End` 到行首、行尾；其他平台上加 `Ctrl` 到文字的开头、末尾。
            Key::Named(key @ (NamedKey::Home | NamedKey::End)) => {
                let dir = if *key == NamedKey::End {
                    Direction::Forward
                } else {
                    Direction::Backward
                };
                if cmd && !mac {
                    self.edit_field(edge(dir));
                } else {
                    self.edit_field(movement(dir, Unit::Line));
                }
            }
            // `PageUp` `PageDown`：多行输入框中移动一页；单行输入框中到开头、末尾。
            Key::Named(key @ (NamedKey::PageUp | NamedKey::PageDown)) => {
                let down = *key == NamedKey::PageDown;
                let vertical = if down { Vertical::Down } else { Vertical::Up };
                let horizontal = if down {
                    Direction::Forward
                } else {
                    Direction::Backward
                };
                self.edit_field(|f| {
                    if f.is_multiline() {
                        f.move_page(vertical, shift);
                    } else {
                        f.move_to_edge(horizontal, shift);
                    }
                    false
                });
            }
            Key::Named(NamedKey::Backspace) => self.edit_field(|f| f.delete(unit, false)),
            Key::Named(NamedKey::Delete) => self.edit_field(|f| f.delete(unit, true)),
            _ => {
                if !cmd
                    && let Some(text) = &event.text
                    && !text.chars().any(char::is_control)
                {
                    self.edit_field(|f| f.insert(text));
                }
            }
        }
    }

    /// 平铺与大纲使用同一套可见行导航，不改变隐藏的目录树选区。
    fn on_key_notebook_list(&mut self, key: &Key) {
        let Key::Named(key) = key else { return };
        if *key == NamedKey::Escape {
            if self.editor.active.is_some() {
                self.focus = Focus::Editor;
                self.request_redraw();
            }
            return;
        }
        let flat = self.sidebar_flat_list();
        let (count, current, row_h) = if flat {
            let items = &self.panels.sidebar.flat_notes.items;
            let current = self
                .editor
                .active()
                .and_then(|d| d.path.as_deref())
                .and_then(|path| items.iter().position(|item| item.path == path));
            (
                items.len(),
                current,
                crate::app::workspace::flat_list::FLAT_ROW,
            )
        } else {
            let raw = self.outline_current();
            if let Some(i) = raw
                && matches!(key, NamedKey::ArrowLeft | NamedKey::ArrowRight)
            {
                self.set_left_heading_folded(i, *key == NamedKey::ArrowLeft);
                return;
            }
            let headings = &self.panels.outline.left_visible;
            let current = raw.and_then(|i| headings.iter().position(|&row| row == i));
            (headings.len(), current, self.sidebar_list_row_height())
        };
        let Some(last) = count.checked_sub(1) else {
            return;
        };
        let page = ((self.layout.tree.h / row_h).floor() as usize)
            .saturating_sub(1)
            .max(1);
        let next = match key {
            NamedKey::Home => 0,
            NamedKey::End => last,
            NamedKey::ArrowDown => current.map_or(0, |i| (i + 1).min(last)),
            NamedKey::ArrowUp => current.map_or(last, |i| i.saturating_sub(1)),
            NamedKey::PageDown => current.map_or(0, |i| (i + page).min(last)),
            NamedKey::PageUp => current.map_or(last, |i| i.saturating_sub(page)),
            _ => return,
        };
        let top = next as f32 * row_h;
        if flat {
            if current != Some(next) {
                let path = self.panels.sidebar.flat_notes.items[next].path.clone();
                self.open_path(&path);
            }
            self.panels.sidebar.flat_notes.scroll =
                self.flat_viewport().metrics().ensure_visible(top, row_h);
        } else {
            self.jump_to_outline(self.panels.outline.left_visible[next]);
            self.panels.sidebar.left_outline_scroll = self
                .left_outline_viewport()
                .metrics()
                .ensure_visible(top, row_h);
        }
        self.focus = Focus::Tree;
        self.request_redraw();
    }

    /// 处理文件树中的按键。
    ///
    /// `↑` `↓` 移动选中项，`Home` `End` 选中第一行、最后一行，`PageUp` `PageDown` 翻一屏，
    /// 按住 `⇧` 时均扩展选区；`←` `→` 折叠、展开或跳到上一级目录；键入字母、数字跳到名称以其
    /// 开头的行（见 [`TYPE_RESET`]）；`Esc` 先将多选收回为当前行，再次按下时回到编辑区。
    /// 打开、重命名、删除在键位表中定义。
    pub(in crate::app) fn on_key_tree(&mut self, key: &Key) {
        if self.sidebar_flat_list() || self.sidebar_left_outline() {
            self.on_key_notebook_list(key);
            return;
        }
        let shift = self.pointer.modifiers.shift_key() && self.editor.workspace.is_some();
        let plain = !(self.pointer.modifiers.super_key()
            || self.pointer.modifiers.control_key()
            || self.pointer.modifiers.alt_key());
        // 翻一屏移动的行数为可见整行数减一，翻页后原来的最后一行仍然可见。
        let page = ((self.layout.tree.h / crate::theme::TREE_ROW).floor() as usize)
            .saturating_sub(1)
            .max(1);
        let Some(ws) = self
            .editor
            .workspace
            .as_mut()
            .or(self.panels.sidebar.parent_tree.as_mut())
        else {
            self.focus = Focus::Editor;
            return;
        };

        let count = ws.rows().len();

        if count == 0 {
            return;
        }

        // 还没有选中任何一行时，`↑` `↓` 先选中第一行。
        if ws.selected.is_none()
            && matches!(key, Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp))
        {
            ws.select(Some(0));
            self.scroll_tree_to(0, false);
            return;
        }

        let selected = ws.selected.unwrap_or(0).min(count - 1);
        let entry = &ws.rows()[selected];
        let is_dir = entry.kind == EntryKind::Dir;
        let mut expand = None;

        // 键入的字符追加到上一次键入的字符之后匹配，间隔超过 `TYPE_RESET` 时重新开始。只有一个
        // 字符时从下一行开始查找，连按同一字母可在以其开头的各行间轮换；多个字符时从当前行开始
        // 查找，当前行仍然匹配时选中项不变。
        if let Key::Character(typed) = key
            && plain
            && typed.chars().all(|c| !c.is_control())
        {
            let now = Instant::now();
            let mut word = match self.panels.tree.typed.take() {
                Some((word, at)) if now.duration_since(at) < TYPE_RESET => word,
                _ => String::new(),
            };
            word.push_str(&typed.to_lowercase());
            let rows = ws.rows();
            let hit = crate::ui::headless::find_typeahead_match(
                Some(selected),
                &word,
                count,
                |i, q| {
                    let matches = |name: &str| name.to_lowercase().starts_with(q);
                    matches(&rows[i].name)
                        || rows[i]
                            .chain()
                            .iter()
                            .any(|path| matches(&segment_name(path)))
                },
                |_| false,
            );
            self.panels.tree.typed = Some((word, now));
            let Some(hit) = hit else {
                return;
            };
            ws.select(Some(hit));
            self.scroll_tree_to(hit, false);
            self.request_redraw();
            return;
        }

        let jump = |to: usize, ws: &mut plinth_editor::Workspace| {
            if shift {
                ws.select_range(to);
            } else {
                ws.select(Some(to));
            }
        };
        let chain = entry.chain();
        let at = chain
            .iter()
            .position(|path| Some(path.as_path()) == ws.current_path());
        let previous = at.and_then(|i| chain.get(i.checked_sub(1)?)).cloned();
        let next = at.and_then(|i| chain.get(i + 1)).cloned();

        match key {
            Key::Named(NamedKey::Home) => jump(0, ws),
            Key::Named(NamedKey::End) => jump(count - 1, ws),
            Key::Named(NamedKey::PageDown) => jump((selected + page).min(count - 1), ws),
            Key::Named(NamedKey::PageUp) => jump(selected.saturating_sub(page), ws),
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) => {
                let next = if *key == Key::Named(NamedKey::ArrowDown) {
                    (selected + 1).min(count - 1)
                } else {
                    selected.saturating_sub(1)
                };
                if shift {
                    ws.select_range(next);
                } else {
                    ws.select(Some(next));
                }
            }
            // 合并显示的一行：左右键先在各级目录之间移动，到头才收起、展开或换行。
            Key::Named(NamedKey::ArrowLeft) if previous.is_some() => {
                ws.select_segment(selected, previous.as_deref());
            }
            Key::Named(NamedKey::ArrowRight) if next.is_some() => {
                ws.select_segment(selected, next.as_deref());
            }
            Key::Named(NamedKey::ArrowRight) if is_dir && !entry.expanded => expand = Some(true),
            Key::Named(NamedKey::ArrowRight) if is_dir => {
                ws.select(Some((selected + 1).min(count - 1)));
            }
            Key::Named(NamedKey::ArrowLeft) if is_dir && entry.expanded => expand = Some(false),
            Key::Named(NamedKey::ArrowLeft) => {
                // 跳到上一级目录。
                if let Some(parent) = entry.parent {
                    ws.select(Some(parent));
                }
            }
            Key::Named(NamedKey::Escape) if ws.multi_selected() => {
                ws.select(Some(selected));
            }
            Key::Named(NamedKey::Escape) => {
                if self.editor.active.is_some() {
                    self.focus = Focus::Editor;
                }
                return;
            }
            _ => return,
        }

        if let Some(expand) = expand {
            self.set_dir_expanded(selected, Some(expand));
        }

        if let Some(index) = self.sidebar_tree().and_then(|ws| ws.selected) {
            self.scroll_tree_to(index, false);
        }
        self.request_redraw();
    }
}

pub(in crate::app) fn typora_heading_shortcut(base: &str) -> Option<Action> {
    match base {
        "1" => Some(Action::MarkdownHeading1),
        "2" => Some(Action::MarkdownHeading2),
        "3" => Some(Action::MarkdownHeading3),
        "4" => Some(Action::MarkdownHeading4),
        "5" => Some(Action::MarkdownHeading5),
        "6" => Some(Action::MarkdownHeading6),
        _ => None,
    }
}

pub use super::ImeState;
