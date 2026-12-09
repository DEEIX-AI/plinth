//! 连按两下同一个修饰键（如 Shift）：单按修饰键后松开记作一下，两下构成键位表中的组合键。

use web_time::{Duration, Instant};

use winit::event::ElementState;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::keymap::{KeyCode, Lookup, Mods, Stroke};

/// 连按两下修饰键的最长间隔，取常见的系统双击间隔。
const DOUBLE_TAP: Duration = Duration::from_millis(500);

/// 单按修饰键的状态。
#[derive(Debug, Default)]
pub(crate) struct Taps {
    /// 正按着、此后还没有按过别的键的修饰键。
    down: Option<Mods>,
    /// 上一下单按的修饰键和松开的时刻。
    last: Option<(Mods, Instant)>,
}

impl Taps {
    /// 清除尚未完成或上一次单按的记录（鼠标点击、窗口失焦时避免 `Alt+点击` / `Alt+Tab` 误触）。
    pub(in crate::app) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl App {
    /// 按状态与逻辑键记录单按的修饰键；连按两下时执行键位表中对应的命令。
    pub(in crate::app) fn track_tap_key(
        &mut self,
        state: ElementState,
        logical_key: &Key,
        repeat: bool,
    ) {
        let bit = match logical_key {
            Key::Named(NamedKey::Shift) => Mods::SHIFT,
            Key::Named(NamedKey::Control) => Mods::CTRL,
            Key::Named(NamedKey::Alt) => Mods::ALT,
            Key::Named(NamedKey::Super) => Mods::META,
            _ => {
                if state == ElementState::Pressed {
                    self.taps = Taps::default();
                }
                return;
            }
        };
        match state {
            ElementState::Pressed if !repeat => {
                // 修饰键状态的更新可能在按键事件之前或之后到达，两种都算单按。
                let held = Mods::from_winit(self.pointer.modifiers);
                let alone = held == bit || held == Mods::NONE;
                self.taps.down = alone.then_some(bit);
            }
            ElementState::Pressed => {}
            ElementState::Released if self.taps.down.take() == Some(bit) => self.tap(bit),
            ElementState::Released => self.taps.last = None,
        }
    }

    /// 单按了一下修饰键 `bit`：非 macOS 端单按 `Alt` 开关主菜单；其余与上一下同键且间隔不超过
    /// [`DOUBLE_TAP`] 时执行对应的命令。
    fn tap(&mut self, bit: Mods) {
        // 设置浮层、弹窗和警告框是模态的，快捷键不传到下层。
        if self.settings.open
            || self.overlays.form_dialog.is_some()
            || self.overlays.alert.is_some()
        {
            return;
        }
        if bit == Mods::ALT && self.window.app_menu {
            self.toggle_app_menu();
            self.taps.clear();
            return;
        }
        let now = Instant::now();
        let stroke = Stroke {
            key: KeyCode::Tap,
            mods: bit,
        };
        match self.taps.last.take() {
            Some((last, at)) if last == bit && now.duration_since(at) <= DOUBLE_TAP => {
                if let Lookup::Run(actions) = self.lookup_shortcut(stroke, Some(stroke)) {
                    let _ = (actions.into_iter()).any(|a| self.run_action(self.keyboard_action(a)));
                }
            }
            _ => self.taps.last = Some((bit, now)),
        }
    }
}
