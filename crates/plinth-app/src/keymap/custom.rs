//! 用户改过的快捷键：按命令整组替换方案中的键，写在配置文件的 `keyboard.shortcuts` 中。
//!
//! 一个命令的键写成一个数组，空数组表示该命令不设快捷键；没写的命令沿用方案中的键。改过的键
//! 在其生效范围内取代其他命令的同一个键。

use std::collections::BTreeMap;

use plinth_i18n::t;

use super::*;

/// 一条绑定的按键：第一段和组合键的第二段。
pub type Keys = (Stroke, Option<Stroke>);

/// 用户改过的快捷键，按命令在 [`ACTIONS`] 中的顺序排列。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Custom {
    entries: Vec<(Action, Vec<Keys>)>,
}

// 实验构建中的快捷键在普通构建中不占用按键，修改其他快捷键时保留原值。
fn is_disabled_action(id: &str) -> bool {
    !cfg!(feature = "experimental-modules") && id == "syncWorkspace"
}

impl Custom {
    /// 读入配置文件中的 `shortcuts`（命令名 → 按键写法），返回改过的键和读入时的问题。
    ///
    /// 不认识的命令名和写法不对的键记入问题后跳过。
    pub fn from_config(map: &BTreeMap<String, Vec<String>>) -> (Custom, Vec<String>) {
        let mut custom = Custom::default();
        let mut problems = Vec::new();
        for (id, specs) in map {
            // Retired actions may still be present in keyboard.shortcuts.
            if matches!(
                id.as_str(),
                "cleanUnusedImages"
                    | "toggleAttribution"
                    | "pasteAsAi"
                    | "pasteEditsFromAi"
                    | "markSelectionAsAi"
                    | "clearSelectionAttribution"
            ) || is_disabled_action(id)
            {
                continue;
            }
            let Some(action) = Action::from_id(id) else {
                problems.push(t!("config-shortcut-unknown-command", name = id.as_str()));
                continue;
            };
            let mut keys = Vec::new();
            for spec in specs {
                match parse_spec(spec) {
                    Some(parsed) if !keys.contains(&parsed) => keys.push(parsed),
                    Some(_) => {}
                    None => problems.push(t!(
                        "config-shortcut-invalid-key",
                        name = id.as_str(),
                        key = spec.as_str()
                    )),
                }
            }
            custom.set(action, keys);
        }
        (custom, problems)
    }

    /// 写回当前构建的快捷键，保留仅在其他构建中生效的配置。
    pub fn write_config(&self, os: Os, map: &mut BTreeMap<String, Vec<String>>) {
        map.retain(|id, _| is_disabled_action(id));
        map.extend(self.entries.iter().map(|(action, keys)| {
            let specs = keys.iter().map(|&(a, b)| binding_spec(a, b, os)).collect();
            (action.id(), specs)
        }));
    }

    /// 是否没有改过任何键。
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 把命令 `action` 的键改为 `keys`，空表示不设快捷键。
    pub fn set(&mut self, action: Action, keys: Vec<Keys>) {
        match self.entries.iter_mut().find(|(a, _)| *a == action) {
            Some(entry) => entry.1 = keys,
            None => {
                self.entries.push((action, keys));
                let order = |a: &Action| ACTIONS.iter().position(|x| x == a);
                self.entries.sort_by_key(|(a, _)| order(a));
            }
        }
    }

    /// 恢复命令 `action` 在方案中的键。
    pub fn reset(&mut self, action: Action) {
        self.entries.retain(|(a, _)| *a != action);
    }

    /// 从命令 `action` 改过的键中去掉与 `keys` 抢同一个键的；没改过该命令时不变。
    pub fn release(&mut self, action: Action, keys: Keys) {
        if let Some((_, list)) = self.entries.iter_mut().find(|(a, _)| *a == action) {
            list.retain(|&other| !clashes(other, keys));
        }
    }

    /// 返回默认键位表在 `os` 上的绑定结果合入改过的键之后的结果，生效范围小的绑定在前。
    pub fn apply(&self, os: Os) -> Vec<Binding> {
        self.apply_to(&default_bindings(os), os)
    }

    /// 在已有绑定表 `base` 上应用改过的键，生效范围小的绑定在前。
    ///
    /// 改过的命令在已有表中的各生效范围内使用新键；表中没有该命令时取默认键位表中的范围，
    /// 都没有时在所有区域生效。范围重叠的同一个键，以及与新键的第一段相同的单键或组合键，
    /// 都从其他命令上去掉；两个改过的命令抢同一个键时，排在后面的命令得到该键。
    pub fn apply_to(&self, base: &[Binding], os: Os) -> Vec<Binding> {
        let mut defaults: Option<Vec<Binding>> = None;
        let mut table = base.to_vec();
        let mut added: Vec<Binding> = Vec::new();
        for (action, keys) in &self.entries {
            let scopes = scopes(*action, base, || {
                defaults.get_or_insert_with(|| default_bindings(os))
            });
            table.retain(|b| b.action != *action);
            for &(first, second) in keys {
                for &when in &scopes {
                    let taken = |b: &Binding| {
                        b.when.overlaps(when) && clashes((b.first, b.second), (first, second))
                    };
                    table.retain(|b| !taken(b));
                    added.retain(|b| b.action == *action || !taken(b));
                    added.push(Binding {
                        action: *action,
                        first,
                        second,
                        when,
                    });
                }
            }
        }
        added.append(&mut table);
        added.sort_by_key(|b| b.when.breadth());
        added
    }
}

/// 按配置 `config` 中的改过的快捷键安装键位表（见 [`install`]），返回读入时的问题。
///
/// 旧版本配置中残留的 `keymap` 字段会被静默忽略。
pub fn install_from(config: &plinth_config::Config) -> Vec<String> {
    let (custom, problems) = Custom::from_config(&config.shortcuts);
    install(&custom);
    problems
}

/// 按键 `a` 与 `b` 是否抢同一个键：按键相同，或者一方是单键、另一方是以它开头的组合键。
pub fn clashes(a: Keys, b: Keys) -> bool {
    a.0 == b.0 && (a.1 == b.1 || a.1.is_none() || b.1.is_none())
}

/// 返回命令 `action` 的生效范围：取自 `table`，其中没有时取自默认键位表，
/// 都没有时为所有区域。
fn scopes<'a>(
    action: Action,
    table: &[Binding],
    defaults: impl FnOnce() -> &'a mut Vec<Binding>,
) -> Vec<When> {
    let collect = |table: &[Binding]| {
        let mut scopes: Vec<When> = Vec::new();
        for b in table.iter().filter(|b| b.action == action) {
            if !scopes.contains(&b.when) {
                scopes.push(b.when);
            }
        }
        scopes
    };
    let own = collect(table);
    if !own.is_empty() {
        return own;
    }
    let from_defaults = collect(defaults());
    if !from_defaults.is_empty() {
        from_defaults
    } else {
        vec![When::Global]
    }
}
