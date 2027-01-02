//! 命令：显示名、英文名、分组、所属模块、能否在差异和终端里执行，以及是否在命令面板中列出。

use plinth_i18n::t;

use super::*;

mod aliases;
mod english;
mod groups;

/// 可以用快捷键或命令面板执行的命令。
///
/// 变体按所属分组（[`Group`]）依次排列；各命令的显示名见 [`Action::title`] 和 [`Action::english`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    ShowCommands,
    QuickOpen,
    RecentFiles,
    GoToSymbol,
    GoToLine,
    GoBack,
    GoForward,
    Settings,
    ReleaseNotes,
    KeyboardShortcuts,
    RecordKeys,

    NewFile,
    NewFromTemplate,
    InsertTemplate,
    InsertCurrentDate,
    InsertCurrentTime,
    SaveAsTemplate,
    OpenTemplatesFolder,
    NewWindow,
    OpenFile,
    OpenFolder,
    /// 把一个目录加为窗口的附加目录。
    AddFolder,
    OpenRecent,
    ClearRecent,
    Save,
    DuplicateFile,
    SaveAs,
    LocalHistory,
    SaveAll,
    MoveFile,
    NewNoteFromSelection,
    MoveTabToWindow,
    ReopenWithEncoding,
    SaveWithEncoding,
    ReloadAll,
    AlwaysOnTop,
    OpenExportSettings,
    OpenImageSettings,
    ExportLastSettings,
    SwitchInstalledTheme,
    MarkdownReference,
    /// Import notes from a file, archive, or folder with automatic source detection.
    ImportAuto,
    /// Import a Notion Markdown & CSV export folder or archive.
    ImportNotion,
    /// Import a Feishu / Lark Markdown or DOCX export package.
    ImportFeishu,
    /// Import a Word / Feishu / WPS `.docx` document with images.
    ImportDocx,
    /// Import a Markdown or Obsidian folder non-destructively.
    ImportMarkdownFolder,
    /// Export the active document as PDF.
    ExportPdf,
    /// Export the active document as HTML.
    ExportHtml,
    /// Export the active document as a PNG image.
    ExportImage,
    /// Export the active document as standard Markdown bundle.
    ExportMarkdown,
    /// Export the active document as DOCX via Pandoc.
    ExportDocx,
    /// Export the active document as EPUB via Pandoc.
    ExportEpub,
    /// Export the active document as LaTeX via Pandoc.
    ExportLatex,
    /// Export the active document as RTF via Pandoc.
    ExportRtf,
    /// Synchronize the active workspace with its configured Git/BYOS remote.
    #[cfg(feature = "experimental-modules")]
    SyncWorkspace,
    /// Open PDF/page size setup for printing and export.
    PageSetup,
    /// Render the active document to PDF and open it in the system print/viewer flow.
    Print,
    CloseTab,
    CloseOtherTabs,
    CloseAllTabs,
    ReopenClosed,
    NextTab,
    PreviousTab,
    SplitRight,
    SplitDown,
    MoveToSplitRight,
    MoveToSplitDown,
    Unsplit,
    NextPane,
    PreviousPane,
    CloseFolder,
    CloseWindow,
    CopyPath,
    CopyRelativePath,
    CopyReference,
    CopyAbsoluteReference,
    RevealInFinder,
    CopyActivePath,
    CopyKeyPath,
    RevealActiveFile,
    OpenInTerminal,
    Quit,

    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    ToggleComment,
    /// Markdown 中切换粗体（`**`）。
    MarkdownBold,
    /// Markdown 中切换斜体（`*`）。
    MarkdownItalic,
    /// Markdown 中切换下划线（`<u>...</u>`）。
    MarkdownUnderline,
    /// Markdown 中切换行内代码（`` ` ``）。
    MarkdownCode,
    /// Markdown 中切换行内公式（`$`）。
    MarkdownInlineMath,
    /// Markdown 中切换删除线（`~~`）。
    MarkdownStrikethrough,
    /// Markdown 中切换高亮（`==`）。
    MarkdownHighlight,
    /// Markdown 中设或插入 YAML Front Matter 属性头。
    MarkdownFrontMatter,
    /// Markdown 中设为一级标题；已经是时改回正文。
    MarkdownHeading1,
    /// Markdown 中设为二级标题。
    MarkdownHeading2,
    /// Markdown 中设为三级标题。
    MarkdownHeading3,
    /// Markdown 中设为四级标题。
    MarkdownHeading4,
    /// Markdown 中设为五级标题。
    MarkdownHeading5,
    /// Markdown 中设为六级标题。
    MarkdownHeading6,
    /// Markdown 中提升一级标题。
    MarkdownPromoteHeading,
    /// Markdown 中降低一级标题。
    MarkdownDemoteHeading,
    /// Markdown 中标题改回正文。
    MarkdownParagraph,
    /// Markdown 中选中的各行加上或去掉一层引用。
    MarkdownQuote,
    /// Markdown 中插入或切换说明 Callout。
    MarkdownCalloutNote,
    /// Markdown 中插入或切换提示 Callout。
    MarkdownCalloutTip,
    /// Markdown 中插入或切换重点 Callout。
    MarkdownCalloutImportant,
    /// Markdown 中插入或切换警告 Callout。
    MarkdownCalloutWarning,
    /// Markdown 中插入或切换注意 Callout。
    MarkdownCalloutCaution,
    /// Markdown 中选中的各行改为有序列表，或去掉列表记号。
    MarkdownOrderedList,
    /// Markdown 中选中的各行改为无序列表，或去掉列表记号。
    MarkdownBulletList,
    /// Markdown 中选中的各行改为任务列表，或去掉任务框。
    MarkdownTaskList,
    MarkdownToggleTask,
    MarkdownPreserveLineBreaks,
    /// Markdown 中把选中的各行放进代码块，或插入一个空的代码块。
    MarkdownCodeBlock,
    /// Markdown 中把选中的各行放进公式块，或插入一个空的公式块。
    MarkdownMathBlock,
    /// Markdown 中插入两列的表格。
    MarkdownTable,
    MarkdownTableInsertRowAbove,
    MarkdownTableInsertRowBelow,
    MarkdownTableInsertColLeft,
    MarkdownTableInsertColRight,
    MarkdownTableDeleteRow,
    MarkdownTableDeleteCol,
    MarkdownTableDelete,
    MarkdownTableFormat,
    /// Markdown 中把选中的文字做成链接；剪贴板里是网址时作为地址。
    MarkdownLink,
    MarkdownOpenLink,
    MarkdownCopyLinkAddress,
    /// Markdown 中插入图片；选中的文字作为替代文字。
    MarkdownImage,
    UploadLocalImages,
    ShowImageUploadResult,
    MarkdownInsertParagraphAbove,
    MarkdownInsertParagraphBelow,
    MarkdownHorizontalRule,
    MarkdownFootnote,
    MarkdownToc,
    MarkdownInsertDate,
    MarkdownClearFormatting,
    /// Markdown 中切换专注模式。
    MarkdownFocusMode,
    MarkdownFocusParagraph,
    MarkdownFocusSentence,
    /// Markdown 中切换打字机模式。
    MarkdownTypewriterMode,
    ToggleAutoPair,
    ToggleAutoPairCjk,
    ToggleAutoSpaceCjk,
    ToggleCjkShortcuts,
    ToggleSmartQuotes,
    ToggleSmartDashes,
    ToggleTextReplacements,
    ToggleInsertFinalNewline,
    CheckSpellingNow,
    ToggleSpellCheck,
    ToggleAutoCorrectSpelling,
    /// Markdown 中粘贴为纯文本。
    MarkdownPastePlain,
    /// 把选区复制为 Markdown。
    MarkdownCopy,
    /// 将选区或笔记复制为纯文本（去除 Markdown 语法标记）。
    MarkdownCopyPlain,
    /// 将选区或笔记渲染并复制为 HTML 源码。
    MarkdownCopyHtml,
    /// Copy selection or note as formatted rich text (HTML).
    MarkdownCopyRich,
    /// 整理全文中英文与数字间空格（跳过代码块、链接与公式）。
    FormatCjkSpacing,
    DeleteLine,
    DeleteAllLeft,
    IndentLines,
    OutdentLines,
    MoveLinesUp,
    MoveLinesDown,
    CopyLinesUp,
    CopyLinesDown,
    JoinLines,
    ExpandSelection,
    ShrinkSelection,
    AddCursorAbove,
    AddCursorBelow,
    AddNextOccurrence,
    SkipToNextOccurrence,
    SelectAllOccurrences,
    RemoveSecondaryCursors,
    AddCursorsToLineEnds,
    CursorUndo,
    CursorRedo,
    ColumnSelectUp,
    ColumnSelectDown,
    ColumnSelectLeft,
    ColumnSelectRight,
    JumpToBracket,
    TransformToUppercase,
    TransformToLowercase,
    TransformToTitlecase,
    ConvertFullHalfWidth,
    SortLinesAscending,
    SortLinesDescending,
    TrimTrailingWhitespace,
    IndentUsingSpaces,
    IndentUsingTabs,
    ConvertIndentationToSpaces,
    ConvertIndentationToTabs,
    DetectIndentation,
    ChangeEndOfLine,
    ChangeLanguageMode,
    Fold,
    Unfold,
    ToggleFold,
    FoldRecursively,
    UnfoldRecursively,
    FoldAll,
    UnfoldAll,
    FoldLevel1,
    FoldLevel2,
    FoldLevel3,
    FoldLevel4,
    FoldLevel5,
    FoldLevel6,
    FoldLevel7,
    ToggleBookmark,
    NextBookmark,
    PreviousBookmark,
    ListBookmarks,
    ClearBookmarks,

    Find,
    Replace,
    FindNext,
    FindPrevious,
    HighlightWord,
    ClearWordHighlights,
    ReplaceOne,
    ReplaceAll,
    SelectAllMatches,
    ToggleCase,
    ToggleWord,
    ToggleRegex,
    FilterLines,
    FindInFiles,
    ReplaceInFiles,
    ReplaceAllInFiles,
    NextResult,
    PreviousResult,

    RenameFile,
    DeleteFile,
    DeleteFilePermanently,
    OpenSelected,
    PreviewSelected,
    FindInFolder,

    ToggleSidebar,
    ToggleRightSidebar,
    LayoutPresetMinimal,
    LayoutPresetDocument,
    LayoutPresetWorkbench,
    ToggleHiddenFiles,
    FocusSidebar,
    ShowFiles,
    ShowOutline,
    IncreaseFontSize,
    DecreaseFontSize,
    ResetFontSize,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    ThemeAuto,
    ThemeLight,
    ThemeDark,
    ToggleStickyScroll,
    ToggleWordWrap,
    /// 显示或隐藏编辑区右侧的缩略图。
    ToggleMinimap,
    /// 显示或隐藏行号。
    ToggleLineNumbers,
    /// 显示或隐藏状态栏。
    ToggleStatusBar,
    /// 全部显示或不显示空白符。
    ToggleWhitespace,
    TogglePreview,
    /// 在 Markdown 的排版视图与源码模式之间切换。
    MarkdownSourceMode,
    /// 将当前 Markdown 文档切换到即时预览模式。
    MarkdownLivePreview,
    /// 将当前 Markdown 文档切换到源码模式。
    MarkdownSourceView,
    /// 将当前 Markdown 文档切换到分栏预览模式。
    MarkdownSplitPreview,
    /// 在 Markdown 富文本视图中切换是否隐藏语法标记。
    ToggleHideMarkdownSyntax,
    /// 把当前标签设为只读或恢复为可以编辑。
    ToggleReadOnly,
    /// 把窗口里的全部标签设为只读或恢复。
    ToggleReadOnlyAll,
    NextDifference,
    PreviousDifference,
    /// 切换差异的单栏显示和并排显示。
    ToggleDiffLayout,
    ToggleTerminal,
    /// 显示或隐藏终端面板，与焦点位置无关。
    ToggleTerminalPanel,
    /// 启用终端模块；模块关闭时列出，使内置终端可以从命令面板找到。
    EnableTerminal,
    ClearTerminal,
    /// 复制终端的选区。
    TerminalCopy,
    /// 把剪贴板粘贴到终端（见 `App::terminal_paste`）。
    TerminalPaste,
    NewTerminal,
    CloseTerminal,
    NextTerminal,
    PreviousTerminal,
    SplitTerminal,
    NextTerminalPane,
    PreviousTerminalPane,
    FocusTerminal1,
    FocusTerminal2,
    FocusTerminal3,
    FocusTerminal4,
    FocusTerminal5,
    FocusTerminal6,
    FocusTerminal7,
    FocusTerminal8,
    FocusTerminal9,
    FindInTerminal,
    MaximizeTerminal,
    /// 把终端翻到回滚缓冲的最上面。
    ScrollTerminalTop,
    /// 把终端翻回最新的输出。
    ScrollTerminalBottom,
    ToggleTerminalPosition,
    InstallShellCommand,
    UninstallShellCommand,
    RenameTerminal,
    PreviousCommand,
    NextCommand,
    FoldOutput,
    UnfoldOutput,
    NextError,
    PreviousError,
    SendToTerminal,
}

