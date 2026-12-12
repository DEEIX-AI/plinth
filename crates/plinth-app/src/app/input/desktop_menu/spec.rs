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
    Group(&'static str, Option<MenuAnchorIcon>, &'static [Action]),
    Submenu(&'static str, Option<MenuAnchorIcon>, Vec<DesktopEntry>),
    Planned(&'static str, Option<MenuAnchorIcon>),
    Link(&'static str, &'static str),
    ToggleFullscreen,
    Divider,
}

#[cfg(test)]
impl DesktopEntry {
    /// Returns the typed anchor icon for this desktop menu entry without runtime title lookups.
    pub(crate) fn anchor_icon(&self) -> Option<MenuAnchorIcon> {
        match self {
            Self::Command(action) => action_icon(*action),
            Self::Group(_, icon, _) | Self::Submenu(_, icon, _) | Self::Planned(_, icon) => *icon,
            Self::Link(..) | Self::ToggleFullscreen | Self::Divider => None,
        }
    }
}

/// Restrained semantic anchor icons shared across desktop menu renderers.
///
/// Only high-frequency anchor items (~25-35% of top-level commands plus concrete formatting shapes)
/// map to an icon; abstract commands stay text-only so anchors remain scannable and unambiguous.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MenuAnchorIcon {
    Settings,
    NewFile,
    OpenFolder,
    Save,
    Trash,
    Export,
    Print,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Search,
    Heading,
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Highlight,
    Code,
    List,
    Quote,
    Table,
    Link,
    Image,
    ClearFormatting,
    Theme,
    Sidebar,
    Info,
    Back,
    Forward,
    ZoomIn,
    ZoomOut,
    CommandPalette,
    NewFolder,
    Terminal,
    Bookmark,
    Close,
    SplitRight,
    SplitDown,
    SortAsc,
    SortDesc,
}

