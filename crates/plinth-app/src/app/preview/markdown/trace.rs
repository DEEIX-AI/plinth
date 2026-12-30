//! Desktop developer overlay. Observe a gesture around dispatch, never during
//! layout. Only allowlisted categories and outcomes survive dispatch. No text,
//! candidate, clipboard, path, pointer coordinate or document snapshot is kept.
use super::{App, DocumentId, Focus};
use crate::app::input::keyboard::KeyPress;
use crate::keymap::Action;
use plinth_richtext::lifecycle::{Change, EditPoint};
use std::collections::VecDeque;
use winit::event::{ElementState, Ime, MouseButton};
use winit::keyboard::{Key, NamedKey};

pub(crate) const CAPACITY: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gesture {
    Text,
    Key(&'static str),
    Shortcut,
    Menu(Action),
    Click,
    DoubleClick,
    MultiClick,
    Compose,
    EndPreedit,
    Commit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Composing,
    SelectedRule,
    TypedRule,
    HeadingDraft,
    PendingTask,
    Selection,
    VirtualTail,
    Caret,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub gesture: Gesture,
    pub change: Change,
    pub state: State,
}

pub(in crate::app) struct Before(Gesture, EditPoint<DocumentId>);

#[derive(Default)]
pub(super) struct Trace(VecDeque<Row>);

impl Trace {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

impl App {
    pub(crate) fn recent_markdown_input(&self) -> impl ExactSizeIterator<Item = &Row> {
        self.preview.markdown.editing.trace.0.iter()
    }

    pub(in crate::app) fn clear_input_trace(&mut self) {
        self.preview.markdown.editing.trace.clear();
        for pane in self.parked_previews_mut() {
            pane.markdown.editing.trace.clear();
        }
    }

    // Check the switch first. Disabled tracing performs no document lookup,
    // text conversion or allocation, including on key repeat.
    fn input_trace_point(&self) -> Option<EditPoint<DocumentId>> {
        if self.config.ui_markdown_input_trace != Some(true)
            || self.input_trace_bounds().is_none()
            || self.focus != Focus::Editor
            || self.has_seamless_popover()
            || self.popup().is_some()
        {
            return None;
        }
        self.markdown_point()
    }

    pub(in crate::app) fn trace_key(&self, event: &KeyPress, base: &str) -> Option<Before> {
        if event.state != ElementState::Pressed {
            return None;
        }
        let at = self.input_trace_point()?;
        let m = self.pointer.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.super_key()
        } else {
            m.control_key()
        };
        let key = match &event.logical_key {
            Key::Named(NamedKey::ArrowUp) => {
                Gesture::Key(if m.shift_key() { "Shift+↑" } else { "↑" })
            }
            Key::Named(NamedKey::ArrowDown) => {
                Gesture::Key(if m.shift_key() { "Shift+↓" } else { "↓" })
            }
            Key::Named(NamedKey::ArrowLeft) => {
                Gesture::Key(if m.shift_key() { "Shift+←" } else { "←" })
            }
            Key::Named(NamedKey::ArrowRight) => {
                Gesture::Key(if m.shift_key() { "Shift+→" } else { "→" })
            }
            Key::Named(NamedKey::Enter) => Gesture::Key(if m.shift_key() {
                "Shift+Enter"
            } else {
                "Enter"
            }),
            Key::Named(NamedKey::Backspace) => Gesture::Key("Backspace"),
            Key::Named(NamedKey::Delete) => Gesture::Key("Delete"),
            Key::Named(NamedKey::Escape) => Gesture::Key("Esc"),
            Key::Named(NamedKey::Space) => Gesture::Key("Space"),
            Key::Named(NamedKey::Tab) => {
                Gesture::Key(if m.shift_key() { "Shift+Tab" } else { "Tab" })
            }
            Key::Character(_) if primary => {
                // Show the shortcut actually pressed. Bindings are configurable.
                let mac = cfg!(target_os = "macos");
                match (base, m.shift_key()) {
                    ("z", true) => Gesture::Key(if mac { "⌘⇧Z" } else { "Ctrl+Shift+Z" }),
                    ("z", false) => Gesture::Key(if mac { "⌘Z" } else { "Ctrl+Z" }),
                    ("y", false) => Gesture::Key(if mac { "⌘Y" } else { "Ctrl+Y" }),
                    ("c", false) => Gesture::Key(if mac { "⌘C" } else { "Ctrl+C" }),
                    ("x", false) => Gesture::Key(if mac { "⌘X" } else { "Ctrl+X" }),
                    ("v", false) => Gesture::Key(if mac { "⌘V" } else { "Ctrl+V" }),
                    ("a", false) => Gesture::Key(if mac { "⌘A" } else { "Ctrl+A" }),
                    _ => Gesture::Shortcut,
                }
            }
            Key::Character(_) if m.control_key() || m.super_key() => Gesture::Shortcut,
            Key::Character(_) => Gesture::Text,
            _ => return None,
        };
        Some(Before(key, at))
    }

    // 系统菜单可能直接派发编辑命令，并没有对应的按键事件。
    // 只记录可识别的固定命令，不能把菜单中的文件名或动态标题投到屏幕上。
    pub(in crate::app) fn trace_menu_edit(&self, action: Action) -> Option<Before> {
        use Action::*;
        match action {
            Undo | Redo | Cut | Copy | Paste | SelectAll | Save | MarkdownCopy
            | MarkdownCopyPlain | MarkdownCopyHtml | MarkdownCopyRich | MarkdownPastePlain => {
                Some(Before(Gesture::Menu(action), self.input_trace_point()?))
            }
            _ => None,
        }
    }

    pub(in crate::app) fn trace_ime(&self, event: &Ime) -> Option<Before> {
        let at = self.input_trace_point()?;
        let gesture = match event {
            Ime::Preedit(s, _) if s.is_empty() => Gesture::EndPreedit,
            Ime::Preedit(..) => Gesture::Compose,
            Ime::Commit(_) => Gesture::Commit,
            _ => return None,
        };
        Some(Before(gesture, at))
    }

    pub(in crate::app) fn trace_click(
        &self,
        button: MouseButton,
        clicks: Option<u8>,
    ) -> Option<Before> {
        let at = self.input_trace_point()?;
        let (x, y) = self.pointer.mouse;
        if button != MouseButton::Left || !self.layout.editor.contains(x, y) {
            return None;
        }
        let gesture = match clicks.unwrap_or(1) {
            0 | 1 => Gesture::Click,
            2 => Gesture::DoubleClick,
            _ => Gesture::MultiClick,
        };
        Some(Before(gesture, at))
    }

    pub(in crate::app) fn trace_result(&mut self, before: Option<Before>) {
        let Some(Before(gesture, previous)) = before else {
            return;
        };
        let Some(now) = self.input_trace_point() else {
            return;
        };
        let Some(rope) = self.editor.active().and_then(|doc| doc.text().rope()) else {
            return;
        };
        let change = previous.change_to(&now, rope);
        if change == Change::SwitchDocument {
            return;
        }
        let state = if !self.preedit_at(Focus::Editor).is_empty() {
            State::Composing
        } else if self.selected_rule().is_some() {
            State::SelectedRule
        } else if !now.selection.is_empty() {
            State::Selection
        } else if now.virtual_tail {
            State::VirtualTail
        } else if self.draft_heading_start().is_some() {
            State::HeadingDraft
        } else if self
            .pending_task()
            .is_some_and(|r| r.contains(&rope.char_to_byte(now.selection.head)))
        {
            State::PendingTask
        } else if self.preview.markdown.editing.typed_rule
            == Some((now.document, now.revision, now.selection.head))
            && plinth_richtext::commands::rule_input_candidate(
                rope,
                plinth_richtext::CharOffset(now.selection.head),
                self.live_leaf().as_ref(),
            )
        {
            State::TypedRule
        } else {
            State::Caret
        };
        let rows = &mut self.preview.markdown.editing.trace.0;
        if rows.len() == CAPACITY {
            rows.pop_front();
        }
        rows.push_back(Row {
            gesture,
            change,
            state,
        });
        if let Some(area) = self.input_trace_bounds() {
            self.request_damage_redraw(area);
        }
    }
}
