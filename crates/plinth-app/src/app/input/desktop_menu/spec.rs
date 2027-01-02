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
    Group(
        fn() -> &'static str,
        Option<MenuAnchorIcon>,
        &'static [Action],
    ),
    Submenu(
        fn() -> &'static str,
        Option<MenuAnchorIcon>,
        Vec<DesktopEntry>,
    ),
    Link(fn() -> &'static str, fn() -> &'static str),
    ToggleFullscreen,
    Divider,
}

/// Restrained semantic anchor icons shared across desktop menu renderers.
///
/// Only high-frequency anchor items (~25-35% of top-level commands plus concrete formatting shapes)
/// map to an icon; abstract commands stay text-only so anchors remain scannable and unambiguous.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MenuAnchorIcon {
    Settings,
    NewFile,
    NewWorkspace,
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
    Pin,
    Outline,
    History,
    Rename,
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; not called on wasm32")
    )]
    Download,
}

impl MenuAnchorIcon {
    /// Native Apple SF Symbol name rendered on macOS top menu bar items.
    #[cfg(target_os = "macos")]
    pub(crate) const fn sf_symbol(self) -> &'static str {
        match self {
            Self::Settings => "gearshape",
            Self::NewFile => "doc.badge.plus",
            Self::NewWorkspace => "square.grid.2x2",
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
            Self::Pin => "pin",
            Self::Outline => "list.bullet.indent",
            Self::History => "clock.arrow.circlepath",
            Self::Rename => "pencil",
            Self::Download => "arrow.down.circle",
        }
    }

    /// Matching UI icon for non-macOS menu renderers and unit tests.
    pub(crate) const fn icon(self) -> crate::icons::UiIcon {
        use crate::icons::UiIcon;
        match self {
            Self::Settings => UiIcon::Settings,
            Self::NewFile => UiIcon::FilePlus,
            Self::NewWorkspace => UiIcon::WorkspacePlus,
            Self::OpenFolder => UiIcon::Folder,
            Self::Save => UiIcon::Save,
            Self::Trash => UiIcon::Trash2,
            Self::Export => UiIcon::ShareExport,
            Self::Print => UiIcon::Printer,
            Self::Undo => UiIcon::Undo2,
            Self::Redo => UiIcon::Redo2,
            Self::Cut => UiIcon::Scissors,
            Self::Copy => UiIcon::Copy,
            Self::Paste => UiIcon::Clipboard,
            Self::Search => UiIcon::Search,
            Self::Heading => UiIcon::Hash,
            Self::Bold => UiIcon::Bold,
            Self::Italic => UiIcon::Italic,
            Self::Underline => UiIcon::Underline,
            Self::Strikethrough => UiIcon::Strikethrough,
            Self::Highlight => UiIcon::Highlighter,
            Self::Code => UiIcon::CodeXml,
            Self::List => UiIcon::List,
            Self::Quote => UiIcon::Quote,
            Self::Table => UiIcon::Table,
            Self::Link => UiIcon::Link,
            Self::Image => UiIcon::Image,
            Self::ClearFormatting => UiIcon::Eraser,
            Self::Theme => UiIcon::Contrast,
            Self::Sidebar => UiIcon::PanelLeft,
            Self::Back => UiIcon::ArrowLeft,
            Self::Forward => UiIcon::ArrowRight,
            Self::ZoomIn => UiIcon::ZoomIn,
            Self::ZoomOut => UiIcon::ZoomOut,
            Self::CommandPalette => UiIcon::Command,
            Self::NewFolder => UiIcon::FolderPlus,
            Self::Terminal => UiIcon::SquareTerminal,
            Self::Bookmark => UiIcon::Bookmark,
            Self::Close => UiIcon::X,
            Self::SplitRight => UiIcon::Columns2,
            Self::SplitDown => UiIcon::Rows2,
            Self::SortAsc => UiIcon::ArrowUp,
            Self::SortDesc => UiIcon::ArrowDown,
            Self::Pin => UiIcon::Pin,
            Self::Outline => UiIcon::ListTree,
            Self::History => UiIcon::History,
            Self::Rename => UiIcon::Pencil,
            Self::Download => UiIcon::Download,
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
        MarkdownUnderline => Some(MenuAnchorIcon::Underline),
        MarkdownStrikethrough => Some(MenuAnchorIcon::Strikethrough),
        MarkdownHighlight => Some(MenuAnchorIcon::Highlight),
        MarkdownQuote => Some(MenuAnchorIcon::Quote),
        MarkdownClearFormatting => Some(MenuAnchorIcon::ClearFormatting),
        ToggleSidebar => Some(MenuAnchorIcon::Sidebar),
        GoBack => Some(MenuAnchorIcon::Back),
        GoForward => Some(MenuAnchorIcon::Forward),
        ZoomIn => Some(MenuAnchorIcon::ZoomIn),
        ZoomOut => Some(MenuAnchorIcon::ZoomOut),
        ShowCommands => Some(MenuAnchorIcon::CommandPalette),
        Print => Some(MenuAnchorIcon::Print),
        MarkdownSourceMode => Some(MenuAnchorIcon::Code),
        ShowOutline => Some(MenuAnchorIcon::Outline),
        LocalHistory => Some(MenuAnchorIcon::History),
        RenameFile => Some(MenuAnchorIcon::Rename),
        _ => None,
    }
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
        ToggleRightSidebar => t!("menu-right-sidebar"),
        ShowFiles => t!("menu-files-panel"),
        ShowOutline => t!("menu-outline"),
        ToggleStatusBar => t!("menu-status-bar"),
        ToggleLineNumbers => t!("settings-line-numbers"),
        ToggleWordWrap => t!("settings-word-wrap"),
        ToggleTerminalPanel => t!("settings-terminal-module"),
        MarkdownFocusMode => t!("settings-markdown-focus"),
        MarkdownTypewriterMode => t!("settings-markdown-typewriter"),
        MarkdownPreserveLineBreaks => t!("settings-markdown-preserve-line-breaks"),
        FormatCjkSpacing => t!("menu-auto-space-cjk"),
        // macOS 沿用原生菜单译名，其他平台使用区分 Recycle Bin 和 Trash 的系统用语。
        // 这里只显示菜单项。真正执行删除前的确认文案仍由应用提供。
        DeleteFile if cfg!(target_os = "macos") => t!("menu-move-to-trash"),
        DeleteFile => t!("common-trash-move"),
        AlwaysOnTop => t!("menu-always-on-top"),
        ToggleReadOnlyAll => t!("menu-read-only"),
        MarkdownSourceMode => t!("menu-source-mode"),
        MarkdownLivePreview => t!("menu-live-preview"),
        MarkdownSourceView => t!("menu-source-mode"),
        MarkdownSplitPreview => t!("menu-split-preview"),
        ToggleHideMarkdownSyntax => t!("menu-hide-markdown-syntax"),
        ToggleSmartQuotes => t!("menu-smart-quotes"),
        ToggleSmartDashes => t!("menu-smart-dashes"),
        ToggleTextReplacements => t!("menu-text-replacements"),
        ToggleAutoCorrectSpelling => t!("menu-auto-correct-spelling"),
        ReopenWithEncoding => t!("menu-reopen-with-encoding-ellipsis"),
        SaveWithEncoding => t!("menu-save-with-encoding-ellipsis"),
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
    use DesktopEntry::{Divider, Submenu};

    let mut export_items = vec![
        ExportPdf.into(),
        ExportHtml.into(),
        ExportImage.into(),
        ExportMarkdown.into(),
    ];
    #[cfg(feature = "experimental-modules")]
    export_items.extend([
        ExportDocx.into(),
        ExportEpub.into(),
        ExportLatex.into(),
        ExportRtf.into(),
    ]);
    export_items.extend([
        Divider,
        ExportLastSettings.into(),
        OpenExportSettings.into(),
    ]);

    let mut items = vec![
        NewFile.into(),
        NewFromTemplate.into(),
        NewWindow.into(),
        Divider,
        OpenFile.into(),
        OpenFolder.into(),
        AddFolder.into(),
        QuickOpen.into(),
        Submenu(
            || t!("menu-recent-group"),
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
        DuplicateFile.into(),
        SaveAs.into(),
        SaveAsTemplate.into(),
        SaveAll.into(),
        LocalHistory.into(),
        ReloadAll.into(),
        Submenu(
            || t!("menu-encoding-group"),
            None,
            vec![ReopenWithEncoding.into(), SaveWithEncoding.into()],
        ),
        Divider,
        RenameFile.into(),
        MoveFile.into(),
        DeleteFile.into(),
        Divider,
        #[cfg(not(target_arch = "wasm32"))]
        DesktopEntry::Group(
            || t!("menu-import-group"),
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
            || t!("menu-export-group"),
            Some(MenuAnchorIcon::Export),
            export_items,
        ),
        Submenu(
            || t!("menu-file-location-group"),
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
        PageSetup.into(),
        Print.into(),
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
    use DesktopEntry::{Divider, Submenu};

    vec![
        Undo.into(),
        Redo.into(),
        Divider,
        Cut.into(),
        Copy.into(),
        Paste.into(),
        MarkdownPastePlain.into(),
        Submenu(
            || t!("menu-copy-as-group"),
            None,
            vec![
                MarkdownCopy.into(),
                MarkdownCopyPlain.into(),
                MarkdownCopyHtml.into(),
                MarkdownCopyRich.into(),
            ],
        ),
        SelectAll.into(),
        Divider,
        Submenu(
            || t!("menu-find-and-jump-group"),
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
            || t!("menu-line-ops-group"),
            None,
            vec![
                MoveLinesUp.into(),
                MoveLinesDown.into(),
                Divider,
                IndentLines.into(),
                OutdentLines.into(),
                ToggleComment.into(),
                Divider,
                NewNoteFromSelection.into(),
            ],
        ),
        Submenu(
            || t!("menu-insert-template-date-group"),
            None,
            vec![
                InsertTemplate.into(),
                Divider,
                InsertCurrentDate.into(),
                InsertCurrentTime.into(),
            ],
        ),
        Divider,
        Submenu(
            || t!("menu-transform-text-group"),
            None,
            vec![
                TransformToUppercase.into(),
                TransformToLowercase.into(),
                TransformToTitlecase.into(),
                Divider,
                SortLinesAscending.into(),
                SortLinesDescending.into(),
                TrimTrailingWhitespace.into(),
                ChangeEndOfLine.into(),
                Divider,
                FormatCjkSpacing.into(),
                ConvertFullHalfWidth.into(),
            ],
        ),
        Submenu(
            || t!("menu-typing-preferences-group"),
            None,
            vec![
                ToggleSmartQuotes.into(),
                ToggleSmartDashes.into(),
                ToggleTextReplacements.into(),
                Divider,
                ToggleAutoPair.into(),
                ToggleAutoPairCjk.into(),
                ToggleAutoSpaceCjk.into(),
                ToggleCjkShortcuts.into(),
                Divider,
                MarkdownPreserveLineBreaks.into(),
                ToggleInsertFinalNewline.into(),
            ],
        ),
        Submenu(
            || t!("menu-spell-check-group"),
            None,
            vec![
                CheckSpellingNow.into(),
                Divider,
                ToggleSpellCheck.into(),
                ToggleAutoCorrectSpelling.into(),
            ],
        ),
    ]
}

pub(crate) fn format_entries() -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::{Divider, Submenu};

    vec![
        Submenu(
            || t!("menu-heading-group"),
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
                MarkdownPromoteHeading.into(),
                MarkdownDemoteHeading.into(),
            ],
        ),
        Divider,
        MarkdownBold.into(),
        MarkdownItalic.into(),
        MarkdownUnderline.into(),
        MarkdownStrikethrough.into(),
        MarkdownHighlight.into(),
        Divider,
        Submenu(
            || t!("menu-code-and-math-group"),
            Some(MenuAnchorIcon::Code),
            vec![
                MarkdownCode.into(),
                MarkdownCodeBlock.into(),
                Divider,
                MarkdownInlineMath.into(),
                MarkdownMathBlock.into(),
                Divider,
                MarkdownFrontMatter.into(),
            ],
        ),
        Submenu(
            || t!("menu-list-and-task-group"),
            Some(MenuAnchorIcon::List),
            vec![
                MarkdownBulletList.into(),
                MarkdownOrderedList.into(),
                MarkdownTaskList.into(),
                Divider,
                MarkdownToggleTask.into(),
                Divider,
                IndentLines.into(),
                OutdentLines.into(),
            ],
        ),
        MarkdownQuote.into(),
        Submenu(
            || t!("menu-callout-group"),
            None,
            vec![
                MarkdownCalloutNote.into(),
                MarkdownCalloutTip.into(),
                MarkdownCalloutImportant.into(),
                MarkdownCalloutWarning.into(),
                MarkdownCalloutCaution.into(),
            ],
        ),
        Submenu(
            || t!("menu-table"),
            Some(MenuAnchorIcon::Table),
            vec![
                MarkdownTable.into(),
                MarkdownTableFormat.into(),
                Divider,
                MarkdownTableInsertRowAbove.into(),
                MarkdownTableInsertRowBelow.into(),
                MarkdownTableInsertColLeft.into(),
                MarkdownTableInsertColRight.into(),
                Divider,
                MarkdownTableDeleteRow.into(),
                MarkdownTableDeleteCol.into(),
                MarkdownTableDelete.into(),
            ],
        ),
        Divider,
        Submenu(
            || t!("menu-link-group"),
            Some(MenuAnchorIcon::Link),
            vec![
                MarkdownLink.into(),
                Divider,
                MarkdownOpenLink.into(),
                MarkdownCopyLinkAddress.into(),
            ],
        ),
        Submenu(
            || t!("menu-image-group"),
            Some(MenuAnchorIcon::Image),
            vec![
                MarkdownImage.into(),
                UploadLocalImages.into(),
                ShowImageUploadResult.into(),
                Divider,
                OpenImageSettings.into(),
            ],
        ),
        Submenu(
            || t!("menu-insert-group"),
            None,
            vec![
                MarkdownInsertParagraphAbove.into(),
                MarkdownInsertParagraphBelow.into(),
                Divider,
                MarkdownHorizontalRule.into(),
                MarkdownFootnote.into(),
                MarkdownToc.into(),
            ],
        ),
        Submenu(
            || t!("menu-fold-group"),
            None,
            vec![ToggleFold.into(), Divider, FoldAll.into(), UnfoldAll.into()],
        ),
        Divider,
        MarkdownClearFormatting.into(),
    ]
}

pub(crate) fn view_entries(include_window_items: bool) -> Vec<DesktopEntry> {
    use Action::*;
    use DesktopEntry::{Divider, Group, Submenu, ToggleFullscreen};

    let editor_options = vec![
        ToggleLineNumbers.into(),
        ToggleWordWrap.into(),
        ToggleStickyScroll.into(),
        ToggleMinimap.into(),
        ToggleDiffLayout.into(),
    ];

    let mut items = vec![
        Submenu(
            || t!("menu-theme-group"),
            Some(MenuAnchorIcon::Theme),
            vec![
                ThemeAuto.into(),
                ThemeLight.into(),
                ThemeDark.into(),
                Divider,
                SwitchInstalledTheme.into(),
            ],
        ),
        Divider,
        Submenu(
            || t!("menu-edit-mode-group"),
            Some(MenuAnchorIcon::Code),
            vec![
                MarkdownLivePreview.into(),
                MarkdownSourceView.into(),
                MarkdownSplitPreview.into(),
            ],
        ),
        ToggleHideMarkdownSyntax.into(),
        ToggleReadOnlyAll.into(),
        Submenu(
            || t!("menu-focus-mode-group"),
            None,
            vec![
                MarkdownFocusMode.into(),
                Divider,
                MarkdownFocusParagraph.into(),
                MarkdownFocusSentence.into(),
            ],
        ),
        MarkdownTypewriterMode.into(),
        Divider,
        Submenu(
            || t!("menu-layout-preset-group"),
            None,
            vec![
                LayoutPresetMinimal.into(),
                LayoutPresetDocument.into(),
                LayoutPresetWorkbench.into(),
            ],
        ),
        ToggleSidebar.into(),
        ToggleRightSidebar.into(),
        ShowFiles.into(),
        ToggleHiddenFiles.into(),
        ShowOutline.into(),
        #[cfg(not(target_arch = "wasm32"))]
        ToggleTerminalPanel.into(),
        #[cfg(not(target_arch = "wasm32"))]
        EnableTerminal.into(),
        ToggleStatusBar.into(),
        Divider,
        GoBack.into(),
        GoForward.into(),
        Divider,
        Submenu(|| t!("menu-editor-options-group"), None, editor_options),
        Divider,
        ZoomIn.into(),
        ZoomOut.into(),
        ResetZoom.into(),
    ];
    if include_window_items {
        items.push(Divider);
        items.push(AlwaysOnTop.into());
        items.push(ToggleFullscreen);
        items.push(Group(
            || t!("menu-tabs-and-splits"),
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
    use Action::{MarkdownReference, ReleaseNotes};
    use DesktopEntry::{Divider, Link};

    vec![
        Link(|| t!("menu-quick-start"), crate::layout::documentation_url),
        MarkdownReference.into(),
        ReleaseNotes.into(),
        Link(|| t!("settings-website"), crate::layout::website_url),
        Link(
            || t!("menu-report-issue"),
            || concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new/choose"),
        ),
        Divider,
        Link(
            || t!("menu-privacy"),
            || concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/HEAD/docs/privacy.md"),
        ),
    ]
}
