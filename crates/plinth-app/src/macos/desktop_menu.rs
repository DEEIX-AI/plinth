//! macOS 菜单栏。文档命令仍由编辑器的 `Action` 分发，窗口命令交给 `AppKit`。

use std::cell::{Cell, RefCell};

use objc2::runtime::Bool;
use plinth_i18n::t;

use crate::app::desktop_menu::spec::{self, DesktopEntry, MenuAnchorIcon, action_title};
use crate::keymap::{self, ACTIONS, Action, Context, Lookup, Stroke};

use super::app_menu::{DELEGATE, add_method};
use super::files::ns_string;
use super::*;

type Handler = Box<dyn Fn(Action) + Send + Sync>;

static HANDLER: OnceLock<Handler> = OnceLock::new();

thread_local! {
    static ITEMS: RefCell<Vec<CommandItem>> = const { RefCell::new(Vec::new()) };
    static KEY_CONTEXT: Cell<Option<(Context, bool)>> = const { Cell::new(None) };
}

struct CommandItem {
    item: Retained<AnyObject>,
    action: Action,
    state: MenuState,
}

/// 在原生菜单上显示的命令可用性（与跨平台桌面菜单共用 [`DesktopMenuState`](crate::app::desktop_menu::DesktopMenuState)）。
use crate::app::desktop_menu::DesktopMenuState as MenuState;

