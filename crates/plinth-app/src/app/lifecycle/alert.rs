//! 提示框：确认操作、选择怎么处理（保存修改、在哪里打开目录……）。
//!
//! 调用方用 [`App::show_alert`]、[`App::show_confirm`] 给出文字和按钮，以及选中按钮以后要
//! 处理的事件。macOS 上弹出系统的提示框（sheet），选中后把事件送回事件循环；其他平台在窗口
//! 里画一张卡片，由应用自己处理点击和按键，选中后直接处理事件。打开期间是
//! 模态的：悬停、点击、按键只给提示框。

use plinth_i18n::t;
use winit::keyboard::{Key, NamedKey};

use super::*;

/// 按钮的快捷键（↩ 以外的）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlertKey {
    /// Esc：「取消」。
    Escape,
    /// ⌘ 加此字母（其他平台是 Ctrl），例如「不保存」的 ⌘D。
    Command(char),
}

/// 提示框上的一个按钮。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlertButton {
    /// 按钮上的文字。
    pub title: String,
    /// 快捷键；`None` 时第一个按钮按 ↩ 触发（默认按钮），其余没有快捷键。
    pub key: Option<AlertKey>,
    /// 是否为危险操作：文字用错误色（macOS 11 起系统画成红字）。
    pub destructive: bool,
}

impl AlertButton {
    /// 普通按钮。
    pub(crate) fn new(title: &str) -> AlertButton {
        AlertButton {
            title: title.to_owned(),
            key: None,
            destructive: false,
        }
    }

    /// 「取消」按钮，按 Esc 触发。
    pub(crate) fn cancel(title: &str) -> AlertButton {
        AlertButton {
            key: Some(AlertKey::Escape),
            ..AlertButton::new(title)
        }
    }

    /// 危险操作的按钮。
    pub(crate) fn destructive(title: &str) -> AlertButton {
        AlertButton {
            destructive: true,
            ..AlertButton::new(title)
        }
    }
}

/// 选中按钮以后要处理的事件：参数是按钮的序号和「不再询问」勾选框是否勾上，返回 `None` 时
/// 不做任何事。
type AlertDone = Box<dyn Fn(usize, bool) -> Option<UserEvent>>;

/// 提示框卡片 [`crate::ui::LaidOut`] 复用缓存键（覆盖视口限制、勾选状态与主题/字号令牌）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlertLayoutKey {
    pub min_w: u32,
    pub max_w: u32,
    pub checked: bool,
    pub theme_rev: u64,
    pub font_ui: u32,
    pub font_small: u32,
    pub scale: u32,
}

/// 窗口里画出来的提示框（没有系统提示框时）。
pub(crate) struct InAppAlert {
    /// 粗体的主句。
    pub message: String,
    /// 下方的说明，可以为空。
    pub detail: String,
    /// 按钮，顺序同 [`App::show_alert`] 的参数：第一个在最右边。
    pub buttons: Vec<AlertButton>,
    /// 勾选框的文字（例如「不再询问」）；没有勾选框时为 `None`。
    pub suppression: Option<String>,
    /// 勾选框是否勾上。
    pub checked: bool,
    /// 本帧声明式绘制产出的可点击命中表。
    pub hits: crate::ui::HitMap<AlertPart>,
    /// 跨帧复用的声明式布局结果（鼠标悬停帧免重跑 Taffy）。
    pub layout_cache: Option<(AlertLayoutKey, crate::ui::LaidOut<'static, AlertPart>)>,
    /// 记录布局重建次数（供单测验证悬停帧零重排）。
    #[cfg(test)]
    pub layout_builds: usize,
    done: AlertDone,
}

impl std::fmt::Debug for InAppAlert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InAppAlert")
            .field("message", &self.message)
            .field("buttons", &self.buttons)
            .finish_non_exhaustive()
    }
}

/// 提示框上能点的部分。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlertPart {
    /// 第几个按钮（序号同 `buttons`）。
    Button(usize),
    /// 勾选框（连同它的文字）。
    Checkbox,
}

impl InAppAlert {
    /// 点 `(x, y)` 落在哪个部分上。
    pub(crate) fn part_at(&self, x: f32, y: f32) -> Option<AlertPart> {
        self.hits.at(x, y).copied()
    }

