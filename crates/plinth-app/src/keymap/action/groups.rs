//! 命令分组与设置页展示过滤。

use super::*;

impl Action {
    /// 返回命令所属的分组。
    pub fn group(self) -> Group {
        use Action::*;
        match self {
            MarkdownBold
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
            | MarkdownPastePlain
            | MarkdownCopy
            | MarkdownCopyPlain
            | MarkdownCopyHtml
            | MarkdownCopyRich
            | FormatCjkSpacing
            | ToggleHideMarkdownSyntax
            | MarkdownSourceMode => Group::Writing,
            Undo
            | Redo
            | Cut
            | Copy
            | Paste
            | SelectAll
            | ToggleComment
            | DeleteLine
            | DeleteAllLeft
            | IndentLines
            | OutdentLines
            | MoveLinesUp
            | MoveLinesDown
            | CopyLinesUp
            | CopyLinesDown
            | JoinLines
            | ExpandSelection
            | ShrinkSelection
            | AddCursorAbove
            | AddCursorBelow
            | AddNextOccurrence
            | SkipToNextOccurrence
            | SelectAllOccurrences
            | RemoveSecondaryCursors
            | AddCursorsToLineEnds
            | CursorUndo
            | CursorRedo
            | ColumnSelectUp
            | ColumnSelectDown
            | ColumnSelectLeft
            | ColumnSelectRight
            | JumpToBracket
            | TransformToUppercase
            | TransformToLowercase
            | TransformToTitlecase
            | SortLinesAscending
            | SortLinesDescending
            | TrimTrailingWhitespace
            | IndentUsingSpaces
            | IndentUsingTabs
            | ConvertIndentationToSpaces
            | ConvertIndentationToTabs
            | DetectIndentation
            | ChangeEndOfLine
            | ChangeLanguageMode
            | Fold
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
            | ClearBookmarks => Group::Edit,
            Find | Replace | FindNext | FindPrevious | HighlightWord | ClearWordHighlights
            | ReplaceOne | ReplaceAll | SelectAllMatches | ToggleCase | ToggleWord
            | ToggleRegex | FilterLines | FindInFiles | ReplaceInFiles | ReplaceAllInFiles
            | NextResult | PreviousResult | QuickOpen | RecentFiles | GoToSymbol | GoToLine
            | GoBack | GoForward => Group::Search,
            NewFile
            | NewWindow
            | OpenFile
            | OpenFolder
            | AddFolder
            | OpenRecent
            | ClearRecent
            | Save
            | SaveAs
            | LocalHistory
            | SaveAll
            | MoveTabToWindow
            | ReopenWithEncoding
            | SaveWithEncoding
            | ReloadAll
            | ImportAuto
            | ImportNotion
            | ImportFeishu
            | ImportDocx
            | ImportMarkdownFolder
            | ExportPdf
            | ExportHtml
            | ExportImage
            | ExportMarkdown
            | ExportDocx
            | SyncWorkspace
            | CleanUnusedImages
            | CloseTab
            | CloseOtherTabs
            | CloseAllTabs
            | ReopenClosed
            | NextTab
            | PreviousTab
            | CloseFolder
            | CloseWindow
            | RenameFile
            | DeleteFile
            | DeleteFilePermanently
            | OpenSelected
            | PreviewSelected
            | FindInFolder
            | CopyPath
            | CopyRelativePath
            | CopyReference
            | CopyAbsoluteReference
            | RevealInFinder
            | CopyActivePath
            | CopyKeyPath
            | RevealActiveFile
            | OpenInTerminal
            | Quit => Group::File,
            ShowCommands
            | Settings
            | ReleaseNotes
            | KeyboardShortcuts
            | RecordKeys
            | InstallShellCommand
            | UninstallShellCommand
            | AlwaysOnTop
            | ToggleSidebar
            | ToggleDocumentInfo
            | FocusSidebar
            | ShowFiles
            | ShowOutline
            | IncreaseFontSize
            | DecreaseFontSize
            | ResetFontSize
            | ZoomIn
            | ZoomOut
            | ResetZoom
            | ThemeAuto
            | ThemeLight
            | ThemeDark
            | ToggleStickyScroll
            | ToggleWordWrap
            | ToggleMinimap
            | ToggleLineNumbers
            | ToggleStatusBar
            | ToggleWhitespace
            | TogglePreview
            | ToggleReadOnly
            | ToggleReadOnlyAll
            | NextDifference
            | PreviousDifference
            | ToggleDiffLayout
            | EnableTerminal
            | SplitRight
            | SplitDown
            | MoveToSplitRight
            | MoveToSplitDown
            | Unsplit
            | NextPane
            | PreviousPane => Group::View,
            ToggleAttribution
            | PasteAsAi
            | PasteEditsFromAi
            | MarkSelectionAsAi
            | ClearSelectionAttribution => Group::Agent,
            ToggleTerminal
            | ToggleTerminalPanel
            | ClearTerminal
            | TerminalCopy
            | TerminalPaste
            | NewTerminal
            | CloseTerminal
            | NextTerminal
            | PreviousTerminal
            | SplitTerminal
            | NextTerminalPane
            | PreviousTerminalPane
            | FocusTerminal1
            | FocusTerminal2
            | FocusTerminal3
            | FocusTerminal4
            | FocusTerminal5
            | FocusTerminal6
            | FocusTerminal7
            | FocusTerminal8
            | FocusTerminal9
            | FindInTerminal
            | MaximizeTerminal
            | ScrollTerminalTop
            | ScrollTerminalBottom
            | ToggleTerminalPosition
            | RenameTerminal
            | PreviousCommand
            | NextCommand
            | FoldOutput
            | UnfoldOutput
            | NextError
            | PreviousError
            | SendToTerminal => Group::Terminal,
        }
    }

