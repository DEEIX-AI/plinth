//! macOS 菜单栏。文档命令仍由编辑器的 `Action` 分发，窗口命令交给 `AppKit`。

use std::cell::{Cell, RefCell};

use objc2::runtime::Bool;
use plinth_i18n::t;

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

/// 在原生菜单上显示的命令可用性。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct MenuState {
    pub enabled: bool,
    pub checked: bool,
    pub hidden: bool,
}

enum Entry {
    Command(Action),
    Group(&'static str, &'static [Action]),
    System(&'static str, Sel),
    Delegate(&'static str, Sel),
    Link(&'static str, &'static str),
    Divider,
}

impl From<Action> for Entry {
    fn from(action: Action) -> Self {
        Self::Command(action)
    }
}

fn title(action: Action) -> &'static str {
    use Action::*;
    match action {
        OpenFile => t!("menu-open-file"),
        ShowCommands => t!("menu-command-palette"),
        ToggleSidebar => t!("menu-sidebar"),
        ToggleStatusBar => t!("menu-status-bar"),
        ToggleLineNumbers => t!("settings-line-numbers"),
        ToggleStickyScroll => t!("settings-sticky-scroll"),
        ToggleWordWrap => t!("settings-word-wrap"),
        ToggleMinimap => t!("settings-minimap"),
        ToggleTerminalPanel => t!("settings-terminal-module"),
        MarkdownFocusMode => t!("settings-markdown-focus"),
        MarkdownTypewriterMode => t!("settings-markdown-typewriter"),
        ToggleReadOnly => t!("menu-read-only"),
        MarkdownSourceMode => t!("menu-source-mode"),
        ToggleAttribution => t!("menu-display-attribution"),
        _ => {
            let title = action.title();
            title
                .split_once("：")
                .or_else(|| title.split_once(": "))
                .map_or(title, |(_, label)| label)
        }
    }
}

fn native_edit(action: Action) -> Option<Sel> {
    use Action::*;
    Some(match action {
        Copy => sel!(copy:),
        Cut => sel!(cut:),
        Paste => sel!(paste:),
        SelectAll => sel!(selectAll:),
        Undo => sel!(undo:),
        Redo => sel!(redo:),
        _ => return None,
    })
}

extern "C-unwind" fn run_action(_this: *mut AnyObject, _cmd: Sel, sender: *mut AnyObject) {
    // SAFETY: 由主线程上的 NSMenuItem 派发，sender 是有效的菜单项。
    let index: isize = unsafe { msg_send![sender, tag] };
    let Some(&action) = usize::try_from(index).ok().and_then(|i| ACTIONS.get(i)) else {
        return;
    };
    if super::settings_preview::is_key() {
        if let Some(selector) = native_edit(action) {
            // SAFETY: 原生预览窗口已被验证是键窗口，由 AppKit 将标准编辑命令发送给当前输入控件。
            unsafe {
                let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                let _: Bool = msg_send![
                    app, sendAction: selector, to: std::ptr::null::<AnyObject>(), from: sender
                ];
            }
        }
        return;
    }
    if let Some(handler) = HANDLER.get() {
        handler(action);
    }
}

extern "C-unwind" fn preview(_this: *mut AnyObject, _cmd: Sel, _sender: *mut AnyObject) {
    super::settings_preview::show();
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
    let preview = super::settings_preview::is_key();
    ITEMS.with_borrow(|items| {
        for entry in items {
            let state = if preview {
                MenuState {
                    enabled: native_edit(entry.action).is_some(),
                    ..entry.state
                }
            } else {
                entry.state
            };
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
    add_method(delegate_class, c"plinthShowSettingsPreview:", preview);
    add_method(delegate_class, c"plinthOpenHelpLink:", open_link);
    add_method(delegate_class, c"menuWillOpen:", menu_will_open);
    add_method(delegate_class, c"menuDidClose:", menu_did_close);

    use Action::*;
    use Entry::{Delegate, Divider, Group, Link, System};

    // SAFETY: 在 winit 启动后从主线程调用。AppKit 持有 app、mainMenu、windowsMenu 和 delegate；
    // 临时创建的菜单项由 Retained 管理，插入后由父菜单继续持有。
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let main: *mut AnyObject = msg_send![app, mainMenu];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        let (Some(main), Some(target)) = (main.as_ref(), delegate.as_ref()) else {
            return;
        };
        let menus = [
            (
                t!("menu-file"),
                vec![
                    NewFile.into(),
                    NewWindow.into(),
                    OpenFile.into(),
                    OpenFolder.into(),
                    AddFolder.into(),
                    OpenRecent.into(),
                    QuickOpen.into(),
                    Divider,
                    Save.into(),
                    SaveAs.into(),
                    Group(
                        t!("menu-import-group"),
                        &[
                            ImportAuto,
                            ImportNotion,
                            ImportFeishu,
                            ImportDocx,
                            ImportMarkdownFolder,
                        ],
                    ),
                    Group(
                        t!("menu-export-group"),
                        &[
                            ExportPdf,
                            ExportHtml,
                            ExportImage,
                            ExportMarkdown,
                            ExportDocx,
                        ],
                    ),
                    Divider,
                    CloseTab.into(),
                    ReopenClosed.into(),
                    CloseFolder.into(),
                    System(t!("cmd-close-window"), sel!(performClose:)),
                    Divider,
                    RevealActiveFile.into(),
                    CopyActivePath.into(),
                    CopyRelativePath.into(),
                    CopyReference.into(),
                    OpenInTerminal.into(),
                ],
            ),
            (
                t!("menu-edit"),
                vec![
                    Undo.into(),
                    Redo.into(),
                    Divider,
                    Cut.into(),
                    Copy.into(),
                    Paste.into(),
                    SelectAll.into(),
                    Divider,
                    MarkdownCopy.into(),
                    MarkdownCopyRich.into(),
                    MarkdownPastePlain.into(),
                    Divider,
                    Find.into(),
                    Replace.into(),
                    FindNext.into(),
                    FindPrevious.into(),
                    GoToLine.into(),
                    GoToSymbol.into(),
                    FindInFiles.into(),
                    ReplaceInFiles.into(),
                    Divider,
                    ToggleComment.into(),
                    IndentLines.into(),
                    OutdentLines.into(),
                    MoveLinesUp.into(),
                    MoveLinesDown.into(),
                    Divider,
                    Group(
                        t!("menu-attribution-group"),
                        &[
                            PasteAsAi,
                            PasteEditsFromAi,
                            MarkSelectionAsAi,
                            ClearSelectionAttribution,
                        ],
                    ),
                ],
            ),
            (
                t!("menu-paragraph"),
                vec![
                    MarkdownParagraph.into(),
                    MarkdownHeading1.into(),
                    MarkdownHeading2.into(),
                    MarkdownHeading3.into(),
                    MarkdownHeading4.into(),
                    MarkdownHeading5.into(),
                    MarkdownHeading6.into(),
                    Divider,
                    MarkdownBulletList.into(),
                    MarkdownOrderedList.into(),
                    MarkdownQuote.into(),
                    Divider,
                    MarkdownTable.into(),
                    MarkdownCodeBlock.into(),
                    MarkdownMathBlock.into(),
                ],
            ),
            (
                t!("menu-format"),
                vec![
                    MarkdownBold.into(),
                    MarkdownItalic.into(),
                    MarkdownCode.into(),
                    MarkdownStrikethrough.into(),
                    MarkdownHighlight.into(),
                    Divider,
                    MarkdownLink.into(),
                    MarkdownImage.into(),
                ],
            ),
            (
                t!("menu-view"),
                vec![
                    MarkdownSourceMode.into(),
                    ToggleReadOnly.into(),
                    MarkdownFocusMode.into(),
                    MarkdownTypewriterMode.into(),
                    Divider,
                    ToggleSidebar.into(),
                    ShowFiles.into(),
                    ShowOutline.into(),
                    ToggleStatusBar.into(),
                    ToggleTerminalPanel.into(),
                    EnableTerminal.into(),
                    Divider,
                    ToggleLineNumbers.into(),
                    ToggleWordWrap.into(),
                    ToggleStickyScroll.into(),
                    ToggleMinimap.into(),
                    ToggleDiffLayout.into(),
                    ToggleAttribution.into(),
                    Divider,
                    Group(t!("menu-theme-group"), &[ThemeAuto, ThemeLight, ThemeDark]),
                    ZoomIn.into(),
                    ZoomOut.into(),
                    ResetZoom.into(),
                    Divider,
                    ShowCommands.into(),
                ],
            ),
        ];
        for (offset, (label, entries)) in menus.into_iter().enumerate() {
            if let Some((root, _menu)) = submenu(label, &entries, target) {
                let count: isize = msg_send![main, numberOfItems];
                let index = count.min(1 + offset as isize);
                let () = msg_send![main, insertItem: &*root, atIndex: index];
            }
        }

        let window_menu: *mut AnyObject = msg_send![app, windowsMenu];
        if let Some(window_menu) = window_menu.as_ref() {
            let fullscreen = System(t!("menu-fullscreen"), sel!(toggleFullScreen:));
            append(window_menu, &fullscreen, target);
            append(window_menu, &Divider, target);
            let tabs = Group(
                t!("menu-tabs-and-splits"),
                &[
                    PreviousTab,
                    NextTab,
                    SplitRight,
                    SplitDown,
                    MoveToSplitRight,
                    MoveToSplitDown,
                    PreviousPane,
                    NextPane,
                    Unsplit,
                ],
            );
            append(window_menu, &tabs, target);
        }

        let help = [
            Link(
                t!("menu-quick-start"),
                concat!(env!("CARGO_PKG_REPOSITORY"), "#get-started"),
            ),
            ReleaseNotes.into(),
            Link(t!("settings-website"), env!("CARGO_PKG_HOMEPAGE")),
            Link(
                t!("menu-report-issue"),
                concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new/choose"),
            ),
            Divider,
            Link(
                t!("settings-license"),
                concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/HEAD/LICENSE"),
            ),
            Link(
                t!("menu-privacy"),
                concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/HEAD/docs/privacy.md"),
            ),
            Divider,
            Delegate(
                t!("menu-settings-preview"),
                sel!(plinthShowSettingsPreview:),
            ),
        ];
        if let Some((root, menu)) = submenu(t!("menu-help"), &help, target) {
            let () = msg_send![main, addItem: &*root];
            let () = msg_send![app, setHelpMenu: &*menu];
        }
    }
}

/// # Safety
/// 调用方必须是主线程，且 target 是存活的应用委托。
unsafe fn submenu(
    title: &str,
    entries: &[Entry],
    target: &AnyObject,
) -> Option<(Retained<AnyObject>, Retained<AnyObject>)> {
    let label = ns_string(title)?;
    // SAFETY: 主线程并且委托有效，由调用方保证。菜单与菜单项由 Retained 持有。
    unsafe {
        let menu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
        let menu: *mut AnyObject = msg_send![menu, initWithTitle: &*label];
        let menu = Retained::from_raw(menu)?;
        let () = msg_send![&*menu, setDelegate: target];
        let () = msg_send![&*menu, setAutoenablesItems: Bool::NO];
        for entry in entries {
            append(&menu, entry, target);
        }
        let item = native_item(title, None)?;
        let () = msg_send![&*item, setSubmenu: &*menu];
        Some((item, menu))
    }
}

/// # Safety
/// 菜单和委托须在主线程上有效。
unsafe fn append(menu: &AnyObject, entry: &Entry, target: &AnyObject) {
    // SAFETY: 主线程且菜单、委托有效，由调用方保证。addItem 会持有插入的对象。
    unsafe {
        let item = match entry {
            Entry::Command(action) => action_item(*action, target),
            Entry::Group(title, actions) => {
                let children: Vec<_> = actions.iter().copied().map(Entry::Command).collect();
                submenu(title, &children, target).map(|(item, _)| {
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
            Entry::System(title, selector) => native_item(title, Some(*selector)),
            Entry::Delegate(title, selector) => native_item(title, Some(*selector)).map(|item| {
                let () = msg_send![&*item, setTarget: target];
                item
            }),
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
        let item = native_item(title(action), Some(sel!(plinthDesktopAction:)))?;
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
    use crate::keymap::{Custom, KeyCode, Mods, Preset};

    #[test]
    fn menu_shows_effective_bindings_and_the_settings_field_edit_keys() {
        let custom_save = Stroke {
            key: KeyCode::Char('6'),
            mods: Mods::META | Mods::CTRL,
        };
        let mut custom = Custom::default();
        custom.set(Action::Save, vec![(custom_save, None)]);
        keymap::install(Preset::VsCode, &custom);
        assert_eq!(
            effective_shortcut(Action::Save, Context::Editor, false),
            Some(custom_save)
        );
        let copy = effective_shortcut(Action::Copy, Context::Other, true).unwrap();
        assert_eq!(copy.key, KeyCode::Char('c'));
        assert_eq!(copy.mods, Mods::META);
    }
}
