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
#[derive(Clone)]
pub(crate) enum DesktopEntry {
    Command(Action),
    Group(&'static str, &'static [Action]),
    Submenu(&'static str, Vec<DesktopEntry>),
    Planned(&'static str),
    Link(&'static str, &'static str),
    ToggleFullscreen,
    Divider,
}

impl From<Action> for DesktopEntry {
    fn from(action: Action) -> Self {
        Self::Command(action)
    }
}

/// Format a planned menu item label with the deferred-implementation suffix.
pub(crate) fn planned_title(label: &str) -> String {
    t!("menu-planned-item", label = label)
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
        ToggleDocumentInfo => t!("menu-doc-info"),
        ToggleStatusBar => t!("menu-status-bar"),
        ToggleLineNumbers => t!("settings-line-numbers"),
        ToggleStickyScroll => t!("settings-sticky-scroll"),
        ToggleWordWrap => t!("settings-word-wrap"),
        ToggleMinimap => t!("settings-minimap"),
        ToggleTerminalPanel => t!("settings-terminal-module"),
        MarkdownFocusMode => t!("settings-markdown-focus"),
        MarkdownTypewriterMode => t!("settings-markdown-typewriter"),
        MarkdownToggleTask => t!("menu-toggle-task"),
        MarkdownPreserveLineBreaks => t!("settings-markdown-preserve-line-breaks"),
        DeleteFile => t!("menu-move-to-trash"),
        AlwaysOnTop => t!("menu-always-on-top"),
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
    use DesktopEntry::{Divider, Planned, Submenu};

    let mut export_items = vec![
        ExportPdf.into(),
        ExportHtml.into(),
        ExportImage.into(),
        ExportMarkdown.into(),
    ];
    #[cfg(feature = "experimental-modules")]
    export_items.push(ExportDocx.into());
    export_items.extend([
        Divider,
        Planned(t!("menu-export-last")),
        Planned(t!("menu-export-settings")),
    ]);

    let mut items = vec![
        NewFile.into(),
        NewWindow.into(),
        Planned(t!("menu-new-from-template")),
        Divider,
        OpenFile.into(),
        OpenFolder.into(),
        AddFolder.into(),
        QuickOpen.into(),
        Submenu(
            t!("menu-recent-group"),
            vec![
                OpenRecent.into(),
                ReopenClosed.into(),
                Divider,
                ClearRecent.into(),
            ],
        ),
        Divider,
        Save.into(),
        Planned(t!("menu-duplicate")),
        SaveAs.into(),
        SaveAll.into(),
        LocalHistory.into(),
        ReloadAll.into(),
        Submenu(
            t!("menu-encoding-group"),
            vec![ReopenWithEncoding.into(), SaveWithEncoding.into()],
        ),
        Divider,
        RenameFile.into(),
        Planned(t!("menu-move-to")),
        DeleteFile.into(),
        Divider,
        #[cfg(feature = "experimental-modules")]
        DesktopEntry::Group(
            t!("menu-import-group"),
            &[
                ImportAuto,
                ImportNotion,
                ImportFeishu,
                ImportDocx,
                ImportMarkdownFolder,
            ],
        ),
        Submenu(t!("menu-export-group"), export_items),
        Submenu(
            t!("menu-file-location-group"),
            vec![
                RevealActiveFile.into(),
                CopyActivePath.into(),
                CopyRelativePath.into(),
                CopyReference.into(),
                Divider,
                OpenInTerminal.into(),
            ],
        ),
        Divider,
        Planned(t!("menu-page-setup")),
        Planned(t!("menu-print")),
        Divider,
        CloseTab.into(),
        CloseFolder.into(),
    ];
    if include_close_window {
        items.push(CloseWindow.into());
    }
    items
}

pub(crate) fn edit_entries() -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::{Divider, Planned, Submenu};

    vec![
        Undo.into(),
        Redo.into(),
        Divider,
        Cut.into(),
        Copy.into(),
        Paste.into(),
        Submenu(
            t!("menu-copy-as-group"),
            vec![
                MarkdownCopy.into(),
                MarkdownCopyPlain.into(),
                MarkdownCopyHtml.into(),
                MarkdownCopyRich.into(),
            ],
        ),
        Submenu(t!("menu-paste-from-group"), vec![MarkdownPastePlain.into()]),
        SelectAll.into(),
        Divider,
        Submenu(
            t!("menu-find-and-jump-group"),
            vec![
                Find.into(),
                Replace.into(),
                FindNext.into(),
                FindPrevious.into(),
                Divider,
                FindInFiles.into(),
                ReplaceInFiles.into(),
                Divider,
                GoToLine.into(),
                GoToSymbol.into(),
            ],
        ),
        Submenu(
            t!("menu-line-ops-group"),
            vec![
                MoveLinesUp.into(),
                MoveLinesDown.into(),
                Divider,
                IndentLines.into(),
                OutdentLines.into(),
                ToggleComment.into(),
                Divider,
                Planned(t!("menu-new-note-from-selection")),
            ],
        ),
        Divider,
        Submenu(
            t!("menu-transform-text-group"),
            vec![
                TransformToUppercase.into(),
                TransformToLowercase.into(),
                TransformToTitlecase.into(),
                Divider,
                SortLinesAscending.into(),
                SortLinesDescending.into(),
                TrimTrailingWhitespace.into(),
                Divider,
                Planned(t!("menu-auto-space-cjk")),
                Planned(t!("menu-width-convert")),
            ],
        ),
        Submenu(
            t!("menu-smart-punctuation-group"),
            vec![
                Planned(t!("menu-smart-quotes")),
                Planned(t!("menu-smart-dashes")),
                Planned(t!("menu-text-replacements")),
            ],
        ),
        Submenu(
            t!("menu-auto-typography-group"),
            vec![
                Planned(t!("menu-auto-pair-brackets")),
                Planned(t!("menu-auto-pair-cjk-quotes")),
                Planned(t!("menu-auto-space-cjk-typing")),
                Planned(t!("menu-cjk-markdown-shortcuts")),
            ],
        ),
        Submenu(
            t!("menu-line-ending-group"),
            vec![
                ChangeEndOfLine.into(),
                MarkdownPreserveLineBreaks.into(),
                Divider,
                Planned(t!("menu-ensure-final-newline")),
            ],
        ),
        Submenu(
            t!("menu-spell-check-group"),
            vec![
                Planned(t!("menu-check-spelling-now")),
                Planned(t!("menu-check-spelling-while-typing")),
                Planned(t!("menu-auto-correct-spelling")),
            ],
        ),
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

pub(crate) fn format_entries() -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::{Divider, Planned, Submenu};

    vec![
        Submenu(
            t!("menu-heading-group"),
            vec![
                MarkdownParagraph.into(),
                Divider,
                MarkdownHeading1.into(),
                MarkdownHeading2.into(),
                MarkdownHeading3.into(),
                MarkdownHeading4.into(),
                MarkdownHeading5.into(),
                MarkdownHeading6.into(),
                Divider,
                Planned(t!("menu-promote-heading")),
                Planned(t!("menu-demote-heading")),
            ],
        ),
        Divider,
        MarkdownBold.into(),
        MarkdownItalic.into(),
        Planned(t!("menu-underline")),
        MarkdownStrikethrough.into(),
        MarkdownHighlight.into(),
        Divider,
        Submenu(
            t!("menu-code-and-math-group"),
            vec![
                MarkdownCode.into(),
                MarkdownCodeBlock.into(),
                Divider,
                Planned(t!("menu-inline-math")),
                MarkdownMathBlock.into(),
                Divider,
                Planned(t!("menu-yaml-front-matter")),
            ],
        ),
        Submenu(
            t!("menu-list-and-task-group"),
            vec![
                MarkdownBulletList.into(),
                MarkdownOrderedList.into(),
                Planned(t!("menu-task-list")),
                Divider,
                MarkdownToggleTask.into(),
                Divider,
                IndentLines.into(),
                OutdentLines.into(),
            ],
        ),
        MarkdownQuote.into(),
        Submenu(
            t!("menu-callout-group"),
            vec![
                Planned(t!("menu-callout-note")),
                Planned(t!("menu-callout-tip")),
                Planned(t!("menu-callout-important")),
                Planned(t!("menu-callout-warning")),
                Planned(t!("menu-callout-caution")),
            ],
        ),
        Submenu(
            t!("menu-table"),
            vec![
                MarkdownTable.into(),
                Divider,
                Planned(t!("menu-table-insert-row-above")),
                Planned(t!("menu-table-insert-row-below")),
                Planned(t!("menu-table-insert-column-left")),
                Planned(t!("menu-table-insert-column-right")),
                Divider,
                Planned(t!("preview-table-delete-row")),
                Planned(t!("preview-table-delete-column")),
                Planned(t!("preview-table-delete")),
            ],
        ),
        Divider,
        Submenu(
            t!("menu-link-group"),
            vec![
                MarkdownLink.into(),
                Divider,
                Planned(t!("menu-open-link")),
                Planned(t!("menu-copy-link-address")),
            ],
        ),
        Submenu(
            t!("menu-image-group"),
            vec![
                MarkdownImage.into(),
                Divider,
                CleanUnusedImages.into(),
                Divider,
                Planned(t!("menu-image-global-settings")),
            ],
        ),
        Submenu(
            t!("menu-insert-group"),
            vec![
                Planned(t!("menu-insert-paragraph-above")),
                Planned(t!("menu-insert-paragraph-below")),
                Divider,
                Planned(t!("menu-horizontal-rule")),
                Planned(t!("menu-footnote")),
                Planned(t!("menu-toc")),
                Planned(t!("menu-current-date")),
            ],
        ),
        Submenu(
            t!("menu-fold-group"),
            vec![ToggleFold.into(), Divider, FoldAll.into(), UnfoldAll.into()],
        ),
        Divider,
        Planned(t!("menu-clear-formatting")),
    ]
}

pub(crate) fn view_entries(include_window_items: bool) -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::{Divider, Group, Planned, Submenu, ToggleFullscreen};

    let editor_options = vec![
        ToggleLineNumbers.into(),
        ToggleWordWrap.into(),
        ToggleStickyScroll.into(),
        ToggleMinimap.into(),
        ToggleDiffLayout.into(),
        #[cfg(feature = "experimental-modules")]
        Divider,
        #[cfg(feature = "experimental-modules")]
        ToggleTerminalPanel.into(),
        #[cfg(feature = "experimental-modules")]
        EnableTerminal.into(),
        #[cfg(feature = "experimental-modules")]
        ToggleAttribution.into(),
    ];

    let mut items = vec![
        Submenu(
            t!("menu-theme-group"),
            vec![
                ThemeAuto.into(),
                ThemeLight.into(),
                ThemeDark.into(),
                Divider,
                Planned(t!("menu-switch-installed-theme")),
            ],
        ),
        Divider,
        MarkdownSourceMode.into(),
        ToggleReadOnly.into(),
        Submenu(
            t!("menu-focus-mode-group"),
            vec![
                MarkdownFocusMode.into(),
                Divider,
                Planned(t!("menu-focus-paragraph")),
                Planned(t!("menu-focus-sentence")),
            ],
        ),
        MarkdownTypewriterMode.into(),
        Divider,
        ToggleSidebar.into(),
        ToggleDocumentInfo.into(),
        ShowFiles.into(),
        ShowOutline.into(),
        ToggleStatusBar.into(),
        Divider,
        GoBack.into(),
        GoForward.into(),
        Divider,
        Submenu(t!("menu-editor-options-group"), editor_options),
        Divider,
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
    use DesktopEntry::{Divider, Link, Planned};

    vec![
        Link(
            t!("menu-quick-start"),
            concat!(env!("CARGO_PKG_REPOSITORY"), "#get-started"),
        ),
        Planned(t!("menu-markdown-reference")),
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
