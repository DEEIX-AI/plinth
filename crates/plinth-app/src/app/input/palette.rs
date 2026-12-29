//! 命令面板（`⇧⌘P`）。
//!
//! 命令面板与快速打开共用同一张卡片：输入框以 `>` 开头时列出命令，否则进入快速搜索。
//! 内置命令和快捷键来自键位表，模板与面板命令来自当前窗口启用的扩展。本模块同时提供符号等专用列表使用的匹配函数
//! [`needle`] 和 [`rate`]。

use super::*;
use crate::extensions::PluginTemplate;
use crate::keymap::{self, Action};

#[cfg(all(test, unix, feature = "resource-extensions"))]
mod tests;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum PaletteCommand {
    BuiltIn(Action),
    Template(Box<PluginTemplate>),
    Panel(Box<PanelCommand>),
}

/// 只缓存打开面板所需的信息，避免每次搜索都复制面板中的动作列表。
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PanelCommand {
    pub(crate) plugin_id: String,
    pub(crate) id: String,
    plugin_name: String,
    pub(crate) title: String,
}

impl PaletteCommand {
    fn same_id(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::BuiltIn(a), Self::BuiltIn(b)) => a == b,
            (Self::Template(a), Self::Template(b)) => a.plugin_id == b.plugin_id && a.id == b.id,
            (Self::Panel(a), Self::Panel(b)) => a.plugin_id == b.plugin_id && a.id == b.id,
            _ => false,
        }
    }

    /// 绘制扩展命令时使用的标题、来源名称和 ID。
    pub(crate) fn plugin_label(&self) -> Option<(&str, &str, &str)> {
        match self {
            Self::BuiltIn(_) => None,
            Self::Template(t) => Some((t.label(), &t.plugin_name, &t.plugin_id)),
            Self::Panel(p) => Some((&p.title, &p.plugin_name, &p.plugin_id)),
        }
    }

    fn rank(&self, query: &mut plinth_editor::QuickQuery) -> Option<plinth_editor::MatchRank> {
        // Keep title matches ranked identically when a reload adds a namesake.
        let fields = match self {
            Self::BuiltIn(action) => return action_rank(query, *action),
            Self::Template(t) => [&t.title, &t.plugin_name, &t.plugin_id, &t.id],
            Self::Panel(p) => [&p.title, &p.plugin_name, &p.plugin_id, &p.id],
        };
        fields.into_iter().filter_map(|s| query.score(s)).min()
    }
}

/// 命令面板列出的内置命令。
///
/// 内容是键位表中 `in_palette` 为真的动作，顺序与键位表一致；快捷键取自键位表。
pub fn palette() -> &'static [Action] {
    static LIST: std::sync::OnceLock<Vec<Action>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        keymap::ACTIONS
            .iter()
            .copied()
            .filter(|a| a.in_palette())
            .collect()
    })
}

pub(in crate::app) fn action_rank(
    query: &mut plinth_editor::QuickQuery,
    action: Action,
) -> Option<plinth_editor::MatchRank> {
    let menu_title = crate::app::desktop_menu::spec::action_title(action);
    [action.title(), action.english(), menu_title]
        .into_iter()
        .chain(action.search_aliases().iter().copied())
        .filter_map(|name| query.score(name))
        .min()
}

/// 命中项指向本次命令快照。相同匹配度下内置命令在前。
fn search_palette(commands: &[PaletteCommand], query: &str) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..commands.len()).collect();
    }
    let mut matcher = plinth_editor::QuickQuery::new(query);
    let mut scored: Vec<_> = commands
        .iter()
        .enumerate()
        .filter_map(|(i, command)| command.rank(&mut matcher).map(|rank| (rank, i)))
        .collect();
    scored.sort();
    scored.into_iter().map(|(_, i)| i).collect()
}