    /// 按键 `key`（`command` 为按着 ⌘，其他平台是 Ctrl）对应的按钮。
    fn button_for(&self, key: &Key, command: bool) -> Option<usize> {
        match key {
            Key::Named(NamedKey::Enter) => self
                .buttons
                .first()
                .filter(|b| b.key.is_none() || self.buttons.len() == 1)
                .map(|_| 0),
            Key::Named(NamedKey::Escape) => self
                .buttons
                .iter()
                .position(|b| b.key == Some(AlertKey::Escape)),
            Key::Character(c) if command => {
                let c = c.chars().next()?.to_ascii_lowercase();
                self.buttons
                    .iter()
                    .position(|b| b.key == Some(AlertKey::Command(c)))
            }
            _ => None,
        }
    }
}

impl App {
    /// 弹出提示框，返回是否弹出；已经有一个提示框或面板时不弹出，并提示用户先关掉它。
    ///
    /// `message` 是粗体的主句，`detail` 是下方的说明（空串不显示）。`buttons` 的第一个是默认
    /// 按钮，排在最右边，其余向左排。`suppression` 是勾选框的文字和一开始是否勾上；选中按钮后
    /// 以按钮的序号和勾选框状态调用 `done`。
    pub(in crate::app) fn show_alert(
        &mut self,
        message: &str,
        detail: &str,
        buttons: Vec<AlertButton>,
        suppression: Option<(&str, bool)>,
        done: impl Fn(usize, bool) -> Option<UserEvent> + 'static,
    ) -> bool {
        let shown = self.present_alert(message, detail, buttons, suppression, done);
        self.dialog_shown(shown)
    }

    /// 同 [`App::show_alert`]，没有弹出时不提示：调用方自己处理（下次再问、说明另外的原因）。
    pub(in crate::app) fn present_alert(
        &mut self,
        message: &str,
        detail: &str,
        buttons: Vec<AlertButton>,
        suppression: Option<(&str, bool)>,
        done: impl Fn(usize, bool) -> Option<UserEvent> + 'static,
    ) -> bool {
        #[cfg(target_os = "macos")]
        if let (Some(window), Some(proxy)) = (self.window.handle.clone(), self.link.proxy.clone()) {
            use crate::macos::{MOD_COMMAND, alert};
            let keys: Vec<Option<String>> = buttons
                .iter()
                .map(|b| match b.key {
                    Some(AlertKey::Escape) => Some("\u{1b}".to_owned()),
                    Some(AlertKey::Command(c)) => Some(c.to_string()),
                    None => None,
                })
                .collect();
            let native: Vec<crate::macos::AlertButton<'_>> = buttons
                .iter()
                .zip(&keys)
                .map(|(b, key)| crate::macos::AlertButton {
                    title: &b.title,
                    key: key.as_deref().map(|k| {
                        let modifiers = if b.key == Some(AlertKey::Escape) {
                            0
                        } else {
                            MOD_COMMAND
                        };
                        (k, modifiers)
                    }),
                    destructive: b.destructive,
                })
                .collect();
            return alert(
                &window,
                message,
                detail,
                &native,
                suppression,
                move |i, c| {
                    if let Some(event) = done(i, c) {
                        let _ = proxy.send_event(event);
                    }
                },
            );
        }

        if self.overlays.alert.is_some() {
            return false;
        }
        self.overlays.alert = Some(InAppAlert {
            message: message.to_owned(),
            detail: detail.to_owned(),
            buttons,
            suppression: suppression.map(|(text, _)| text.to_owned()),
            checked: suppression.is_some_and(|(_, checked)| checked),
            hits: crate::ui::HitMap::default(),
            layout_cache: None,
            #[cfg(test)]
            layout_builds: 0,
            done: Box::new(done),
        });
        self.set_hover(Hover::None);
        self.update_cursor_icon();
        self.request_redraw();
        true
    }

    /// 弹出确认危险操作的提示框。
    ///
    /// `action` 是红字的确认按钮（默认按钮），另一个是「取消」（Esc）；选择后以「是否确认」
    /// 调用 `done`。返回值同 [`App::show_alert`]。
    pub(in crate::app) fn show_confirm(
        &mut self,
        message: &str,
        detail: &str,
        action: &str,
        done: impl Fn(bool) -> Option<UserEvent> + 'static,
    ) -> bool {
        self.show_confirm_optional_remember(message, detail, action, false, move |ok, _| done(ok))
    }