/// 可选模块。
///
/// 属于模块的命令只在模块开着时出现在命令面板里、响应快捷键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    /// 终端模块。
    Terminal,
}

impl Action {
    /// 按显示顺序聚焦第 1 至第 9 个终端的命令，供数字键绑定和编号查询共用。
    pub const TERMINAL_FOCUS: [Self; 9] = [
        Self::FocusTerminal1,
        Self::FocusTerminal2,
        Self::FocusTerminal3,
        Self::FocusTerminal4,
        Self::FocusTerminal5,
        Self::FocusTerminal6,
        Self::FocusTerminal7,
        Self::FocusTerminal8,
        Self::FocusTerminal9,
    ];

    /// 返回终端聚焦命令的标签下标（从 0 起），其他命令返回 `None`。
    pub fn terminal_index(self) -> Option<usize> {
        Self::TERMINAL_FOCUS
            .iter()
            .position(|action| *action == self)
    }

    /// 返回命令在当前界面语言中的名称，命令面板、「快捷键」页和菜单都使用它。
    pub fn title(self) -> &'static str {
        if let Some(title) = self.markdown_title().or_else(|| self.terminal_title()) {
            return title;
        }
        use Action::*;
        match self {
            ShowCommands => t!("cmd-show-commands"),
            QuickOpen => t!("cmd-quick-open"),
            RecentFiles => t!("cmd-recent-files"),
            GoToSymbol => t!("cmd-go-to-symbol"),
            GoToLine => t!("cmd-go-to-line"),
            GoBack => t!("cmd-go-back"),
            GoForward => t!("cmd-go-forward"),
            Settings => t!("cmd-settings"),
            ReleaseNotes => t!("cmd-release-notes"),
            KeyboardShortcuts => t!("cmd-keyboard-shortcuts"),
            RecordKeys => t!("cmd-record-keys"),
            NewFile => t!("cmd-new-file"),
            NewFromTemplate => t!("cmd-new-from-template"),
            InsertTemplate => t!("cmd-insert-template"),
            InsertCurrentDate => t!("cmd-insert-current-date"),
            InsertCurrentTime => t!("cmd-insert-current-time"),
            SaveAsTemplate => t!("cmd-save-as-template"),
            OpenTemplatesFolder => t!("cmd-open-templates-folder"),
            NewWindow => t!("cmd-new-window"),
            OpenFile => t!("cmd-open-file"),
            OpenFolder => t!("cmd-open-folder"),
            AddFolder => t!("cmd-add-folder"),
            OpenRecent => t!("cmd-open-recent"),
            ClearRecent => t!("cmd-clear-recent"),
            Save => t!("cmd-save"),
            DuplicateFile => t!("menu-duplicate"),
            SaveAs => t!("cmd-save-as"),
            LocalHistory => t!("cmd-local-history"),
            SaveAll => t!("cmd-save-all"),
            MoveFile => t!("menu-move-to"),
            NewNoteFromSelection => t!("menu-new-note-from-selection"),
            MoveTabToWindow => t!("cmd-move-tab-to-window"),
            ReopenWithEncoding => t!("cmd-reopen-with-encoding"),
            SaveWithEncoding => t!("cmd-save-with-encoding"),
            ReloadAll => t!("cmd-reload-all"),
            AlwaysOnTop => t!("cmd-always-on-top"),
            OpenExportSettings => t!("menu-export-settings"),
            OpenImageSettings => t!("menu-image-global-settings"),
            ExportLastSettings => t!("menu-export-last"),
            SwitchInstalledTheme => t!("menu-switch-installed-theme"),
            MarkdownReference => t!("menu-markdown-reference"),
            ImportAuto => t!("cmd-import-auto"),
            ImportNotion => t!("cmd-import-notion"),
            ImportFeishu => t!("cmd-import-feishu"),
            ImportDocx => t!("cmd-import-docx"),
            ImportMarkdownFolder => t!("cmd-import-markdown-folder"),
            ExportPdf => t!("cmd-export-pdf"),
            ExportHtml => t!("cmd-export-html"),
            ExportImage => t!("cmd-export-image"),
            ExportMarkdown => t!("cmd-export-markdown"),
            ExportDocx => t!("cmd-export-docx"),
            ExportEpub => t!("cmd-export-epub"),
            ExportLatex => t!("cmd-export-latex"),
            ExportRtf => t!("cmd-export-rtf"),
            #[cfg(feature = "experimental-modules")]
            SyncWorkspace => t!("cmd-sync-workspace"),
            PageSetup => t!("menu-page-setup"),
            Print => t!("menu-print"),
            CloseTab => t!("cmd-close-tab"),
            CloseOtherTabs => t!("cmd-close-other-tabs"),
            CloseAllTabs => t!("cmd-close-all-tabs"),
            ReopenClosed => t!("cmd-reopen-closed"),
            NextTab => t!("cmd-next-tab"),
            PreviousTab => t!("cmd-previous-tab"),
            SplitRight => t!("cmd-split-right"),
            SplitDown => t!("cmd-split-down"),
            MoveToSplitRight => t!("cmd-move-to-split-right"),
            MoveToSplitDown => t!("cmd-move-to-split-down"),
            Unsplit => t!("cmd-unsplit"),
            NextPane => t!("cmd-next-pane"),
            PreviousPane => t!("cmd-previous-pane"),
            CloseFolder => t!("cmd-close-folder"),
            CloseWindow => t!("cmd-close-window"),
            CopyPath => t!("cmd-copy-path"),
            CopyRelativePath => t!("cmd-copy-relative-path"),
            CopyReference => t!("cmd-copy-reference"),
            CopyAbsoluteReference => t!("cmd-copy-absolute-reference"),
            RevealInFinder => crate::system::reveal_label(),
            CopyActivePath => t!("cmd-copy-active-path"),
            CopyKeyPath => t!("cmd-copy-key-path"),
            OpenInTerminal => t!("cmd-open-in-terminal"),
            RevealActiveFile => {
                if cfg!(target_os = "macos") {
                    t!("cmd-reveal-active-file-in-finder")
                } else {
                    t!("cmd-reveal-active-file-in-folder")
                }
            }
            Quit => t!("cmd-quit"),
            Undo => t!("cmd-undo"),
            Redo => t!("cmd-redo"),
            Cut => t!("cmd-cut"),
            Copy => t!("cmd-copy"),
            Paste => t!("cmd-paste"),
            SelectAll => t!("cmd-select-all"),
            ToggleComment => t!("cmd-toggle-comment"),
            ToggleAutoPair => t!("menu-auto-pair-brackets"),
            ToggleAutoPairCjk => t!("menu-auto-pair-cjk-quotes"),
            ToggleAutoSpaceCjk => t!("menu-auto-space-cjk-typing"),
            ToggleCjkShortcuts => t!("menu-cjk-markdown-shortcuts"),
            ToggleSmartQuotes => t!("cmd-toggle-smart-quotes"),
            ToggleSmartDashes => t!("cmd-toggle-smart-dashes"),
            ToggleTextReplacements => t!("cmd-toggle-text-replacements"),
            ToggleInsertFinalNewline => t!("menu-ensure-final-newline"),
            CheckSpellingNow => t!("menu-check-spelling-now"),
            ToggleSpellCheck => t!("menu-check-spelling-while-typing"),
            ToggleAutoCorrectSpelling => t!("cmd-toggle-auto-correct-spelling"),
            FormatCjkSpacing => t!("cmd-format-cjk-spacing"),
            DeleteLine => t!("cmd-delete-line"),
            DeleteAllLeft => t!("cmd-delete-all-left"),
            IndentLines => t!("cmd-indent-lines"),
            OutdentLines => t!("cmd-outdent-lines"),
            MoveLinesUp => t!("cmd-move-lines-up"),
            MoveLinesDown => t!("cmd-move-lines-down"),
            CopyLinesUp => t!("cmd-copy-lines-up"),
            CopyLinesDown => t!("cmd-copy-lines-down"),
            JoinLines => t!("cmd-join-lines"),
            ExpandSelection => t!("cmd-expand-selection"),
            ShrinkSelection => t!("cmd-shrink-selection"),
            AddCursorAbove => t!("cmd-add-cursor-above"),
            AddCursorBelow => t!("cmd-add-cursor-below"),
            AddNextOccurrence => t!("cmd-add-next-occurrence"),
            SkipToNextOccurrence => t!("cmd-skip-to-next-occurrence"),
            SelectAllOccurrences => t!("cmd-select-all-occurrences"),
            RemoveSecondaryCursors => t!("cmd-remove-secondary-cursors"),
            AddCursorsToLineEnds => t!("cmd-add-cursors-to-line-ends"),
            CursorUndo => t!("cmd-cursor-undo"),
            CursorRedo => t!("cmd-cursor-redo"),
            ColumnSelectUp => t!("cmd-column-select-up"),
            ColumnSelectDown => t!("cmd-column-select-down"),
            ColumnSelectLeft => t!("cmd-column-select-left"),
            ColumnSelectRight => t!("cmd-column-select-right"),
            JumpToBracket => t!("cmd-jump-to-bracket"),
            TransformToUppercase => t!("cmd-transform-to-uppercase"),
            TransformToLowercase => t!("cmd-transform-to-lowercase"),
            TransformToTitlecase => t!("cmd-transform-to-titlecase"),
            ConvertFullHalfWidth => t!("menu-width-convert"),
            SortLinesAscending => t!("cmd-sort-lines-ascending"),
            SortLinesDescending => t!("cmd-sort-lines-descending"),
            TrimTrailingWhitespace => t!("cmd-trim-trailing-whitespace"),
            IndentUsingSpaces => t!("cmd-indent-using-spaces"),
            IndentUsingTabs => t!("cmd-indent-using-tabs"),
            ConvertIndentationToSpaces => t!("cmd-convert-indentation-to-spaces"),
            ConvertIndentationToTabs => t!("cmd-convert-indentation-to-tabs"),
            DetectIndentation => t!("cmd-detect-indentation"),
            ChangeEndOfLine => t!("cmd-change-end-of-line"),
            ChangeLanguageMode => t!("cmd-change-language-mode"),
            Fold => t!("cmd-fold"),
            Unfold => t!("cmd-unfold"),
            ToggleFold => t!("cmd-toggle-fold"),
            FoldRecursively => t!("cmd-fold-recursively"),
            UnfoldRecursively => t!("cmd-unfold-recursively"),
            FoldAll => t!("cmd-fold-all"),
            UnfoldAll => t!("cmd-unfold-all"),
            FoldLevel1 => t!("cmd-fold-level-1"),
            FoldLevel2 => t!("cmd-fold-level-2"),
            FoldLevel3 => t!("cmd-fold-level-3"),
            FoldLevel4 => t!("cmd-fold-level-4"),
            FoldLevel5 => t!("cmd-fold-level-5"),
            FoldLevel6 => t!("cmd-fold-level-6"),
            FoldLevel7 => t!("cmd-fold-level-7"),
            ToggleBookmark => t!("cmd-toggle-bookmark"),
            NextBookmark => t!("cmd-next-bookmark"),
            PreviousBookmark => t!("cmd-previous-bookmark"),
            ListBookmarks => t!("cmd-list-bookmarks"),
            ClearBookmarks => t!("cmd-clear-bookmarks"),
            Find => t!("cmd-find"),
            Replace => t!("cmd-replace"),
            FindNext => t!("cmd-find-next"),
            FindPrevious => t!("cmd-find-previous"),
            HighlightWord => t!("cmd-highlight-word"),
            ClearWordHighlights => t!("cmd-clear-word-highlights"),
            ReplaceOne => t!("cmd-replace-one"),
            ReplaceAll => t!("cmd-replace-all"),
            SelectAllMatches => t!("cmd-select-all-matches"),
            ToggleCase => t!("cmd-toggle-case"),
            ToggleWord => t!("cmd-toggle-word"),
            ToggleRegex => t!("cmd-toggle-regex"),
            FilterLines => t!("cmd-filter-lines"),
            FindInFiles => t!("cmd-find-in-files"),
            ReplaceInFiles => t!("cmd-replace-in-files"),
            ReplaceAllInFiles => t!("cmd-replace-all-in-files"),
            NextResult => t!("cmd-next-result"),
            PreviousResult => t!("cmd-previous-result"),
            RenameFile => t!("cmd-rename-file"),
            DeleteFile => t!("cmd-delete-file"),
            DeleteFilePermanently => t!("cmd-delete-file-permanently"),
            OpenSelected => t!("cmd-open-selected"),
            PreviewSelected => t!("cmd-preview-selected"),
            FindInFolder => t!("cmd-find-in-folder"),
            ToggleSidebar => t!("cmd-toggle-sidebar"),
            ToggleRightSidebar => t!("cmd-toggle-right-sidebar"),
            LayoutPresetMinimal => t!("menu-layout-preset-minimal"),
            LayoutPresetDocument => t!("menu-layout-preset-document"),
            LayoutPresetWorkbench => t!("menu-layout-preset-workbench"),
            ToggleHiddenFiles => t!("workspace-tree-show-hidden"),
            FocusSidebar => t!("cmd-focus-sidebar"),
            ShowFiles => t!("cmd-show-files"),
            ShowOutline => t!("cmd-show-outline"),
            IncreaseFontSize => t!("cmd-increase-font-size"),
            DecreaseFontSize => t!("cmd-decrease-font-size"),
            ResetFontSize => t!("cmd-reset-font-size"),
            ZoomIn => t!("cmd-zoom-in"),
            ZoomOut => t!("cmd-zoom-out"),
            ResetZoom => t!("cmd-reset-zoom"),
            ThemeAuto => t!("cmd-theme-auto"),
            ThemeLight => t!("cmd-theme-light"),
            ThemeDark => t!("cmd-theme-dark"),
            ToggleStickyScroll => t!("cmd-toggle-sticky-scroll"),
            ToggleWordWrap => t!("cmd-toggle-word-wrap"),
            ToggleMinimap => t!("cmd-toggle-minimap"),
            ToggleLineNumbers => t!("cmd-toggle-line-numbers"),
            ToggleStatusBar => t!("cmd-toggle-status-bar"),
            ToggleWhitespace => t!("cmd-toggle-whitespace"),
            NextDifference => t!("cmd-next-difference"),
            PreviousDifference => t!("cmd-previous-difference"),
            ToggleDiffLayout => t!("cmd-toggle-diff-layout"),
            TogglePreview => t!("cmd-toggle-preview"),
            ToggleHideMarkdownSyntax => t!("cmd-toggle-hide-markdown-syntax"),
            ToggleReadOnly => t!("cmd-toggle-read-only"),
            ToggleReadOnlyAll => t!("cmd-toggle-read-only-all"),
            _ => unreachable!("handled by markdown_title or terminal_title"),
        }
    }

    fn markdown_title(self) -> Option<&'static str> {
        use Action::*;
        Some(match self {
            MarkdownBold => t!("cmd-markdown-bold"),
            MarkdownItalic => t!("cmd-markdown-italic"),
            MarkdownUnderline => t!("menu-underline"),
            MarkdownCode => t!("cmd-markdown-code"),
            MarkdownInlineMath => t!("menu-inline-math"),
            MarkdownStrikethrough => t!("cmd-markdown-strikethrough"),
            MarkdownHighlight => t!("cmd-markdown-highlight"),
            MarkdownFrontMatter => t!("menu-yaml-front-matter"),
            MarkdownHeading1 => t!("cmd-markdown-heading-1"),
            MarkdownHeading2 => t!("cmd-markdown-heading-2"),
            MarkdownHeading3 => t!("cmd-markdown-heading-3"),
            MarkdownHeading4 => t!("cmd-markdown-heading-4"),
            MarkdownHeading5 => t!("cmd-markdown-heading-5"),
            MarkdownHeading6 => t!("cmd-markdown-heading-6"),
            MarkdownPromoteHeading => t!("menu-promote-heading"),
            MarkdownDemoteHeading => t!("menu-demote-heading"),
            MarkdownParagraph => t!("cmd-markdown-paragraph"),
            MarkdownQuote => t!("cmd-markdown-quote"),
            MarkdownCalloutNote => t!("menu-callout-note"),
            MarkdownCalloutTip => t!("menu-callout-tip"),
            MarkdownCalloutImportant => t!("menu-callout-important"),
            MarkdownCalloutWarning => t!("menu-callout-warning"),
            MarkdownCalloutCaution => t!("menu-callout-caution"),
            MarkdownOrderedList => t!("cmd-markdown-ordered-list"),
            MarkdownBulletList => t!("cmd-markdown-bullet-list"),
            MarkdownTaskList => t!("menu-task-list"),
            MarkdownToggleTask => t!("menu-toggle-task"),
            MarkdownPreserveLineBreaks => t!("cmd-markdown-preserve-line-breaks"),
            MarkdownCodeBlock => t!("cmd-markdown-code-block"),
            MarkdownMathBlock => t!("cmd-markdown-math-block"),
            MarkdownTable => t!("cmd-markdown-table"),
            MarkdownTableInsertRowAbove => t!("menu-table-insert-row-above"),
            MarkdownTableInsertRowBelow => t!("menu-table-insert-row-below"),
            MarkdownTableInsertColLeft => t!("menu-table-insert-column-left"),
            MarkdownTableInsertColRight => t!("menu-table-insert-column-right"),
            MarkdownTableDeleteRow => t!("preview-table-delete-row"),
            MarkdownTableDeleteCol => t!("preview-table-delete-column"),
            MarkdownTableDelete => t!("preview-table-delete"),
            MarkdownTableFormat => t!("cmd-markdown-table-format"),
            MarkdownLink => t!("cmd-markdown-link"),
            MarkdownOpenLink => t!("menu-open-link"),
            MarkdownCopyLinkAddress => t!("menu-copy-link-address"),
            UploadLocalImages => t!("cmd-upload-local-images"),
            ShowImageUploadResult => t!("cmd-last-image-upload-result"),
            MarkdownImage => t!("cmd-markdown-image"),
            MarkdownInsertParagraphAbove => t!("menu-insert-paragraph-above"),
            MarkdownInsertParagraphBelow => t!("menu-insert-paragraph-below"),
            MarkdownHorizontalRule => t!("menu-horizontal-rule"),
            MarkdownFootnote => t!("menu-footnote"),
            MarkdownToc => t!("menu-toc"),
            MarkdownInsertDate => t!("menu-current-date"),
            MarkdownClearFormatting => t!("menu-clear-formatting"),
            MarkdownFocusMode => t!("cmd-markdown-focus-mode"),
            MarkdownFocusParagraph => t!("menu-focus-paragraph"),
            MarkdownFocusSentence => t!("menu-focus-sentence"),
            MarkdownTypewriterMode => t!("cmd-markdown-typewriter-mode"),
            MarkdownPastePlain => t!("cmd-markdown-paste-plain"),
            MarkdownCopy => t!("cmd-markdown-copy"),
            MarkdownCopyPlain => t!("cmd-markdown-copy-plain"),
            MarkdownCopyHtml => t!("cmd-markdown-copy-html"),
            MarkdownCopyRich => t!("cmd-markdown-copy-rich"),
            MarkdownSourceMode => t!("cmd-markdown-source-mode"),
            MarkdownLivePreview => t!("cmd-markdown-live-preview"),
            MarkdownSourceView => t!("cmd-markdown-source-view"),
            MarkdownSplitPreview => t!("cmd-markdown-split-preview"),
            _ => return None,
        })
    }

    fn terminal_title(self) -> Option<&'static str> {
        use Action::*;
        Some(match self {
            ToggleTerminal => t!("cmd-toggle-terminal"),
            ToggleTerminalPanel => t!("cmd-toggle-terminal-panel"),
            EnableTerminal => t!("cmd-enable-terminal"),
            ClearTerminal => t!("cmd-clear-terminal"),
            TerminalCopy => t!("cmd-terminal-copy"),
            TerminalPaste => t!("cmd-terminal-paste"),
            NewTerminal => t!("cmd-new-terminal"),
            CloseTerminal => t!("cmd-close-terminal"),
            NextTerminal => t!("cmd-next-terminal"),
            PreviousTerminal => t!("cmd-previous-terminal"),
            SplitTerminal => t!("cmd-split-terminal"),
            NextTerminalPane => t!("cmd-next-terminal-pane"),
            PreviousTerminalPane => t!("cmd-previous-terminal-pane"),
            FocusTerminal1 => t!("cmd-terminal-1"),
            FocusTerminal2 => t!("cmd-terminal-2"),
            FocusTerminal3 => t!("cmd-terminal-3"),
            FocusTerminal4 => t!("cmd-terminal-4"),
            FocusTerminal5 => t!("cmd-terminal-5"),
            FocusTerminal6 => t!("cmd-terminal-6"),
            FocusTerminal7 => t!("cmd-terminal-7"),
            FocusTerminal8 => t!("cmd-terminal-8"),
            FocusTerminal9 => t!("cmd-terminal-9"),
            FindInTerminal => t!("cmd-find-in-terminal"),
            MaximizeTerminal => t!("cmd-maximize-terminal"),
            ScrollTerminalTop => t!("cmd-scroll-terminal-top"),
            ScrollTerminalBottom => t!("cmd-scroll-terminal-bottom"),
            ToggleTerminalPosition => t!("cmd-toggle-terminal-position"),
            InstallShellCommand => t!("cmd-install-shell-command"),
            UninstallShellCommand => t!("cmd-uninstall-shell-command"),
            RenameTerminal => t!("cmd-rename-terminal"),
            PreviousCommand => t!("cmd-previous-command"),
            NextCommand => t!("cmd-next-command"),
            FoldOutput => t!("cmd-fold-output"),
            UnfoldOutput => t!("cmd-unfold-output"),
            NextError => t!("cmd-next-error"),
            PreviousError => t!("cmd-previous-error"),
            SendToTerminal => t!("cmd-send-to-terminal"),
            _ => return None,
        })
    }

    /// 返回命令在配置文件中的名字：变体名，首字母小写（如 `quickOpen`）。
    pub fn id(self) -> String {
        let name = format!("{self:?}");
        let mut chars = name.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_ascii_lowercase().to_string() + chars.as_str()
        })
    }

    /// 按配置文件中的名字 `id` 返回命令；不认识时返回 `None`。
    pub fn from_id(id: &str) -> Option<Action> {
        ACTIONS.iter().copied().find(|action| action.id() == id)
    }

    /// 是否为只在编辑 Markdown 时可用的命令：行内格式、段落类型、插入块和链接，以及专注、
    /// 打字机模式。
    pub fn markdown_only(self) -> bool {
        use Action::*;
        if self == UploadLocalImages {
            return true;
        }
        matches!(
            self,
            MarkdownBold
                | MarkdownItalic
                | MarkdownUnderline
                | MarkdownCode
                | MarkdownInlineMath
                | MarkdownStrikethrough
                | MarkdownHighlight
                | MarkdownFrontMatter
                | MarkdownHeading1
                | MarkdownHeading2
                | MarkdownHeading3
                | MarkdownHeading4
                | MarkdownHeading5
                | MarkdownHeading6
                | MarkdownPromoteHeading
                | MarkdownDemoteHeading
                | MarkdownParagraph
                | MarkdownQuote
                | MarkdownCalloutNote
                | MarkdownCalloutTip
                | MarkdownCalloutImportant
                | MarkdownCalloutWarning
                | MarkdownCalloutCaution
                | MarkdownOrderedList
                | MarkdownBulletList
                | MarkdownTaskList
                | MarkdownToggleTask
                | MarkdownPreserveLineBreaks
                | MarkdownCodeBlock
                | MarkdownMathBlock
                | MarkdownTable
                | MarkdownTableInsertRowAbove
                | MarkdownTableInsertRowBelow
                | MarkdownTableInsertColLeft
                | MarkdownTableInsertColRight
                | MarkdownTableDeleteRow
                | MarkdownTableDeleteCol
                | MarkdownTableDelete
                | MarkdownTableFormat
                | MarkdownLink
                | MarkdownOpenLink
                | MarkdownCopyLinkAddress
                | MarkdownImage
                | MarkdownInsertParagraphAbove
                | MarkdownInsertParagraphBelow
                | MarkdownHorizontalRule
                | MarkdownFootnote
                | MarkdownToc
                | MarkdownInsertDate
                | MarkdownClearFormatting
                | MarkdownFocusMode
                | MarkdownTypewriterMode
                | ToggleHideMarkdownSyntax
                | MarkdownPastePlain
                | MarkdownCopy
        )
    }

    /// 光标在差异标签右侧时，是否把命令交给右侧对应的源文档执行。
    ///
    /// 「编辑」分组的命令默认都交给右侧，新加的编辑命令在差异里也能直接用；另外加上保存和
    /// 「选中全部匹配」。排除的是不改动文字、只作用于编辑器视图或文件设置的命令：折叠与书签
    /// 只对普通编辑器的视图有意义；缩进方式、缩进转换、检测缩进、换行符和语言模式改的是整份
    /// 文件的设置，不在差异里执行。
    pub fn edits_in_diff(self) -> bool {
        use Action::*;
        match self {
            Save | SelectAllMatches => true,
            Fold
            | Unfold
            | ToggleFold
            | FoldRecursively
            | UnfoldRecursively
            | FoldAll
            | UnfoldAll
            | FoldLevel1
            | FoldLevel2
            | FoldLevel3
            | FoldLevel4
            | FoldLevel5
            | FoldLevel6
            | FoldLevel7
            | ToggleBookmark
            | NextBookmark
            | PreviousBookmark
            | ListBookmarks
            | ClearBookmarks
            | IndentUsingSpaces
            | IndentUsingTabs
            | ConvertIndentationToSpaces
            | ConvertIndentationToTabs
            | DetectIndentation
            | ChangeEndOfLine
            | ChangeLanguageMode
            | MarkdownBold
            | MarkdownItalic
            | MarkdownCode
            | MarkdownStrikethrough
            | MarkdownHighlight
            | MarkdownHeading1
            | MarkdownHeading2
            | MarkdownHeading3
            | MarkdownHeading4
            | MarkdownHeading5
            | MarkdownHeading6
            | MarkdownParagraph
            | MarkdownQuote
            | MarkdownOrderedList
            | MarkdownBulletList
            | MarkdownToggleTask
            | MarkdownPreserveLineBreaks
            | MarkdownCodeBlock
            | MarkdownMathBlock
            | MarkdownTable
            | MarkdownLink
            | MarkdownImage
            | MarkdownFocusMode
            | MarkdownTypewriterMode
            | ToggleHideMarkdownSyntax
            | MarkdownPastePlain
            | MarkdownCopy
            | MarkdownCopyPlain
            | MarkdownCopyHtml
            | MarkdownCopyRich => false,
            _ => self.group() == Group::Edit,
        }
    }

    /// 焦点在终端里时，带 ⌘ 的全局快捷键是否还作用于这个命令。
    ///
    /// 编辑、写作和查找栏命令针对编辑区里的文档，在终端里按下不能改到看不见的文档，
    /// 交给终端（粘贴由终端自己处理；复制、全选在终端里另有绑定）。
    pub fn reaches_terminal(self) -> bool {
        use Action::*;
        if self == Paste {
            return true;
        }
        if matches!(self.group(), Group::Writing | Group::Edit) {
            return false;
        }
        !matches!(
            self,
            Find | Replace
                | FindNext
                | FindPrevious
                | HighlightWord
                | ClearWordHighlights
                | ReplaceOne
                | ReplaceAll
                | SelectAllMatches
                | ToggleCase
                | ToggleWord
                | ToggleRegex
                | FilterLines
                | FindInFiles
                | ReplaceInFiles
                | ReplaceAllInFiles
                | NextResult
                | PreviousResult
        )
    }

    /// 命令属于哪个可选模块；不属于任何模块的命令总是可用。
    pub fn module(self) -> Option<Module> {
        match self {
            Action::ToggleTerminal
            | Action::ToggleTerminalPanel
            | Action::ClearTerminal
            | Action::TerminalCopy
            | Action::TerminalPaste
            | Action::NewTerminal
            | Action::CloseTerminal
            | Action::NextTerminal
            | Action::PreviousTerminal
            | Action::SplitTerminal
            | Action::NextTerminalPane
            | Action::PreviousTerminalPane
            | Action::FocusTerminal1
            | Action::FocusTerminal2
            | Action::FocusTerminal3
            | Action::FocusTerminal4
            | Action::FocusTerminal5
            | Action::FocusTerminal6
            | Action::FocusTerminal7
            | Action::FocusTerminal8
            | Action::FocusTerminal9
            | Action::FindInTerminal
            | Action::MaximizeTerminal
            | Action::ScrollTerminalTop
            | Action::ScrollTerminalBottom
            | Action::ToggleTerminalPosition
            | Action::RenameTerminal
            | Action::PreviousCommand
            | Action::NextCommand
            | Action::FoldOutput
            | Action::UnfoldOutput
            | Action::NextError
            | Action::PreviousError
            | Action::SendToTerminal => Some(Module::Terminal),
            _ => None,
        }
    }

    /// 该命令在当前构建配置下是否对外展示（未开启 `experimental-modules` 时屏蔽延期至 `v0.1.0` 之后的功能入口）。
    pub fn available_in_build(self) -> bool {
        if cfg!(target_arch = "wasm32")
            && (self.module() == Some(Module::Terminal)
                || matches!(
                    self,
                    Action::ImportAuto
                        | Action::ImportNotion
                        | Action::ImportFeishu
                        | Action::ImportDocx
                        | Action::ImportMarkdownFolder
                        | Action::EnableTerminal
                        | Action::UploadLocalImages
                        | Action::ShowImageUploadResult
                ))
        {
            return false;
        }
        if cfg!(feature = "experimental-modules") {
            return true;
        }
        !matches!(
            self,
            Action::ExportDocx | Action::ExportEpub | Action::ExportLatex | Action::ExportRtf
        )
    }

    /// 是否在命令面板中列出。
    ///
    /// 不列出的命令：命令面板自身（`ShowCommands`）、`RecordKeys`、剪贴板命令、`Quit`，以及
    /// 只在特定位置有意义、离开该位置就无法执行的命令（文件树中选中的项、查找条和搜索面板的
    /// 开关与翻页）。
    pub fn in_palette(self) -> bool {
        use Action::*;
        !matches!(
            self,
            ShowCommands
                | RecordKeys
                | Cut
                | Copy
                | Paste
                | TerminalCopy
                | TerminalPaste
                | FindNext
                | FindPrevious
                | ReplaceOne
                | ReplaceAll
                | SelectAllMatches
                | ColumnSelectUp
                | ColumnSelectDown
                | ColumnSelectLeft
                | ColumnSelectRight
                | ToggleCase
                | ToggleWord
                | ToggleRegex
                | ReplaceAllInFiles
                | NextResult
                | PreviousResult
                | RenameFile
                | DeleteFile
                | DeleteFilePermanently
                | OpenSelected
                | PreviewSelected
                | FindInFolder
                | Quit
        )
    }
}