enum Entry {
    Command(Action),
    Group(&'static str, Option<MenuAnchorIcon>, &'static [Action]),
    Submenu(&'static str, Option<MenuAnchorIcon>, Vec<Entry>),
    Planned(&'static str, Option<MenuAnchorIcon>),
    System(&'static str, Sel),
    Link(&'static str, &'static str),
    Divider,
}

impl From<DesktopEntry> for Entry {
    fn from(entry: DesktopEntry) -> Self {
        match entry {
            DesktopEntry::Command(action) => Self::Command(action),
            DesktopEntry::Group(title, icon, actions) => Self::Group(title, icon, actions),
            DesktopEntry::Submenu(title, icon, children) => {
                Self::Submenu(title, icon, children.into_iter().map(Into::into).collect())
            }
            DesktopEntry::Planned(title, icon) => Self::Planned(title, icon),
            DesktopEntry::Link(title, url) => Self::Link(title, url),
            DesktopEntry::ToggleFullscreen | DesktopEntry::Divider => Self::Divider,
        }
    }
}

extern "C-unwind" fn run_action(_this: *mut AnyObject, _cmd: Sel, sender: *mut AnyObject) {
    // SAFETY: 由主线程上的 NSMenuItem 派发，sender 是有效的菜单项。
    let index: isize = unsafe { msg_send![sender, tag] };
    let Some(&action) = usize::try_from(index).ok().and_then(|i| ACTIONS.get(i)) else {
        return;
    };
    if let Some(handler) = HANDLER.get() {
        handler(action);
    }
}

extern "C-unwind" fn open_link(_this: *mut AnyObject, _cmd: Sel, sender: *mut AnyObject) {
    // SAFETY: sender 是本模块创建的 NSMenuItem，representedObject 由该菜单项持有。
    let url = unsafe {
        let string: *mut AnyObject = msg_send![sender, representedObject];
        string
            .as_ref()
            .and_then(|value| super::files::rust_string(value))
    };
    if let Some(url) = url {
        let _ = crate::system::open_url(&url);
    }
}

extern "C-unwind" fn menu_will_open(_this: *mut AnyObject, _cmd: Sel, menu: *mut AnyObject) {
    apply_states();
    show_shortcuts(menu, KEY_CONTEXT.get());
}

extern "C-unwind" fn menu_did_close(_this: *mut AnyObject, _cmd: Sel, menu: *mut AnyObject) {
    // 菜单关闭后继续由窗口按焦点和输入法状态分发快捷键。
    show_shortcuts(menu, None);
}

fn effective_shortcut(action: Action, context: Context, field: bool) -> Option<Stroke> {
    if field && let Some(stroke) = keymap::field_edit_stroke(action) {
        return Some(stroke);
    }
    let action = match (action, context) {
        (Action::Copy, Context::Terminal) => Action::TerminalCopy,
        (Action::Paste, Context::Terminal) => Action::TerminalPaste,
        (Action::Find, Context::Terminal) => Action::FindInTerminal,
        (action, _) => action,
    };
    let stroke = keymap::single_stroke(action, context)?;
    match keymap::lookup(&keymap::current(), stroke, None, context) {
        Lookup::Run(actions) if actions.first() == Some(&action) => Some(stroke),
        _ => None,
    }
}

fn show_shortcuts(menu: *mut AnyObject, context: Option<(Context, bool)>) {
    let Some(empty) = ns_string("") else {
        return;
    };
    ITEMS.with_borrow(|items| {
        for entry in items {
            // SAFETY: AppKit 在主线程调用菜单委托，登记的菜单项由 `ITEMS` 持有。
            unsafe {
                let parent: *mut AnyObject = msg_send![&*entry.item, menu];
                let child: *mut AnyObject = msg_send![&*entry.item, submenu];
                if parent != menu || !child.is_null() {
                    continue;
                }
                let shortcut = context
                    .and_then(|(context, field)| effective_shortcut(entry.action, context, field))
                    .and_then(super::key_equivalent)
                    .and_then(|(key, mask)| Some((ns_string(&key)?, mask)));
                let (key, mask) = shortcut
                    .as_ref()
                    .map_or((&empty, 0), |(key, mask)| (key, *mask));
                let () = msg_send![&*entry.item, setKeyEquivalent: &**key];
                let () = msg_send![&*entry.item, setKeyEquivalentModifierMask: mask];
            }
        }
    });
}

fn apply_states() {
    ITEMS.with_borrow(|items| {
        for entry in items {
            let state = entry.state;
            // SAFETY: 本函数仅在主线程使用，因 Retained 而有效的菜单项允许更新以下公开属性。
            unsafe {
                let () = msg_send![&*entry.item, setEnabled: Bool::new(state.enabled)];
                let () = msg_send![&*entry.item, setHidden: Bool::new(state.hidden)];
                let () = msg_send![&*entry.item, setState: isize::from(state.checked)];
            }
        }
    });
}

/// 同步当前键窗口的命令状态，鼠标移动等不改变可用性的事件不写 `AppKit` 属性。
pub(crate) fn refresh(context: Option<(Context, bool)>, state: impl Fn(Action) -> MenuState) {
    KEY_CONTEXT.set(context);
    let changed = ITEMS.with_borrow_mut(|items| {
        let mut changed = false;
        for entry in items {
            let updated = state(entry.action);
            changed |= updated != entry.state;
            entry.state = updated;
        }
        changed
    });
    if changed {
        apply_states();
    }
}

/// 在原生应用菜单与窗口菜单之间加入编辑器的菜单，并保留系统窗口列表和程序坞行为。
pub(crate) fn install(run: impl Fn(Action) + Send + Sync + 'static) {
    if HANDLER.set(Box::new(run)).is_err() {
        return;
    }
    let Some(delegate_class) = AnyClass::get(DELEGATE) else {
        return;
    };
    add_method(delegate_class, c"plinthDesktopAction:", run_action);
    add_method(delegate_class, c"plinthOpenHelpLink:", open_link);
    add_method(delegate_class, c"menuWillOpen:", menu_will_open);
    add_method(delegate_class, c"menuDidClose:", menu_did_close);

    use Action::*;
    use Entry::{Divider, Group, System};

    // SAFETY: 在 winit 启动后从主线程调用。AppKit 持有 app、mainMenu、windowsMenu 和 delegate；
    // 临时创建的菜单项由 Retained 管理，插入后由父菜单继续持有。
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let main: *mut AnyObject = msg_send![app, mainMenu];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        let (Some(main), Some(target)) = (main.as_ref(), delegate.as_ref()) else {
            return;
        };
        let mut file: Vec<Entry> = spec::file_entries(false)
            .into_iter()
            .map(Into::into)
            .collect();
        if let Some(pos) = file
            .iter()
            .position(|entry| matches!(entry, Entry::Command(CloseFolder)))
        {
            file.insert(pos + 1, System(t!("cmd-close-window"), sel!(performClose:)));
        }
        let menus: [(&str, Vec<Entry>); 4] = [
            (t!("menu-file"), file),
            (
                t!("menu-edit"),
                spec::edit_entries().into_iter().map(Into::into).collect(),
            ),
            (
                t!("menu-format"),
                spec::format_entries().into_iter().map(Into::into).collect(),
            ),
            (
                t!("menu-view"),
                spec::view_entries(false)
                    .into_iter()
                    .map(Into::into)
                    .collect(),
            ),
        ];
        for (offset, (label, entries)) in menus.into_iter().enumerate() {
            if let Some((root, _menu)) = submenu(label, &entries, target, true) {
                let count: isize = msg_send![main, numberOfItems];
                let index = count.min(1 + offset as isize);
                let () = msg_send![main, insertItem: &*root, atIndex: index];
            }
        }

        let window_menu: *mut AnyObject = msg_send![app, windowsMenu];
        if let Some(window_menu) = window_menu.as_ref() {
            let fullscreen = System(t!("menu-fullscreen"), sel!(toggleFullScreen:));
            append(window_menu, &fullscreen, target, false, None);
            append(window_menu, &Divider, target, false, None);
            let tabs = Group(t!("menu-tabs-and-splits"), None, spec::window_tab_actions());
            append(window_menu, &tabs, target, false, None);
        }

        let help: Vec<Entry> = spec::help_entries().into_iter().map(Into::into).collect();
        if let Some((root, menu)) = submenu(t!("menu-help"), &help, target, true) {
            let () = msg_send![main, addItem: &*root];
            let () = msg_send![app, setHelpMenu: &*menu];
        }
    }
}

fn entry_icon(entry: &Entry) -> Option<MenuAnchorIcon> {
    match entry {
        Entry::Command(action) => spec::action_icon(*action),
        Entry::Submenu(_, icon, _) | Entry::Group(_, icon, _) | Entry::Planned(_, icon) => *icon,
        Entry::System(..) | Entry::Link(..) | Entry::Divider => None,
    }
}

/// Returns a native template `NSImage` backed by the named Apple SF Symbol.
pub(super) unsafe fn sf_symbol_image(symbol: &str) -> Option<Retained<AnyObject>> {
    let name = ns_string(symbol)?;
    // SAFETY: 主线程由调用方保证；`NSImage +imageWithSystemSymbolName:accessibilityDescription:`
    // 为 AppKit 公开类方法，返回自动释放的模板 NSImage 或 nil，判空后用 Retained::retain 持有。
    unsafe {
        let image: *mut AnyObject = msg_send![
            class!(NSImage),
            imageWithSystemSymbolName: &*name,
            accessibilityDescription: std::ptr::null::<AnyObject>()
        ];
        Retained::retain(image)
    }
}

/// Transparent 14x14 template image keeping iconless menu sections aligned on the same text rail.
pub(super) unsafe fn spacer_image() -> Option<Retained<AnyObject>> {
    // SAFETY: 主线程由调用方保证；`[[NSImage alloc] initWithSize:]` 创建空白透明模板图。
    unsafe {
        let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let image: *mut AnyObject = msg_send![image, initWithSize: CGSize::new(14.0, 14.0)];
        let image = Retained::from_raw(image)?;
        let () = msg_send![&*image, setTemplate: Bool::YES];
        Some(image)
    }
}

/// # Safety
/// 调用方必须是主线程，且 target 是存活的应用委托。
unsafe fn submenu(
    title: &str,
    entries: &[Entry],
    target: &AnyObject,
    top_level: bool,
) -> Option<(Retained<AnyObject>, Retained<AnyObject>)> {
    let label = ns_string(title)?;
    // SAFETY: 主线程并且委托有效，由调用方保证。菜单与菜单项由 Retained 持有。
    unsafe {
        let menu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
        let menu: *mut AnyObject = msg_send![menu, initWithTitle: &*label];
        let menu = Retained::from_raw(menu)?;
        let () = msg_send![&*menu, setDelegate: target];
        let () = msg_send![&*menu, setAutoenablesItems: Bool::NO];
        let align_sections = top_level && entries.iter().any(|entry| entry_icon(entry).is_some());
        let spacer = if align_sections { spacer_image() } else { None };
        for (section_index, section) in entries
            .split(|entry| matches!(entry, Entry::Divider))
            .enumerate()
        {
            if section_index > 0 {
                append(&menu, &Entry::Divider, target, false, None);
            }
            let section_needs_spacer = align_sections
                && !section
                    .iter()
                    .any(|entry| entry_icon(entry).is_some() || matches!(entry, Entry::System(..)));
            for entry in section {
                let row_spacer = section_needs_spacer.then_some(spacer.as_deref()).flatten();
                append(&menu, entry, target, top_level, row_spacer);
            }
        }
        let item = native_item(title, None)?;
        let () = msg_send![&*item, setSubmenu: &*menu];
        Some((item, menu))
    }
}

/// # Safety
/// 菜单和委托须在主线程上有效。
unsafe fn append(
    menu: &AnyObject,
    entry: &Entry,
    target: &AnyObject,
    with_icon: bool,
    spacer: Option<&AnyObject>,
) {
    // SAFETY: 主线程且菜单、委托有效，由调用方保证。addItem 会持有插入的对象。
    unsafe {
        let item = match entry {
            Entry::Command(action) => action_item(*action, target),
            Entry::Group(title, _, actions) => {
                let children: Vec<_> = actions.iter().copied().map(Entry::Command).collect();
                submenu(title, &children, target, false).map(|(item, _)| {
                    if let Some(&action) = actions.first()
                        && action.module() == Some(crate::keymap::Module::Agent)
                    {
                        ITEMS.with_borrow_mut(|items| {
                            items.push(CommandItem {
                                item: item.clone(),
                                action,
                                state: MenuState::default(),
                            })
                        });
                    }
                    item
                })
            }
            Entry::Submenu(title, _, children) => {
                submenu(title, children, target, false).map(|(item, _)| item)
            }
            Entry::Planned(title, _) => {
                native_item(&spec::planned_title(title), None).map(|item| {
                    let () = msg_send![&*item, setEnabled: Bool::NO];
                    item
                })
            }
            Entry::System(title, selector) => native_item(title, Some(*selector)),
            Entry::Link(title, url) => native_item(title, Some(sel!(plinthOpenHelpLink:)))
                .and_then(|item| {
                    let url = ns_string(url)?;
                    let () = msg_send![&*item, setTarget: target];
                    let () = msg_send![&*item, setRepresentedObject: &*url];
                    Some(item)
                }),
            Entry::Divider => {
                let separator: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
                Retained::retain(separator)
            }
        };
        if let Some(item) = item {
            if with_icon {
                if let Some(icon) = entry_icon(entry) {
                    if let Some(image) = sf_symbol_image(icon.sf_symbol()) {
                        let () = msg_send![&*item, setImage: &*image];
                    }
                } else if let Some(spacer) = spacer {
                    let () = msg_send![&*item, setImage: spacer];
                }
            }
            let () = msg_send![menu, addItem: &*item];
        }
    }
}

/// # Safety
/// 须在主线程调用，target 必须在菜单项存在期间保持有效。
unsafe fn action_item(action: Action, target: &AnyObject) -> Option<Retained<AnyObject>> {
    let index = ACTIONS.iter().position(|candidate| *candidate == action)?;
    // SAFETY: 主线程和委托的生命周期由调用方保证。
    unsafe {
        let item = native_item(action_title(action), Some(sel!(plinthDesktopAction:)))?;
        let () = msg_send![&*item, setTarget: target];
        let () = msg_send![&*item, setTag: index as isize];
        ITEMS.with_borrow_mut(|items| {
            items.push(CommandItem {
                item: item.clone(),
                action,
                state: MenuState::default(),
            })
        });
        Some(item)
    }
}

/// # Safety
/// 须在主线程调用。
unsafe fn native_item(title: &str, selector: Option<Sel>) -> Option<Retained<AnyObject>> {
    let label = ns_string(title)?;
    let key = ns_string("")?;
    // SAFETY: 主线程由调用方保证。初始化方法复制标题和快捷键，返回的对象交给 Retained。
    unsafe {
        let item: *mut AnyObject = msg_send![class!(NSMenuItem), alloc];
        let item: *mut AnyObject = msg_send![
            item, initWithTitle: &*label, action: selector, keyEquivalent: &*key
        ];
        Retained::from_raw(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Custom, KeyCode, Mods};

    #[test]
    fn menu_shows_effective_bindings_and_the_settings_field_edit_keys() {
        let custom_save = Stroke {
            key: KeyCode::Char('6'),
            mods: Mods::META | Mods::CTRL,
        };
        let mut custom = Custom::default();
        custom.set(Action::Save, vec![(custom_save, None)]);
        keymap::install(&custom);
        assert_eq!(
            effective_shortcut(Action::Save, Context::Editor, false),
            Some(custom_save)
        );
        let copy = effective_shortcut(Action::Copy, Context::Other, true).unwrap();
        assert_eq!(copy.key, KeyCode::Char('c'));
        assert_eq!(copy.mods, Mods::META);
        keymap::install(&Custom::default());
    }

    #[test]
    fn every_menu_anchor_sf_symbol_resolves_to_native_nsimage() {
        assert_eq!(
            crate::macos::tests::method_encoding(
                c"NSImage",
                sel!(imageWithSystemSymbolName:accessibilityDescription:),
                false,
            ),
            "@@:@@"
        );
        // SAFETY: `NSImage +imageWithSystemSymbolName:accessibilityDescription:` 和
        // `initWithSize:` 为线程安全的只读图像构建 API，仅在断言后立即释放。
        unsafe {
            assert!(spacer_image().is_some(), "spacer image should allocate");
            for &icon in MenuAnchorIcon::ALL {
                assert!(
                    sf_symbol_image(icon.sf_symbol()).is_some(),
                    "missing SF Symbol {} for {icon:?}",
                    icon.sf_symbol()
                );
            }
        }
    }
}