impl MenuAnchorIcon {
    #[cfg(test)]
    pub(crate) const ALL: &'static [Self] = &[
        Self::Settings,
        Self::NewFile,
        Self::OpenFolder,
        Self::Save,
        Self::Trash,
        Self::Export,
        Self::Print,
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::Search,
        Self::Heading,
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Strikethrough,
        Self::Highlight,
        Self::Code,
        Self::List,
        Self::Quote,
        Self::Table,
        Self::Link,
        Self::Image,
        Self::ClearFormatting,
        Self::Theme,
        Self::Sidebar,
        Self::Info,
        Self::Back,
        Self::Forward,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::CommandPalette,
        Self::NewFolder,
        Self::Terminal,
        Self::Bookmark,
        Self::Close,
        Self::SplitRight,
        Self::SplitDown,
        Self::SortAsc,
        Self::SortDesc,
    ];

    /// Native Apple SF Symbol name rendered on macOS top menu bar items.
    #[cfg(target_os = "macos")]
    pub(crate) const fn sf_symbol(self) -> &'static str {
        match self {
            Self::Settings => "gearshape",
            Self::NewFile => "plus",
            Self::OpenFolder => "folder",
            Self::Save => "square.and.arrow.down",
            Self::Trash => "trash",
            Self::Export => "square.and.arrow.up",
            Self::Print => "printer",
            Self::Undo => "arrow.uturn.backward",
            Self::Redo => "arrow.uturn.forward",
            Self::Cut => "scissors",
            Self::Copy => "doc.on.doc",
            Self::Paste => "doc.on.clipboard",
            Self::Search => "magnifyingglass",
            Self::Heading => "number",
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::Underline => "underline",
            Self::Strikethrough => "strikethrough",
            Self::Highlight => "highlighter",
            Self::Code => "chevron.left.forwardslash.chevron.right",
            Self::List => "list.bullet",
            Self::Quote => "text.quote",
            Self::Table => "tablecells",
            Self::Link => "link",
            Self::Image => "photo",
            Self::ClearFormatting => "eraser",
            Self::Theme => "circle.lefthalf.filled",
            Self::Sidebar => "sidebar.left",
            Self::Info => "info.circle",
            Self::Back => "chevron.left",
            Self::Forward => "chevron.right",
            Self::ZoomIn => "plus.magnifyingglass",
            Self::ZoomOut => "minus.magnifyingglass",
            Self::CommandPalette => "command",
            Self::NewFolder => "folder.badge.plus",
            Self::Terminal => "terminal",
            Self::Bookmark => "bookmark",
            Self::Close => "xmark",
            Self::SplitRight => "rectangle.split.2x1",
            Self::SplitDown => "rectangle.split.1x2",
            Self::SortAsc => "arrow.up",
            Self::SortDesc => "arrow.down",
        }
    }

    /// Matching bundled Lucide SVG icon for non-macOS menu renderers and unit tests.
    pub(crate) const fn lucide_icon(self) -> crate::icons::LucideIcon {
        use crate::icons::LucideIcon;
        match self {
            Self::Settings => LucideIcon::Settings,
            Self::NewFile => LucideIcon::Plus,
            Self::OpenFolder => LucideIcon::Folder,
            Self::Save => LucideIcon::Download,
            Self::Trash => LucideIcon::Trash2,
            Self::Export => LucideIcon::Upload,
            Self::Print => LucideIcon::Printer,
            Self::Undo => LucideIcon::Undo2,
            Self::Redo => LucideIcon::Redo2,
            Self::Cut => LucideIcon::Scissors,
            Self::Copy => LucideIcon::Copy,
            Self::Paste => LucideIcon::Clipboard,
            Self::Search => LucideIcon::Search,
            Self::Heading => LucideIcon::Hash,
            Self::Bold => LucideIcon::Bold,
            Self::Italic => LucideIcon::Italic,
            Self::Underline => LucideIcon::Underline,
            Self::Strikethrough => LucideIcon::Strikethrough,
            Self::Highlight => LucideIcon::Highlighter,
            Self::Code => LucideIcon::CodeXml,
            Self::List => LucideIcon::List,
            Self::Quote => LucideIcon::Quote,
            Self::Table => LucideIcon::Table,
            Self::Link => LucideIcon::Link,
            Self::Image => LucideIcon::Image,
            Self::ClearFormatting => LucideIcon::Eraser,
            Self::Theme => LucideIcon::Contrast,
            Self::Sidebar => LucideIcon::PanelLeft,
            Self::Info => LucideIcon::Info,
            Self::Back => LucideIcon::ArrowLeft,
            Self::Forward => LucideIcon::ArrowRight,
            Self::ZoomIn => LucideIcon::ZoomIn,
            Self::ZoomOut => LucideIcon::ZoomOut,
            Self::CommandPalette => LucideIcon::Command,
            Self::NewFolder => LucideIcon::FolderPlus,
            Self::Terminal => LucideIcon::Terminal,
            Self::Bookmark => LucideIcon::Bookmark,
            Self::Close => LucideIcon::X,
            Self::SplitRight => LucideIcon::Columns2,
            Self::SplitDown => LucideIcon::Rows2,
            Self::SortAsc => LucideIcon::ArrowUp,
            Self::SortDesc => LucideIcon::ArrowDown,
        }
    }
}