    /// 是否在设置「快捷键」页中列出（彻底隐藏 IDE / 代码编辑器与内部杂项命令）。
    pub fn in_shortcuts_page(self) -> bool {
        use Action::*;
        !matches!(
            self,
            ToggleComment
                | JoinLines
                | ExpandSelection
                | ShrinkSelection
                | AddCursorAbove
                | AddCursorBelow
                | AddNextOccurrence
                | SkipToNextOccurrence
                | SelectAllOccurrences
                | RemoveSecondaryCursors
                | AddCursorsToLineEnds
                | CursorUndo
                | CursorRedo
                | ColumnSelectUp
                | ColumnSelectDown
                | ColumnSelectLeft
                | ColumnSelectRight
                | JumpToBracket
                | TransformToUppercase
                | TransformToLowercase
                | TransformToTitlecase
                | SortLinesAscending
                | SortLinesDescending
                | TrimTrailingWhitespace
                | IndentUsingSpaces
                | IndentUsingTabs
                | ConvertIndentationToSpaces
                | ConvertIndentationToTabs
                | DetectIndentation
                | ChangeEndOfLine
                | ChangeLanguageMode
                | Fold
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
                | HighlightWord
                | ClearWordHighlights
                | SelectAllMatches
                | FilterLines
                | ToggleStickyScroll
                | ToggleMinimap
                | ToggleLineNumbers
                | ToggleWhitespace
                | TogglePreview
                | NextDifference
                | PreviousDifference
                | ToggleDiffLayout
                | ReopenWithEncoding
                | SaveWithEncoding
                | ReloadAll
                | CopyReference
                | CopyAbsoluteReference
                | CopyKeyPath
                | CopyActivePath
                | RevealActiveFile
                | OpenInTerminal
                | InstallShellCommand
                | UninstallShellCommand
                | ReleaseNotes
                | ClearRecent
                | RecordKeys
                | EnableTerminal
                | AddFolder
                | OpenRecent
                | KeyboardShortcuts
                | FocusSidebar
                | MoveTabToWindow
                | CloseFolder
        )
    }
}