/// 将查询串规范化为字符序列：转为小写，并去掉空白字符。
pub(in crate::app) fn needle(query: &str) -> Vec<char> {
    query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 返回 `needle` 与 `text` 的匹配得分，得分越小匹配度越高；不匹配时返回 `None`。
///
/// 得分规则：连续出现时为首个匹配在 `text`（去空白、转小写后）中的字符偏移；
/// 仅按顺序分散出现时为 1000 加上首个字符的偏移，因此总是排在连续匹配之后。
///
/// # Panics
///
/// `needle` 为空时 panic（`windows(0)` 不合法），调用方需要先排除空查询。
pub(in crate::app) fn rate(needle: &[char], text: &str) -> Option<u32> {
    let hay: Vec<char> = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if let Some(at) = hay.windows(needle.len()).position(|w| w == needle) {
        return Some(at as u32);
    }
    // 分散出现：needle 的字符按顺序都能找到，得分加 1000，排在连续匹配之后。
    let mut rest = hay.iter();
    let mut first = None;
    for c in needle {
        let at = rest.position(|h| h == c)?;
        first.get_or_insert(at);
    }
    Some(1000 + first.unwrap_or(0) as u32)
}

/// 返回 `needle` 在 `text` 里命中的字符下标，面板据此把这些字符标出来。
///
/// 下标按 `text` 原文计算，升序排列。规则与 [`rate`] 相同：连续出现时是第一处那一段，否则
/// 是按顺序最先找到的几处；不命中时为空。
pub(in crate::app) fn matched(needle: &[char], text: &str) -> Vec<usize> {
    // 去空白、转小写后的每个字符，连同它在原文里是第几个字符。
    let hay: Vec<(char, usize)> = text
        .chars()
        .enumerate()
        .filter(|(_, c)| !c.is_whitespace())
        .flat_map(|(i, c)| c.to_lowercase().map(move |l| (l, i)))
        .collect();
    if needle.is_empty() || needle.len() > hay.len() {
        return Vec::new();
    }
    let same = |w: &[(char, usize)]| w.iter().map(|h| h.0).eq(needle.iter().copied());
    let mut out: Vec<usize> = match hay.windows(needle.len()).position(same) {
        Some(at) => hay[at..at + needle.len()].iter().map(|h| h.1).collect(),
        None => {
            let mut rest = hay.iter();
            let found: Option<Vec<usize>> = needle
                .iter()
                .map(|c| rest.find(|h| h.0 == *c).map(|h| h.1))
                .collect();
            found.unwrap_or_default()
        }
    };
    out.dedup();
    out
}

impl App {
    /// 命令面板里查询（去掉开头的 `>`）在命令名 `text` 里命中的字符下标：画的时候标出来。
    pub(crate) fn palette_matched(&self, text: &str) -> Vec<usize> {
        let mut query = plinth_editor::QuickQuery::new(
            self.overlays.picker.input.text().trim_start_matches('>'),
        );
        query
            .score(text)
            .map_or_else(Vec::new, |_| query.positions().to_vec())
    }

    /// 打开命令面板（`⇧⌘P`）。
    ///
    /// 命令面板即预填 `>` 的快速打开；删除 `>` 后回到文件列表。
    pub(in crate::app) fn open_palette(&mut self) {
        self.enter_picker(crate::app::workspace::picker::PickerMode::Search);
        self.overlays.picker.input.set_text(">");
        // 光标放在 `>` 之后，输入的字符作为命令查询，而不是替换 `>`。
        self.overlays.picker.input.set_caret(1, false);
        self.picker_refresh();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    /// 切换命令面板（`⇧⌘P`、F1）：已显示命令列表时关闭，否则打开。
    pub(super) fn toggle_palette(&mut self) {
        if self.overlays.picker.open && self.picker_lists_commands() {
            self.close_picker();
        } else {
            self.open_palette();
        }
    }

    /// 是否正在列出命令，即输入框以 `>` 开头且不在「位置」、分支、最近目录等列表中。
    pub(crate) fn picker_lists_commands(&self) -> bool {
        self.overlays.picker.property.is_none()
            && self.overlays.picker.places.is_none()
            && self.overlays.picker.is_search()
            && !self.overlays.picker.literal_body()
            && self.overlays.picker.input.text().starts_with('>')
    }

    /// 按当前查询刷新命令列表；查询为空时，最近执行过的命令排在最前。
    pub(in crate::app) fn palette_refresh(&mut self) {
        if self.overlays.picker.commands.is_empty() {
            let mut commands: Vec<_> = palette()
                .iter()
                .copied()
                .map(PaletteCommand::BuiltIn)
                .collect();
            if self.overlays.picker.template_target.is_some() {
                commands.extend(
                    self.plugin_templates()
                        .iter()
                        .cloned()
                        .map(|t| PaletteCommand::Template(Box::new(t))),
                );
            }
            commands.extend(self.plugin_panels().iter().map(|panel| {
                PaletteCommand::Panel(Box::new(PanelCommand {
                    plugin_id: panel.plugin_id.clone(),
                    id: panel.id.clone(),
                    plugin_name: panel.plugin_name.clone(),
                    title: plinth_i18n::t!("plugin-panel-open", title = panel.title.as_str()),
                }))
            }));
            self.overlays.picker.commands = commands;
        }
        let picker = &self.overlays.picker;
        let query = picker.input.text().trim_start_matches('>');
        let mut hits = search_palette(&picker.commands, query);
        let show_templates =
            !self.plugin_templates().is_empty() && self.can_insert_plugin_template();
        hits.retain(|&i| match &picker.commands[i] {
            PaletteCommand::BuiltIn(action) => self.action_available(*action),
            PaletteCommand::Template(_) => show_templates,
            PaletteCommand::Panel(_) => self.can_open_plugin_panel(),
        });
        let show_recent = query.trim().is_empty();
        self.overlays.picker.recent = 0;
        if show_recent {
            let recent: Vec<usize> = self
                .history
                .commands
                .iter()
                .filter(|&&a| self.action_available(a))
                .filter_map(|&a| palette().iter().position(|&e| e == a))
                .collect();
            hits.retain(|i| !recent.contains(i));
            self.overlays.picker.recent = recent.len();
            hits.splice(0..0, recent);
        }
        self.overlays.picker.hits = hits;
    }

    pub(crate) fn palette_command(&self, row: usize) -> Option<&PaletteCommand> {
        let picker = &self.overlays.picker;
        picker.commands.get(*picker.hits.get(row)?)
    }

    /// 重载不会把用户选中的命令换成另一条同名、同位置的命令。
    pub(in crate::app) fn refresh_plugin_commands(&mut self) {
        if !self.overlays.picker.open || !self.picker_lists_commands() {
            return;
        }
        let selected = self.palette_command(self.overlays.picker.selected).cloned();
        self.overlays.picker.commands.clear();
        self.overlays.picker.armed_confirm = None;
        self.palette_refresh();
        let picker = &mut self.overlays.picker;
        picker.command_rows_pending = true;
        let restored = selected.and_then(|old| {
            picker
                .hits
                .iter()
                .position(|&i| picker.commands[i].same_id(&old))
        });
        picker.selected = restored.unwrap_or(picker.hits.len());
        if restored.is_none() {
            picker.scroll = 0.;
        }
        self.relayout();
        if restored.is_some() && self.overlays.picker.open {
            self.picker_reveal();
        }
        self.request_redraw();
    }

    pub(in crate::app) fn execute_palette_action(&mut self, action: Action) {
        self.close_picker();
        self.history.commands.retain(|&a| a != action);
        self.history.commands.insert(0, action);
        self.history.commands.truncate(5);
        self.run_action(action);
        self.request_redraw();
    }

    /// 只有内置动作进入最近使用记录，模板命令按注册身份与打开时的文档快照执行。
    pub(in crate::app) fn palette_accept(&mut self) {
        let selected = self.overlays.picker.selected;
        match self.palette_command(selected).cloned() {
            Some(PaletteCommand::BuiltIn(action)) => {
                if action_requires_confirm(action)
                    && self.overlays.picker.armed_confirm != Some(selected)
                {
                    self.overlays.picker.armed_confirm = Some(selected);
                    self.request_redraw();
                    return;
                }
                self.execute_palette_action(action);
            }
            Some(PaletteCommand::Template(template)) => {
                if !self.ime.field_preedit.is_empty() || !self.ime.preedit.is_empty() {
                    return;
                }
                if self.overlays.picker.template_target.is_none()
                    || self.overlays.picker.template_target != self.plugin_template_target()
                {
                    self.close_picker();
                    self.flash(plinth_i18n::t!("plugin-template-target-changed"));
                    return;
                }
                self.close_picker();
                self.run_plugin_template(&template);
            }
            Some(PaletteCommand::Panel(command)) => {
                if !self.ime.field_preedit.is_empty() || !self.ime.preedit.is_empty() {
                    return;
                }
                self.open_plugin_panel(&command.plugin_id, &command.id);
            }
            None => {}
        }
    }
}

/// 需要在 `⌘P` 中通过二次回车防误触确认的危险或破坏性操作。
pub(crate) fn action_requires_confirm(action: Action) -> bool {
    matches!(
        action,
        Action::ClearRecent
            | Action::CloseAllTabs
            | Action::CloseOtherTabs
            | Action::CloseFolder
            | Action::DeleteFile
            | Action::DeleteFilePermanently
            | Action::ClearBookmarks
            | Action::Quit
    )
}