    /// 弹出非破坏性操作的确认提示框（主按钮为常规强调色默认按钮，不使用红字危险样式）。
    pub(in crate::app) fn show_action_confirm(
        &mut self,
        message: &str,
        detail: &str,
        action: &str,
        done: impl Fn(bool) -> Option<UserEvent> + 'static,
    ) -> bool {
        let buttons = vec![
            AlertButton::new(action),
            AlertButton::cancel(t!("common-cancel")),
        ];
        self.show_alert(message, detail, buttons, None, move |i, _| done(i == 0))
    }

    /// 弹出确认危险操作的提示框，可选带「不再询问」复选框。
    ///
    /// `remember` 为 `true` 时显示「不再询问」勾选框；选择后以 `(是否确认, 是否不再询问)`
    /// 调用 `done`。返回值同 [`App::show_alert`]。
    pub(in crate::app) fn show_confirm_optional_remember(
        &mut self,
        message: &str,
        detail: &str,
        action: &str,
        remember: bool,
        done: impl Fn(bool, bool) -> Option<UserEvent> + 'static,
    ) -> bool {
        let buttons = vec![
            AlertButton::destructive(action),
            AlertButton::cancel(plinth_i18n::trusted!("common-cancel")),
        ];
        let suppression = remember.then(|| (plinth_i18n::trusted!("common-dont-ask"), false));
        self.show_alert(message, detail, buttons, suppression, move |i, checked| {
            done(i == 0, remember && checked)
        })
    }

    /// 选中第 `index` 个按钮：关掉提示框，处理它的事件。
    pub(in crate::app) fn press_alert(&mut self, index: usize) {
        self.pointer.armed_press = None;
        let Some(alert) = self.overlays.alert.take() else {
            return;
        };
        self.refresh_pointer_hover();
        self.update_cursor_icon();
        self.request_redraw();
        if let Some(event) = (alert.done)(index, alert.checked) {
            self.handle_event(event);
        }
    }

    /// 鼠标移到 `next`：窗口内的提示框打开时返回 `true`，命中变化时请求重绘。
    pub(in crate::app) fn alert_mouse_move(
        &mut self,
        prev: Option<(f32, f32)>,
        next: (f32, f32),
        modality_flipped: bool,
    ) -> bool {
        let Some(alert) = &self.overlays.alert else {
            return false;
        };
        if modality_flipped || alert.hits.hover_changed(prev, Some(next)) {
            self.request_overlay_redraw();
        }
        self.update_cursor_icon();
        true
    }

    /// 鼠标按下：窗口内的提示框打开时返回 `true`。
    ///
    /// 按钮在松开时仍在原按钮内才提交，按下时仅记录 armed 状态并重绘；勾选框仍即时切换。
    pub(in crate::app) fn alert_mouse_down(&mut self) -> bool {
        let (x, y) = self.pointer.mouse;
        let Some(alert) = &mut self.overlays.alert else {
            return false;
        };
        match alert.part_at(x, y) {
            Some(AlertPart::Button(i)) => {
                self.pointer.armed_press = Some(crate::app::input::ArmedPress::AlertButton(i));
                self.request_overlay_redraw();
            }
            Some(AlertPart::Checkbox) => {
                alert.checked = !alert.checked;
                self.request_overlay_redraw();
            }
            None => {}
        }
        true
    }

    /// 按键：窗口内的提示框打开时返回 `true`，其他快捷键都不处理。
    ///
    /// ↩ 选中默认按钮，Esc 选中「取消」，⌘ 加字母（其他平台是 Ctrl）选中绑了该字母的按钮，
    /// 空格切换勾选框。
    pub(in crate::app) fn alert_key(&mut self, key: &Key, command: bool) -> bool {
        let Some(alert) = &mut self.overlays.alert else {
            return false;
        };
        if let Some(i) = alert.button_for(key, command) {
            self.press_alert(i);
        } else if *key == Key::Named(NamedKey::Space) && alert.suppression.is_some() {
            alert.checked = !alert.checked;
            self.request_overlay_redraw();
        }
        true
    }
}
