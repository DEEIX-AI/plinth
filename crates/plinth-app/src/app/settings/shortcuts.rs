//! 快捷键的查看与原地修改：在「快捷键」页中录制替换、清空、恢复单条或全部默认快捷键。
//!
//! 改动写入配置文件的 `keyboard` 一节，随即重新安装键位表（[`keymap::install_from`]）。

use super::*;
use crate::keymap::{Action, Custom, Keys};
use crate::layout::KeyRows;

/// 「快捷键」页中正在原位录制快捷键的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyEdit {
    /// 正在修改的命令。
    pub action: Action,
    /// 等待确认的新键（仅在存在冲突或纯打字键警告时暂存，供用户确认替换或取消）。
    pub pending: Option<Keys>,
}

impl App {
    /// 键位表换过之后：重排「快捷键」页并重绘，菜单中的快捷键随之更新。
    pub(crate) fn keymap_changed(&mut self) {
        self.relayout();
        self.request_redraw();
    }

    /// 返回「快捷键」页顶部和列表中窗口坐标 (`x`, `y`) 处的部件。
    pub(super) fn keys_part_at(
        &self,
        layout: &SettingsLayout,
        x: f32,
        y: f32,
    ) -> Option<SettingsPart> {
        let header = layout.keys_header;
        if header.reset_all.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::KeyResetAll);
        }
        if header.clear.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::KeySearchClear);
        }
        if header.record.contains(x, y) {
            return Some(SettingsPart::Record);
        }
        if header.search.contains(x, y) {
            return Some(SettingsPart::KeySearch);
        }
        let keys = self.keys_layout_for(layout);
        if !keys.list.contains(x, y) {
            return None;
        }
        let drawn = (self.hits.keys_parts.iter()).find(|(rect, _)| rect.contains(x, y));
        if let Some(&(_, part)) = drawn {
            return Some(part);
        }
        (keys.rows())
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, row)| SettingsPart::KeyRow(row.action))
    }

    /// 处理「快捷键」页顶部与列表中的点击 `part`。
    pub(in crate::app) fn click_keys_part(&mut self, part: SettingsPart) {
        let editing = self.settings.key_edit.as_ref().map(|edit| edit.action);
        match part {
            SettingsPart::KeyRow(action) if editing != Some(action) => {
                self.start_key_edit(action);
            }
            SettingsPart::KeyClear => {
                if let Some(edit) = self.settings.key_edit.take() {
                    if edit.pending.is_some() {
                        self.slide_key_rows(Some(edit.action));
                    }
                    self.suspend_menu_keys(false);
                    if !self.current_keys(edit.action).is_empty() {
                        self.remove_shortcuts(edit.action);
                    }
                }
            }
            SettingsPart::KeyReset(action) => self.reset_shortcuts(action),
            SettingsPart::KeyResetAll => self.reset_all_shortcuts(),
            SettingsPart::KeySave => self.commit_key_edit(true),
            SettingsPart::KeyCancel => self.cancel_key_edit(),
            _ => {}
        }
        self.request_redraw();
    }

    /// 点击 `part` 时是否保留正在进行的录制：点在当前录制行及其中按钮上。
    pub(in crate::app) fn keeps_key_edit(&self, part: Option<SettingsPart>) -> bool {
        let editing = self.settings.key_edit.as_ref().map(|edit| edit.action);
        match part {
            Some(SettingsPart::KeyClear | SettingsPart::KeySave | SettingsPart::KeyCancel) => true,
            Some(SettingsPart::KeyRow(action)) => editing == Some(action),
            _ => false,
        }
    }

    /// 按 `change` 修改改过的快捷键，写入配置文件并重新安装键位表。
    pub(in crate::app) fn change_shortcuts(&mut self, change: impl FnOnce(&mut Custom)) {
        let (mut custom, _) = Custom::from_config(&self.config.shortcuts);
        change(&mut custom);
        self.config.shortcuts = custom.to_config(Os::CURRENT);
        self.save_config();
        self.reinstall_keymap();
    }

    /// 按配置重新安装键位表（若启用扩展键位方案则叠加上层）。
    pub(in crate::app) fn reinstall_keymap(&mut self) {
        if let Some(layer) = self.active_extension_keymap_layer() {
            let (custom, problems) = Custom::from_config(&self.config.shortcuts);
            for problem in problems {
                eprintln!("plinth: {problem}");
            }
            keymap::install_with_layer(Some(&layer), &custom);
        } else {
            for problem in keymap::install_from(&self.config) {
                eprintln!("plinth: {problem}");
            }
        }
        self.keymap_changed();
    }

    /// 命令 `action` 是否有改过的快捷键。
    pub(crate) fn shortcut_customized(&self, action: Action) -> bool {
        self.config.shortcuts.contains_key(&action.id())
    }

    /// 开始原位录制命令 `action` 的新快捷键。
    ///
    /// 录制期间按键都记作新键，不执行；macOS 上菜单栏的快捷键暂停。
    pub(in crate::app) fn start_key_edit(&mut self, action: Action) {
        self.set_recording(false);
        if let Some(prev) = self.settings.key_edit.as_ref()
            && prev.action != action
            && prev.pending.is_some()
        {
            self.slide_key_rows(Some(prev.action));
        }
        self.settings.key_edit = Some(KeyEdit {
            action,
            pending: None,
        });
        self.suspend_menu_keys(true);
        self.focus = Focus::Settings;
        self.reveal_key_row(action, false);
        self.request_redraw();
    }

    /// 滚动「快捷键」页的列表，使命令 `action` 的一行（含展开警告时）整个可见。
    fn reveal_key_row(&mut self, action: Action, expanded: bool) {
        let open = expanded.then_some(action);
        let layout = self.settings_layout();
        let keys = self.keys_layout_with(
            &layout,
            KeyRows {
                open,
                closing: None,
                t: 1.0,
            },
        );
        let Some((row, _)) = keys.rows().find(|(_, row)| row.action == action) else {
            return;
        };
        let list = keys.list;
        let shift = if row.bottom() > list.bottom() {
            (row.bottom() - list.bottom()).min(row.y - list.y)
        } else {
            (row.y - list.y).min(0.0)
        };
        self.settings.scroll = (self.settings.scroll + shift).clamp(0.0, keys.max_scroll());
    }

    /// 结束修改快捷键，不保存。
    pub(in crate::app) fn cancel_key_edit(&mut self) {
        if let Some(edit) = self.settings.key_edit.take() {
            if edit.pending.is_some() {
                self.slide_key_rows(Some(edit.action));
            }
            self.suspend_menu_keys(false);
            self.request_redraw();
        }
    }

    /// 开始一行展开、收起的过渡，同时收起的是命令 `closing` 的一行。
    fn slide_key_rows(&mut self, closing: Option<Action>) {
        let clock = self.clock(super::super::animation::TREE_ANIMATION);
        self.settings.key_slide = clock.map(|clock| (closing, clock));
    }

    /// 处理录制快捷键时的一次按键 `stroke`：
    /// - `Esc` 取消录制；
    /// - 未等待确认时按 `⌫`/`Delete` 清空为「未设置」；
    /// - 等待确认冲突/警告时按 `↩` 确认替换；
    /// - 其余按键：无冲突且非纯打字键时立即保存生效；否则展开冲突提示栏等待确认。
    pub(in crate::app) fn key_edit_stroke(&mut self, stroke: Stroke) {
        use keymap::{KeyCode, Mods};
        let Some(edit) = &mut self.settings.key_edit else {
            return;
        };
        let plain = stroke.mods == Mods::NONE;
        match stroke.key {
            KeyCode::Escape if plain => return self.cancel_key_edit(),
            KeyCode::Backspace | KeyCode::Delete if plain && edit.pending.is_none() => {
                let action = edit.action;
                self.settings.key_edit = None;
                self.suspend_menu_keys(false);
                if !self.current_keys(action).is_empty() {
                    self.remove_shortcuts(action);
                } else {
                    self.request_redraw();
                }
                return;
            }
            KeyCode::Enter if plain && edit.pending.is_some() => return self.commit_key_edit(true),
            _ => {}
        }
        let action = edit.action;
        edit.pending = Some((stroke, None));
        if self.key_edit_conflicts().is_empty() && !self.key_edit_takes_typing() {
            self.commit_key_edit(false);
        } else {
            self.slide_key_rows(None);
            self.reveal_key_row(action, true);
            self.request_redraw();
        }
    }

    /// 保存待确认或刚录制的快捷键，并从冲突命令中移除该键。
    fn commit_key_edit(&mut self, collapse: bool) {
        let conflicts = self.key_edit_conflicts();
        let Some(edit) = self.settings.key_edit.take() else {
            return;
        };
        if collapse {
            self.slide_key_rows(Some(edit.action));
        }
        self.suspend_menu_keys(false);
        self.request_redraw();
        let Some(new) = edit.pending else {
            return;
        };
        let keys = vec![new];
        if keys != self.current_keys(edit.action) {
            self.change_shortcuts(|custom| {
                for other in conflicts {
                    custom.release(other, new);
                }
                custom.set(edit.action, keys);
            });
        }
    }

    /// 返回命令 `action` 当前的全部键（去掉重复）。
    pub(crate) fn current_keys(&self, action: Action) -> Vec<Keys> {
        let mut keys: Vec<Keys> = Vec::new();
        for b in keymap::current().iter().filter(|b| b.action == action) {
            if !keys.contains(&(b.first, b.second)) {
                keys.push((b.first, b.second));
            }
        }
        keys
    }

    /// 返回新按下的快捷键与之冲突的其他命令：保存后这些命令不再使用该键。
    pub(crate) fn key_edit_conflicts(&self) -> Vec<Action> {
        let Some(KeyEdit {
            action,
            pending: Some((first, second)),
        }) = self.settings.key_edit.as_ref().cloned()
        else {
            return Vec::new();
        };
        let table = keymap::current();
        let scopes = action_scopes(&table, action);
        let mut found = Vec::new();
        for b in table.iter() {
            let overlaps = scopes.iter().any(|&when| b.when.overlaps(when));
            let clashes = keymap::clashes((b.first, b.second), (first, second));
            if b.action != action && overlaps && clashes && !found.contains(&b.action) {
                found.push(b.action);
            }
        }
        found
    }

    /// 新按下的快捷键是否会取代文字输入：单段、不带 Ctrl、Alt、⌘ 的按键（功能键等除外），且该
    /// 命令在编辑区或输入框中生效。
    pub(crate) fn key_edit_takes_typing(&self) -> bool {
        use keymap::{KeyCode, Mods, When};
        let Some(KeyEdit {
            action,
            pending: Some((first, None)),
        }) = self.settings.key_edit.as_ref().cloned()
        else {
            return false;
        };
        let plain = [Mods::CTRL, Mods::ALT, Mods::META]
            .into_iter()
            .all(|bit| !first.mods.has(bit));
        let typing = !matches!(
            first.key,
            KeyCode::F(_) | KeyCode::Escape | KeyCode::Insert | KeyCode::Tap
        );
        let scopes = action_scopes(&keymap::current(), action);
        let input =
            (scopes.iter()).any(|w| w.overlaps(When::EditorOrFind) || w.overlaps(When::Panel));
        plain && typing && input
    }

    /// 移除命令 `action` 的全部快捷键。
    pub(in crate::app) fn remove_shortcuts(&mut self, action: Action) {
        self.change_shortcuts(|custom| custom.set(action, Vec::new()));
    }

    /// 恢复命令 `action` 的默认快捷键。
    pub(in crate::app) fn reset_shortcuts(&mut self, action: Action) {
        self.change_shortcuts(|custom| custom.reset(action));
    }

    /// 恢复全部命令的默认快捷键。
    pub(in crate::app) fn reset_all_shortcuts(&mut self) {
        self.change_shortcuts(|custom| *custom = Custom::default());
    }

    /// 暂停（`on` 为真）或恢复 macOS 菜单栏中的快捷键，使按键送到窗口。
    fn suspend_menu_keys(&self, on: bool) {
        // 没有窗口（测试中）时没有菜单栏，也不在主线程上。
        #[cfg(target_os = "macos")]
        if self.window.handle.is_some() {
            crate::macos::suspend_menu_shortcuts(on);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = on;
    }
}

/// 返回命令 `action` 在键位表 `table` 中的生效范围；没有键时为所有区域。
fn action_scopes(table: &[keymap::Binding], action: Action) -> Vec<keymap::When> {
    let mut scopes: Vec<keymap::When> = Vec::new();
    for b in table.iter().filter(|b| b.action == action) {
        if !scopes.contains(&b.when) {
            scopes.push(b.when);
        }
    }
    if scopes.is_empty() {
        scopes.push(keymap::When::Global);
    }
    scopes
}
