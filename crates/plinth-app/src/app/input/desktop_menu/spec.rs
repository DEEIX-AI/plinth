//! 跨平台共用的主菜单结构、本地化标题与命令可用性状态。

use plinth_i18n::t;

use crate::keymap::Action;

/// 桌面主菜单上一项的可用性、勾选和隐藏状态。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DesktopMenuState {
    pub enabled: bool,
    pub checked: bool,
    pub hidden: bool,
}

/// 跨平台共享的主菜单项描述：macOS 转为系统 `NSMenuItem`，Windows / Linux 转为窗口内浮层菜单项。
#[derive(Clone, Copy)]
pub(crate) enum DesktopEntry {
    Command(Action),
    Group(&'static str, &'static [Action]),
    Link(&'static str, &'static str),
    ToggleFullscreen,
    Divider,
}

impl From<Action> for DesktopEntry {
    fn from(action: Action) -> Self {
        Self::Command(action)
    }
}

/// 返回命令在主菜单中的显示标题（去掉命令面板的分类前缀）。
pub(crate) fn action_title(action: Action) -> &'static str {
    use Action::*;
    match action {
        OpenFile => t!("menu-open-file"),
        ShowCommands => t!("menu-command-palette"),
        Settings => t!("menu-settings"),
        Quit => t!("menu-quit"),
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

pub(crate) fn file_entries(include_close_window: bool) -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::{Divider, Group};

    let mut items = vec![
        NewFile.into(),
        NewWindow.into(),
        OpenFile.into(),
        OpenFolder.into(),
        AddFolder.into(),
        OpenRecent.into(),
        ClearRecent.into(),
        QuickOpen.into(),
        Divider,
        Save.into(),
        SaveAs.into(),
        LocalHistory.into(),
        ReopenWithEncoding.into(),
        SaveWithEncoding.into(),
        ReloadAll.into(),
        #[cfg(feature = "experimental-modules")]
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
            #[cfg(feature = "experimental-modules")]
            &[
                ExportPdf,
                ExportHtml,
                ExportImage,
                ExportMarkdown,
                ExportDocx,
            ],
            #[cfg(not(feature = "experimental-modules"))]
            &[ExportPdf, ExportHtml, ExportImage, ExportMarkdown],
        ),
        Divider,
        CleanUnusedImages.into(),
        CloseTab.into(),
        ReopenClosed.into(),
        CloseFolder.into(),
    ];
    if include_close_window {
        items.push(CloseWindow.into());
    }
    items.extend([
        Divider,
        RevealActiveFile.into(),
        CopyActivePath.into(),
        CopyRelativePath.into(),
        CopyReference.into(),
        OpenInTerminal.into(),
    ]);
    items
}

pub(crate) fn edit_entries() -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::Divider;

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
        MarkdownCopyPlain.into(),
        MarkdownCopyHtml.into(),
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
        #[cfg(feature = "experimental-modules")]
        Divider,
        #[cfg(feature = "experimental-modules")]
        DesktopEntry::Group(
            t!("menu-attribution-group"),
            &[
                PasteAsAi,
                PasteEditsFromAi,
                MarkSelectionAsAi,
                ClearSelectionAttribution,
            ],
        ),
    ]
}

pub(crate) fn paragraph_entries() -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::Divider;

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
    ]
}

pub(crate) fn format_entries() -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::Divider;

    vec![
        MarkdownBold.into(),
        MarkdownItalic.into(),
        MarkdownCode.into(),
        MarkdownStrikethrough.into(),
        MarkdownHighlight.into(),
        Divider,
        MarkdownLink.into(),
        MarkdownImage.into(),
    ]
}

pub(crate) fn view_entries(include_window_items: bool) -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::{Divider, Group, ToggleFullscreen};

    let mut items = vec![
        MarkdownSourceMode.into(),
        ToggleReadOnly.into(),
        MarkdownFocusMode.into(),
        MarkdownTypewriterMode.into(),
        Divider,
        ToggleSidebar.into(),
        ShowFiles.into(),
        ShowOutline.into(),
        ToggleStatusBar.into(),
        #[cfg(feature = "experimental-modules")]
        ToggleTerminalPanel.into(),
        #[cfg(feature = "experimental-modules")]
        EnableTerminal.into(),
        Divider,
        ToggleLineNumbers.into(),
        ToggleWordWrap.into(),
        ToggleStickyScroll.into(),
        ToggleMinimap.into(),
        ToggleDiffLayout.into(),
        #[cfg(feature = "experimental-modules")]
        ToggleAttribution.into(),
        Divider,
        Group(t!("menu-theme-group"), &[ThemeAuto, ThemeLight, ThemeDark]),
        ZoomIn.into(),
        ZoomOut.into(),
        ResetZoom.into(),
        Divider,
        AlwaysOnTop.into(),
    ];
    if include_window_items {
        items.push(Divider);
        items.push(ToggleFullscreen);
        items.push(Group(t!("menu-tabs-and-splits"), window_tab_actions()));
    } else {
        items.push(Divider);
        items.push(ShowCommands.into());
    }
    items
}

pub(crate) fn window_tab_actions() -> &'static [Action] {
    use Action::*;
    &[
        PreviousTab,
        NextTab,
        MoveTabToWindow,
        SplitRight,
        SplitDown,
        MoveToSplitRight,
        MoveToSplitDown,
        PreviousPane,
        NextPane,
        Unsplit,
    ]
}

pub(crate) fn help_entries() -> Vec<DesktopEntry> {
    use Action::ReleaseNotes;
    use DesktopEntry::{Divider, Link};

    vec![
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
    ]
}
