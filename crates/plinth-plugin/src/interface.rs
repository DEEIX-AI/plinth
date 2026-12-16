//! 将 Winc 的贡献绑定到同一插件内可用的命令。未解析的目标不能回退到内置动作。
use crate::{Package, fields::Schema};
use plinth_config::plugin::{
    ButtonIcon, ButtonLocation, DialogFooterButton, KeybindingTarget, MenuLocation, MenuPosition,
    Platform, When,
};

/// 一项贡献的最终目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// 写作片段，索引指向宿主的片段列表。
    Snippet,
    /// 手动命令。
    Command,
    /// 声明式对话框在字段定义中的下标。
    Dialog(usize),
    /// 该插件的设置表单。
    Settings,
}
/// 显示入口。每个声明使用独立的可见条件。
#[derive(Debug, Clone)]
pub enum Place {
    /// 可搜索的命令或对话框。
    Palette,
    /// 右键菜单。
    Menu(Vec<MenuLocation>, MenuPosition),
    /// 带图标的工具按钮。
    Button(ButtonLocation, Option<ButtonIcon>),
    /// 快捷键及其额外语言限制。
    Shortcut(String, Option<Vec<String>>),
}
/// 经过同包目标校验的入口。
#[derive(Debug, Clone)]
pub struct Item {
    /// 命令所属插件。
    pub id: String,
    /// 用户看到的标题。
    pub title: String,
    /// 用于搜索的局部 ID。
    pub key: String,
    /// 目标在宿主命令列表中的下标。表单使用同包首条命令的权限和字段定义。
    pub index: usize,
    /// 操作。
    pub target: Target,
    /// 入口。
    pub place: Place,
    /// 独立于目标本身的附加条件。
    pub when: When,
}

impl Package {
    /// 在命令面板提供片段，供有选区时直接展开。
    pub fn snippet_items(&self, base: usize) -> Vec<Item> {
        self.snippets
            .iter()
            .enumerate()
            .map(|(i, s)| Item {
                id: self.manifest.id.clone(),
                title: s.name.clone(),
                key: format!("snippet:{}.{}", self.manifest.id, s.name),
                index: base + i,
                target: Target::Snippet,
                place: Place::Palette,
                when: When::default(),
            })
            .collect()
    }
    /// 绑定本插件的面板、菜单、按钮和快捷键。调用方给出已注册的命令数。
    pub fn interface(&self, base: usize, schema: &Schema) -> Vec<Item> {
        let commands = self.actions().map(|(_, c)| c).collect::<Vec<_>>();
        if commands.is_empty() {
            return Vec::new();
        }
        let id = &self.manifest.id;
        let mut items: Vec<_> = commands
            .iter()
            .enumerate()
            .map(|(i, c)| Item {
                id: id.clone(),
                title: c.run.name.clone(),
                key: c.id.clone(),
                index: base + i,
                target: Target::Command,
                place: Place::Palette,
                when: When::default(),
            })
            .collect();
        let prefix = format!("{id}.");
        for (i, d) in schema.dialogs.iter().enumerate() {
            if !d
                .footer
                .left
                .iter()
                .chain(&d.footer.right)
                .all(|b| match b {
                    DialogFooterButton::Apply { .. } => true,
                    DialogFooterButton::Command { command, .. } => commands
                        .iter()
                        .any(|c| c.id == command.strip_prefix(&prefix).unwrap_or(command)),
                })
            {
                continue;
            }
            items.push(Item {
                id: id.clone(),
                title: d.title.clone(),
                key: format!("dialog:{prefix}{}", d.id),
                index: base,
                target: Target::Dialog(i),
                place: Place::Palette,
                when: When::default(),
            });
        }
        let roots = items.len();
        let mut bind =
            |target: &KeybindingTarget, place: Place, when: &When, title: Option<&String>| {
                let key = match target {
                    KeybindingTarget::Command(s) => s.strip_prefix(&prefix).unwrap_or(s),
                    KeybindingTarget::Dialog(s) => s,
                    _ => return,
                };
                let Some(root) = items[..roots].iter().find(|item| item.key == key) else {
                    return;
                };
                items.push(Item {
                    title: title.unwrap_or(&root.title).clone(),
                    place,
                    when: when.clone(),
                    ..root.clone()
                });
            };
        for menu in &self.manifest.menus {
            bind(
                &menu.target,
                Place::Menu(menu.locations.clone(), menu.position),
                &menu.when,
                menu.title.as_ref(),
            );
        }
        for button in &self.manifest.buttons {
            bind(
                &button.target,
                Place::Button(button.location, button.icon.clone()),
                &button.when,
                Some(&button.title),
            );
        }
        for key in &self.manifest.keybindings {
            if key.platforms.contains(Platform::LOCAL) {
                bind(
                    &key.target,
                    Place::Shortcut(key.key.clone(), key.languages.clone()),
                    &key.when,
                    None,
                );
            }
        }
        if !schema.settings.is_empty() {
            items.push(Item {
                id: id.clone(),
                title: plinth_i18n::t!("plugin-configure", name = self.manifest.name.as_str()),
                key: format!("settings:{id}"),
                index: base,
                target: Target::Settings,
                place: Place::Palette,
                when: When::default(),
            });
        }
        items
    }
}