/// 全部命令。
///
/// 命令面板按此顺序列出（最常用的在前），「快捷键」页先分组、再按此顺序排列。
pub const ACTIONS: &[Action] = {
    use Action::*;
    &[
        // 写作与格式
        MarkdownHeading1,
        MarkdownHeading2,
        MarkdownHeading3,
        MarkdownHeading4,
        MarkdownHeading5,
        MarkdownHeading6,
        MarkdownPromoteHeading,
        MarkdownDemoteHeading,
        MarkdownParagraph,
        MarkdownBold,
        MarkdownItalic,
        MarkdownUnderline,
        MarkdownCode,
        MarkdownInlineMath,
        MarkdownStrikethrough,
        MarkdownHighlight,
        MarkdownFrontMatter,
        MarkdownQuote,
        MarkdownCalloutNote,
        MarkdownCalloutTip,
        MarkdownCalloutImportant,
        MarkdownCalloutWarning,
        MarkdownCalloutCaution,
        MarkdownOrderedList,
        MarkdownBulletList,
        MarkdownTaskList,
        MarkdownToggleTask,
        MarkdownCodeBlock,
        MarkdownMathBlock,
        MarkdownTable,
        MarkdownTableInsertRowAbove,
        MarkdownTableInsertRowBelow,
        MarkdownTableInsertColLeft,
        MarkdownTableInsertColRight,
        MarkdownTableDeleteRow,
        MarkdownTableDeleteCol,
        MarkdownTableDelete,
        MarkdownTableFormat,
        MarkdownLink,
        MarkdownOpenLink,
        MarkdownCopyLinkAddress,
        UploadLocalImages,
        ShowImageUploadResult,
        MarkdownImage,
        MarkdownInsertParagraphAbove,
        MarkdownInsertParagraphBelow,
        MarkdownHorizontalRule,
        MarkdownFootnote,
        MarkdownToc,
        MarkdownInsertDate,
        MarkdownClearFormatting,
        MarkdownSourceMode,
        MarkdownLivePreview,
        MarkdownSourceView,
        MarkdownSplitPreview,
        ToggleHideMarkdownSyntax,
        MarkdownFocusMode,
        MarkdownFocusParagraph,
        MarkdownFocusSentence,
        MarkdownTypewriterMode,
        MarkdownPastePlain,
        MarkdownCopy,
        MarkdownCopyPlain,
        MarkdownCopyRich,
        MarkdownCopyHtml,
        MarkdownPreserveLineBreaks,
        FormatCjkSpacing,
        ToggleAutoPair,
        ToggleAutoPairCjk,
        ToggleAutoSpaceCjk,
        ToggleCjkShortcuts,
        ToggleSmartQuotes,
        ToggleSmartDashes,
        ToggleTextReplacements,
        ToggleInsertFinalNewline,
        CheckSpellingNow,
        ToggleSpellCheck,
        ToggleAutoCorrectSpelling,
        // 编辑
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        DeleteLine,
        DeleteAllLeft,
        IndentLines,
        OutdentLines,
        MoveLinesUp,
        MoveLinesDown,
        CopyLinesUp,
        CopyLinesDown,
        ToggleComment,
        JoinLines,
        ExpandSelection,
        ShrinkSelection,
        AddCursorAbove,
        AddCursorBelow,
        AddNextOccurrence,
        SkipToNextOccurrence,
        SelectAllOccurrences,
        RemoveSecondaryCursors,
        AddCursorsToLineEnds,
        CursorUndo,
        CursorRedo,
        ColumnSelectUp,
        ColumnSelectDown,
        ColumnSelectLeft,
        ColumnSelectRight,
        JumpToBracket,
        TransformToUppercase,
        TransformToLowercase,
        TransformToTitlecase,
        ConvertFullHalfWidth,
        SortLinesAscending,
        SortLinesDescending,
        TrimTrailingWhitespace,
        IndentUsingSpaces,
        IndentUsingTabs,
        ConvertIndentationToSpaces,
        ConvertIndentationToTabs,
        DetectIndentation,
        ChangeEndOfLine,
        ChangeLanguageMode,
        Fold,
        Unfold,
        ToggleFold,
        FoldRecursively,
        UnfoldRecursively,
        FoldAll,
        UnfoldAll,
        FoldLevel1,
        FoldLevel2,
        FoldLevel3,
        FoldLevel4,
        FoldLevel5,
        FoldLevel6,
        FoldLevel7,
        ToggleBookmark,
        NextBookmark,
        PreviousBookmark,
        ListBookmarks,
        ClearBookmarks,
        // 查找与导航
        QuickOpen,
        RecentFiles,
        GoToSymbol,
        GoToLine,
        GoBack,
        GoForward,
        Find,
        Replace,
        FindNext,
        FindPrevious,
        ReplaceOne,
        ReplaceAll,
        ToggleCase,
        ToggleWord,
        ToggleRegex,
        FindInFiles,
        ReplaceInFiles,
        ReplaceAllInFiles,
        NextResult,
        PreviousResult,
        HighlightWord,
        ClearWordHighlights,
        SelectAllMatches,
        FilterLines,
        // 文件与工作区
        NewFile,
        NewFromTemplate,
        InsertTemplate,
        InsertCurrentDate,
        InsertCurrentTime,
        SaveAsTemplate,
        OpenTemplatesFolder,
        NewWindow,
        OpenFile,
        OpenFolder,
        AddFolder,
        OpenRecent,
        ClearRecent,
        Save,
        DuplicateFile,
        SaveAs,
        SaveAll,
        MoveFile,
        NewNoteFromSelection,
        LocalHistory,
        CloseTab,
        CloseOtherTabs,
        CloseAllTabs,
        ReopenClosed,
        NextTab,
        PreviousTab,
        CloseWindow,
        MoveTabToWindow,
        CloseFolder,
        ReopenWithEncoding,
        SaveWithEncoding,
        ReloadAll,
        ImportAuto,
        ImportNotion,
        ImportFeishu,
        ImportDocx,
        ImportMarkdownFolder,
        ExportPdf,
        ExportHtml,
        ExportImage,
        ExportMarkdown,
        ExportDocx,
        ExportEpub,
        ExportLatex,
        ExportRtf,
        ExportLastSettings,
        OpenExportSettings,
        OpenImageSettings,
        #[cfg(feature = "experimental-modules")]
        SyncWorkspace,
        PageSetup,
        Print,
        RenameFile,
        DeleteFile,
        DeleteFilePermanently,
        OpenSelected,
        PreviewSelected,
        FindInFolder,
        CopyPath,
        CopyRelativePath,
        RevealInFinder,
        CopyReference,
        CopyAbsoluteReference,
        CopyActivePath,
        CopyKeyPath,
        RevealActiveFile,
        OpenInTerminal,
        Quit,
        // 视图与窗口
        ShowCommands,
        Settings,
        ToggleSidebar,
        ToggleRightSidebar,
        LayoutPresetMinimal,
        LayoutPresetDocument,
        LayoutPresetWorkbench,
        ToggleHiddenFiles,
        ShowFiles,
        ShowOutline,
        IncreaseFontSize,
        DecreaseFontSize,
        ResetFontSize,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        SplitRight,
        SplitDown,
        MoveToSplitRight,
        MoveToSplitDown,
        Unsplit,
        NextPane,
        PreviousPane,
        ThemeAuto,
        ThemeLight,
        ThemeDark,
        SwitchInstalledTheme,
        ToggleWordWrap,
        ToggleStatusBar,
        ToggleReadOnly,
        ToggleReadOnlyAll,
        AlwaysOnTop,
        FocusSidebar,
        KeyboardShortcuts,
        ReleaseNotes,
        MarkdownReference,
        RecordKeys,
        InstallShellCommand,
        UninstallShellCommand,
        ToggleStickyScroll,
        ToggleMinimap,
        ToggleLineNumbers,
        ToggleWhitespace,
        TogglePreview,
        NextDifference,
        PreviousDifference,
        ToggleDiffLayout,
        EnableTerminal,
        // 终端
        ToggleTerminal,
        ToggleTerminalPanel,
        NewTerminal,
        ClearTerminal,
        TerminalCopy,
        TerminalPaste,
        FindInTerminal,
        MaximizeTerminal,
        ScrollTerminalTop,
        ScrollTerminalBottom,
        ToggleTerminalPosition,
        RenameTerminal,
        CloseTerminal,
        NextTerminal,
        PreviousTerminal,
        SplitTerminal,
        NextTerminalPane,
        PreviousTerminalPane,
        FocusTerminal1,
        FocusTerminal2,
        FocusTerminal3,
        FocusTerminal4,
        FocusTerminal5,
        FocusTerminal6,
        FocusTerminal7,
        FocusTerminal8,
        FocusTerminal9,
        PreviousCommand,
        NextCommand,
        FoldOutput,
        UnfoldOutput,
        NextError,
        PreviousError,
        SendToTerminal,
    ]
};