/// Optional restrained anchor icon for a top-level desktop menu command.
pub(crate) fn action_icon(action: Action) -> Option<MenuAnchorIcon> {
    use Action::*;
    match action {
        Settings => Some(MenuAnchorIcon::Settings),
        NewFile => Some(MenuAnchorIcon::NewFile),
        OpenFolder => Some(MenuAnchorIcon::OpenFolder),
        Save => Some(MenuAnchorIcon::Save),
        DeleteFile => Some(MenuAnchorIcon::Trash),
        Undo => Some(MenuAnchorIcon::Undo),
        Redo => Some(MenuAnchorIcon::Redo),
        Cut => Some(MenuAnchorIcon::Cut),
        Copy => Some(MenuAnchorIcon::Copy),
        Paste => Some(MenuAnchorIcon::Paste),
        MarkdownBold => Some(MenuAnchorIcon::Bold),
        MarkdownItalic => Some(MenuAnchorIcon::Italic),
        MarkdownStrikethrough => Some(MenuAnchorIcon::Strikethrough),
        MarkdownHighlight => Some(MenuAnchorIcon::Highlight),
        MarkdownQuote => Some(MenuAnchorIcon::Quote),
        ToggleSidebar => Some(MenuAnchorIcon::Sidebar),
        ToggleDocumentInfo => Some(MenuAnchorIcon::Info),
        GoBack => Some(MenuAnchorIcon::Back),
        GoForward => Some(MenuAnchorIcon::Forward),
        ZoomIn => Some(MenuAnchorIcon::ZoomIn),
        ZoomOut => Some(MenuAnchorIcon::ZoomOut),
        ShowCommands => Some(MenuAnchorIcon::CommandPalette),
        _ => None,
    }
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
        ToggleWordWrap => t!("settings-word-wrap"),
        ToggleTerminalPanel => t!("settings-terminal-module"),
        MarkdownFocusMode => t!("settings-markdown-focus"),
        MarkdownTypewriterMode => t!("settings-markdown-typewriter"),
        MarkdownToggleTask => t!("menu-toggle-task"),
        MarkdownPreserveLineBreaks => t!("settings-markdown-preserve-line-breaks"),
        FormatCjkSpacing => t!("menu-auto-space-cjk"),
        DeleteFile => t!("menu-move-to-trash"),
        AlwaysOnTop => t!("menu-always-on-top"),
        ToggleReadOnly => t!("menu-read-only"),
        MarkdownSourceMode => t!("menu-source-mode"),
        ToggleHideMarkdownSyntax => t!("menu-hide-markdown-syntax"),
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
        Planned(t!("menu-export-last"), None),
        Planned(t!("menu-export-settings"), None),
    ]);

    let mut items = vec![
        NewFile.into(),
        NewWindow.into(),
        Planned(t!("menu-new-from-template"), None),
        Divider,
        OpenFile.into(),
        OpenFolder.into(),
        AddFolder.into(),
        QuickOpen.into(),
        Submenu(
            t!("menu-recent-group"),
            None,
            vec![
                OpenRecent.into(),
                ReopenClosed.into(),
                Divider,
                ClearRecent.into(),
            ],
        ),
        Divider,
        Save.into(),
        Planned(t!("menu-duplicate"), None),
        SaveAs.into(),
        SaveAll.into(),
        LocalHistory.into(),
        ReloadAll.into(),
        Submenu(
            t!("menu-encoding-group"),
            None,
            vec![ReopenWithEncoding.into(), SaveWithEncoding.into()],
        ),
        Divider,
        RenameFile.into(),
        Planned(t!("menu-move-to"), None),
        DeleteFile.into(),
        Divider,
        #[cfg(feature = "experimental-modules")]
        DesktopEntry::Group(
            t!("menu-import-group"),
            None,
            &[
                ImportAuto,
                ImportNotion,
                ImportFeishu,
                ImportDocx,
                ImportMarkdownFolder,
            ],
        ),
        Submenu(
            t!("menu-export-group"),
            Some(MenuAnchorIcon::Export),
            export_items,
        ),
        Submenu(
            t!("menu-file-location-group"),
            None,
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
        Planned(t!("menu-page-setup"), None),
        Planned(t!("menu-print"), Some(MenuAnchorIcon::Print)),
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
            None,
            vec![
                MarkdownCopy.into(),
                MarkdownCopyPlain.into(),
                MarkdownCopyHtml.into(),
                MarkdownCopyRich.into(),
            ],
        ),
        Submenu(
            t!("menu-paste-from-group"),
            None,
            vec![MarkdownPastePlain.into()],
        ),
        SelectAll.into(),
        Divider,
        Submenu(
            t!("menu-find-and-jump-group"),
            Some(MenuAnchorIcon::Search),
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
            None,
            vec![
                MoveLinesUp.into(),
                MoveLinesDown.into(),
                Divider,
                IndentLines.into(),
                OutdentLines.into(),
                ToggleComment.into(),
                Divider,
                Planned(t!("menu-new-note-from-selection"), None),
            ],
        ),
        Divider,
        Submenu(
            t!("menu-transform-text-group"),
            None,
            vec![
                TransformToUppercase.into(),
                TransformToLowercase.into(),
                TransformToTitlecase.into(),
                Divider,
                SortLinesAscending.into(),
                SortLinesDescending.into(),
                TrimTrailingWhitespace.into(),
                Divider,
                FormatCjkSpacing.into(),
                Planned(t!("menu-width-convert"), None),
            ],
        ),
        Submenu(
            t!("menu-smart-punctuation-group"),
            None,
            vec![
                Planned(t!("menu-smart-quotes"), None),
                Planned(t!("menu-smart-dashes"), None),
                Planned(t!("menu-text-replacements"), None),
            ],
        ),
        Submenu(
            t!("menu-auto-typography-group"),
            None,
            vec![
                Planned(t!("menu-auto-pair-brackets"), None),
                Planned(t!("menu-auto-pair-cjk-quotes"), None),
                Planned(t!("menu-auto-space-cjk-typing"), None),
                Planned(t!("menu-cjk-markdown-shortcuts"), None),
            ],
        ),
        Submenu(
            t!("menu-line-ending-group"),
            None,
            vec![
                ChangeEndOfLine.into(),
                MarkdownPreserveLineBreaks.into(),
                Divider,
                Planned(t!("menu-ensure-final-newline"), None),
            ],
        ),
        Submenu(
            t!("menu-spell-check-group"),
            None,
            vec![
                Planned(t!("menu-check-spelling-now"), None),
                Planned(t!("menu-check-spelling-while-typing"), None),
                Planned(t!("menu-auto-correct-spelling"), None),
            ],
        ),
        Divider,
        DesktopEntry::Group(
            t!("menu-attribution-group"),
            None,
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
            Some(MenuAnchorIcon::Heading),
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
                Planned(t!("menu-promote-heading"), None),
                Planned(t!("menu-demote-heading"), None),
            ],
        ),
        Divider,
        MarkdownBold.into(),
        MarkdownItalic.into(),
        Planned(t!("menu-underline"), Some(MenuAnchorIcon::Underline)),
        MarkdownStrikethrough.into(),
        MarkdownHighlight.into(),
        Divider,
        Submenu(
            t!("menu-code-and-math-group"),
            Some(MenuAnchorIcon::Code),
            vec![
                MarkdownCode.into(),
                MarkdownCodeBlock.into(),
                Divider,
                Planned(t!("menu-inline-math"), None),
                MarkdownMathBlock.into(),
                Divider,
                Planned(t!("menu-yaml-front-matter"), None),
            ],
        ),
        Submenu(
            t!("menu-list-and-task-group"),
            Some(MenuAnchorIcon::List),
            vec![
                MarkdownBulletList.into(),
                MarkdownOrderedList.into(),
                Planned(t!("menu-task-list"), None),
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
            None,
            vec![
                Planned(t!("menu-callout-note"), None),
                Planned(t!("menu-callout-tip"), None),
                Planned(t!("menu-callout-important"), None),
                Planned(t!("menu-callout-warning"), None),
                Planned(t!("menu-callout-caution"), None),
            ],
        ),
        Submenu(
            t!("menu-table"),
            Some(MenuAnchorIcon::Table),
            vec![
                MarkdownTable.into(),
                Divider,
                Planned(t!("menu-table-insert-row-above"), None),
                Planned(t!("menu-table-insert-row-below"), None),
                Planned(t!("menu-table-insert-column-left"), None),
                Planned(t!("menu-table-insert-column-right"), None),
                Divider,
                Planned(t!("preview-table-delete-row"), None),
                Planned(t!("preview-table-delete-column"), None),
                Planned(t!("preview-table-delete"), None),
            ],
        ),
        Divider,
        Submenu(
            t!("menu-link-group"),
            Some(MenuAnchorIcon::Link),
            vec![
                MarkdownLink.into(),
                Divider,
                Planned(t!("menu-open-link"), None),
                Planned(t!("menu-copy-link-address"), None),
            ],
        ),
        Submenu(
            t!("menu-image-group"),
            Some(MenuAnchorIcon::Image),
            vec![
                MarkdownImage.into(),
                Divider,
                CleanUnusedImages.into(),
                Divider,
                Planned(t!("menu-image-global-settings"), None),
            ],
        ),
        Submenu(
            t!("menu-insert-group"),
            None,
            vec![
                Planned(t!("menu-insert-paragraph-above"), None),
                Planned(t!("menu-insert-paragraph-below"), None),
                Divider,
                Planned(t!("menu-horizontal-rule"), None),
                Planned(t!("menu-footnote"), None),
                Planned(t!("menu-toc"), None),
                Planned(t!("menu-current-date"), None),
            ],
        ),
        Submenu(
            t!("menu-fold-group"),
            None,
            vec![ToggleFold.into(), Divider, FoldAll.into(), UnfoldAll.into()],
        ),
        Divider,
        Planned(
            t!("menu-clear-formatting"),
            Some(MenuAnchorIcon::ClearFormatting),
        ),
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
        Divider,
        #[cfg(not(target_arch = "wasm32"))]
        ToggleTerminalPanel.into(),
        #[cfg(not(target_arch = "wasm32"))]
        EnableTerminal.into(),
        ToggleAttribution.into(),
    ];

    let mut items = vec![
        Submenu(
            t!("menu-theme-group"),
            Some(MenuAnchorIcon::Theme),
            vec![
                ThemeAuto.into(),
                ThemeLight.into(),
                ThemeDark.into(),
                Divider,
                Planned(t!("menu-switch-installed-theme"), None),
            ],
        ),
        Divider,
        MarkdownSourceMode.into(),
        ToggleHideMarkdownSyntax.into(),
        ToggleReadOnly.into(),
        Submenu(
            t!("menu-focus-mode-group"),
            None,
            vec![
                MarkdownFocusMode.into(),
                Divider,
                Planned(t!("menu-focus-paragraph"), None),
                Planned(t!("menu-focus-sentence"), None),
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
        Submenu(t!("menu-editor-options-group"), None, editor_options),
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
        items.push(Group(
            t!("menu-tabs-and-splits"),
            None,
            window_tab_actions(),
        ));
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
        Planned(t!("menu-markdown-reference"), None),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn top_level_icon_counts(entries: &[DesktopEntry]) -> (usize, usize) {
        let mut total = 0;
        let mut anchored = 0;
        for entry in entries {
            if matches!(entry, DesktopEntry::Divider) {
                continue;
            }
            total += 1;
            if entry.anchor_icon().is_some() {
                anchored += 1;
            }
        }
        (anchored, total)
    }

    #[test]
    fn menu_anchor_icons_have_unique_symbols_and_restrained_coverage() {
        #[cfg(target_os = "macos")]
        {
            let mut seen = std::collections::BTreeSet::new();
            for &icon in MenuAnchorIcon::ALL {
                assert!(
                    seen.insert(icon.sf_symbol()),
                    "duplicate SF symbol {} on {icon:?}",
                    icon.sf_symbol()
                );
            }
        }

        for abstract_action in [
            Action::SelectAll,
            Action::SaveAll,
            Action::LocalHistory,
            Action::ToggleReadOnly,
            Action::AlwaysOnTop,
        ] {
            assert_eq!(
                action_icon(abstract_action),
                None,
                "abstract action {abstract_action:?} should stay text-only"
            );
        }

        for entries in [file_entries(true), edit_entries(), view_entries(true)] {
            let (anchored, total) = top_level_icon_counts(&entries);
            assert!(
                anchored >= 5 && anchored * 2 <= total,
                "expected restrained anchor ratio in top-level menu, got {anchored}/{total}"
            );
        }
        assert_eq!(
            MenuAnchorIcon::Settings.lucide_icon(),
            crate::icons::LucideIcon::Settings
        );
        for &icon in MenuAnchorIcon::ALL {
            let _ = icon.lucide_icon();
        }
    }
}
